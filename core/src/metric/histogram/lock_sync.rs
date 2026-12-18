pub(super) use std::sync::atomic::AtomicUsize;

use parking_lot::{Condvar, Mutex, MutexGuard};

use super::lock::Lock;

pub(super) const SPINS: usize = 512;

// Share parking space across histograms. Collisions only cause extra
// wakeups, since every waiter rechecks its own state under the mutex.
pub(super) fn queue(lock: &Lock) -> (MutexGuard<'static, ()>, &'static Condvar) {
    static QUEUES: [(Mutex<()>, Condvar); 64] = [const { (Mutex::new(()), Condvar::new()) }; 64];
    let index = std::ptr::from_ref(lock).addr() / size_of::<Lock>();
    let (mutex, ready) = &QUEUES[index % QUEUES.len()];
    (mutex.lock(), ready)
}

pub(super) fn park<'a>(ready: &Condvar, mut guard: MutexGuard<'a, ()>) -> MutexGuard<'a, ()> {
    ready.wait(&mut guard);
    guard
}
