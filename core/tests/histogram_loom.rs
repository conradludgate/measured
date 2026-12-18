//! Run with RUSTFLAGS="--cfg loom" cargo test -p measured --release --test histogram_loom
#![cfg(loom)]

use loom::sync::Arc;
use loom::sync::atomic::AtomicUsize;
use loom::sync::atomic::Ordering::Relaxed;
use loom::thread;

use self::lock::Lock;

// Compile the same lock with model primitives, leaving other unit tests alone.
#[path = "../src/metric/histogram/lock.rs"]
mod lock;

mod lock_sync {
    pub(super) use loom::sync::atomic::AtomicUsize;
    use loom::sync::{Condvar, Mutex, MutexGuard};

    use super::Lock;

    // Exercise both the spin check and parking without exploring 512 retries.
    pub(super) const SPINS: usize = 1;

    loom::lazy_static! {
        static ref QUEUE: (Mutex<()>, Condvar) = Default::default();
    }

    pub(super) fn queue(_: &Lock) -> (MutexGuard<'static, ()>, &'static Condvar) {
        let (mutex, ready) = &*QUEUE;
        (mutex.lock().unwrap(), ready)
    }

    pub(super) fn park<'a>(ready: &Condvar, guard: MutexGuard<'a, ()>) -> MutexGuard<'a, ()> {
        ready.wait(guard).unwrap()
    }
}

#[derive(Default)]
struct Histogram {
    lock: Lock,
    count: AtomicUsize,
    sum: AtomicUsize,
}

impl Histogram {
    fn observe(&self, value: usize) {
        let guard = self.lock.observe();
        if guard.exclusive() {
            self.count.store(self.count.load(Relaxed) + 1, Relaxed);
            self.sum.store(self.sum.load(Relaxed) + value, Relaxed);
        } else {
            self.count.fetch_add(1, Relaxed);
            self.sum.fetch_add(value, Relaxed);
        }
    }

    fn sample(&self) -> (usize, usize) {
        let _guard = self.lock.sample();
        (self.count.load(Relaxed), self.sum.load(Relaxed))
    }
}

// Limit preemptions only in the larger three-thread models.
fn three_threads(f: impl Fn() + Send + Sync + 'static) {
    let mut model = loom::model::Builder::new();
    model.preemption_bound.get_or_insert(5);
    model.check(f);
}

#[test]
fn whole_observations() {
    three_threads(|| {
        let h = Arc::new(Histogram::default());
        let writers = [1, 2].map(|value| {
            let h = h.clone();
            thread::spawn(move || h.observe(value))
        });
        assert!(matches!(h.sample(), (0, 0) | (1, 1) | (1, 2) | (2, 3)));
        for writer in writers {
            writer.join().unwrap();
        }
        assert_eq!(h.sample(), (2, 3));
    });
}

#[test]
fn sampler_sees_both_shared_releases() {
    loom::model(|| {
        let h = Arc::new(Histogram::default());
        let first = h.lock.try_shared().unwrap();
        // Signal admission without synchronizing the payload. Joining before
        // sampling would mask a missing release in the lock.
        let admitted = Arc::new(AtomicUsize::new(0));
        let signal = admitted.clone();
        let other = h.clone();
        let writer = thread::spawn(move || {
            let _second = other.lock.try_shared().unwrap();
            other.sum.store(1, Relaxed);
            signal.store(1, Relaxed);
        });
        while admitted.load(Relaxed) == 0 {
            thread::yield_now();
        }
        h.count.store(1, Relaxed);
        drop(first);
        assert_eq!(h.sample(), (1, 1));
        writer.join().unwrap();
    });
}

#[test]
fn samplers_are_exclusive() {
    loom::model(|| {
        let h = Arc::new(Histogram::default());
        let other = h.clone();
        let sampler = thread::spawn(move || {
            let _guard = other.lock.sample();
            other.count.store(1, Relaxed);
            other.sum.store(1, Relaxed);
        });
        assert!(matches!(h.sample(), (0, 0) | (1, 1)));
        sampler.join().unwrap();
    });
}

#[test]
fn releasing_an_observer_wakes_competing_waiters() {
    three_threads(|| {
        let lock = Arc::new(Lock::default());
        let first = lock.observe();
        let a = lock.clone();
        let sampler = thread::spawn(move || drop(a.sample()));
        let b = lock.clone();
        let observer = thread::spawn(move || drop(b.observe()));
        drop(first);
        sampler.join().unwrap();
        observer.join().unwrap();
    });
}

#[test]
fn shared_reservation_races_sampler_release() {
    loom::model(|| {
        let h = Arc::new(Histogram::default());
        let sample = h.lock.sample();
        let other = h.clone();
        let writer = thread::spawn(move || {
            if let Some(_guard) = other.lock.try_shared() {
                other.count.store(1, Relaxed);
                other.sum.store(1, Relaxed);
            }
        });
        assert_eq!(h.count.load(Relaxed), 0);
        drop(sample);
        // The next sampler can encounter either a successful reservation or
        // a rejected reservation that has yet to roll back.
        assert!(matches!(h.sample(), (0, 0) | (1, 1)));
        writer.join().unwrap();
    });
}
