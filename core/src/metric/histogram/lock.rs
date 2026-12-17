//! Observations can run alone or concurrently. A sampler closes admission
//! before waiting for observations to drain, so a busy series can be scraped.

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};

use parking_lot::{Condvar, Mutex};

// The low bits hold either EXCLUSIVE or a multiple of SHARED. The top two
// flags are independent of the observation count.
const EXCLUSIVE: usize = 1;
const SHARED: usize = 2;
const WAITING: usize = 1 << (usize::BITS - 1);
const SCRAPE: usize = WAITING >> 1;
const ACTIVE: usize = SCRAPE - 1;
const MAX_BACKOFF: usize = 16;

#[derive(Default)]
pub(super) struct Lock {
    state: AtomicUsize,
}

pub(super) struct Guard<'a> {
    lock: &'a Lock,
    mode: usize,
}

impl Guard<'_> {
    pub(super) fn exclusive(&self) -> bool {
        self.mode == EXCLUSIVE
    }
}

impl Drop for Guard<'_> {
    #[inline(always)]
    fn drop(&mut self) {
        // Only clear the whole word when no sampler or waiter has set a flag.
        if self.exclusive()
            && self
                .lock
                .state
                .compare_exchange(EXCLUSIVE, 0, Release, Relaxed)
                .is_ok()
        {
            return;
        }

        // All state changes are RMWs. An acquiring sampler sees the releases
        // of every observer in the group when the last observer leaves.
        let previous = self.lock.state.fetch_sub(self.mode, Release);
        if previous & WAITING != 0 && (previous - self.mode) & ACTIVE == 0 {
            self.lock.wake();
        }
    }
}

impl Lock {
    #[inline(always)]
    pub(super) fn observe(&self) -> Guard<'_> {
        let mut state = 0;
        let mut mode = EXCLUSIVE;
        let mut backoff = 1;
        loop {
            if state & (EXCLUSIVE | SCRAPE) != 0 {
                self.wait(EXCLUSIVE | SCRAPE);
            } else {
                assert!(state & ACTIVE <= ACTIVE - mode);
                if self
                    .state
                    .compare_exchange_weak(state, state + mode, Acquire, Relaxed)
                    .is_ok()
                {
                    return Guard { lock: self, mode };
                }

                // After a collision, allow other observers to join this group.
                mode = SHARED;
                for _ in 0..backoff {
                    std::hint::spin_loop();
                }
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
            state = self.state.load(Relaxed);
        }
    }

    #[inline(always)]
    pub(super) fn sample(&self) -> Guard<'_> {
        loop {
            let state = self.state.fetch_or(SCRAPE, Acquire);
            if state & SCRAPE == 0 {
                if state & ACTIVE != 0 {
                    self.wait(ACTIVE);
                }
                return Guard { lock: self, mode: SCRAPE };
            }
            self.wait(SCRAPE);
        }
    }

    // Share parking space across histograms. Collisions only cause extra
    // wakeups, since every waiter rechecks its own state under the mutex.
    fn queue(&self) -> &'static (Mutex<()>, Condvar) {
        static QUEUES: [(Mutex<()>, Condvar); 64] = [const { (Mutex::new(()), Condvar::new()) }; 64];
        let index = std::ptr::from_ref(self).addr() / size_of::<Self>();
        &QUEUES[index % QUEUES.len()]
    }

    #[cold]
    fn wait(&self, mask: usize) {
        // Give active observations time to drain before parking the sampler.
        for _ in 0..512 {
            if self.state.load(Acquire) & mask == 0 {
                return;
            }
            std::hint::spin_loop();
        }

        let (mutex, ready) = self.queue();
        let mut guard = mutex.lock();
        // Register only while blocked. A releaser seeing WAITING takes
        // the same mutex before notifying, closing the check-to-sleep gap.
        while self
            .state
            .try_update(Acquire, Acquire, |state| {
                (state & mask != 0).then_some(state | WAITING)
            })
            .is_ok()
        {
            ready.wait(&mut guard);
        }
    }

    #[cold]
    fn wake(&self) {
        let (mutex, ready) = self.queue();
        let _guard = mutex.lock();
        self.state.fetch_and(!WAITING, Relaxed);
        ready.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::thread;

    use super::*;

    #[test]
    fn pending_sample_precedes_a_waiting_observer() {
        let lock = Lock::default();
        let sampled = AtomicBool::new(false);
        thread::scope(|scope| {
            let first = lock.observe();
            scope.spawn(|| {
                let _sample = lock.sample();
                sampled.store(true, Relaxed);
            });
            // Keep the first observation active until the sampler has registered.
            while lock.state.load(Relaxed) & WAITING == 0 {
                thread::yield_now();
            }
            scope.spawn(|| {
                let _next = lock.observe();
                assert!(sampled.load(Relaxed));
            });
            drop(first);
        });
        assert_eq!(lock.state.load(Relaxed), 0);
    }
}
