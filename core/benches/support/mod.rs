/// Keep all writers alive until each has initialized a distinct thread-local slot.
pub fn populate_shards(writers: usize, update: impl Fn() + Sync) {
    let ready = std::sync::Barrier::new(writers);
    std::thread::scope(|scope| {
        for _ in 0..writers {
            scope.spawn(|| {
                update();
                ready.wait();
            });
        }
    });
}
