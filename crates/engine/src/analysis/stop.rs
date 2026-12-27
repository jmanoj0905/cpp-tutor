//! Lets a whole-trace pass be given up half way.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// A flag shared by whoever wants a result and the passes computing it.
/// Once set it stays set.
#[derive(Clone, Default)]
pub struct Stop(
    Arc<AtomicBool>,
    /// Checks left until the flag sets itself; 0 when it never does.
    #[cfg(test)]
    Arc<std::sync::atomic::AtomicUsize>,
);

impl Stop {
    // Relaxed: the flag hands over no other data, and a pass that sees it a
    // moment late only does a little more work.
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_set(&self) -> bool {
        #[cfg(test)]
        self.count();
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
impl Stop {
    /// Answers `checks` checks with "go on" and every later one with "stop",
    /// so that a test can stop a pass at an exact place.
    pub(crate) fn after(checks: usize) -> Self {
        Stop(Arc::default(), Arc::new((checks + 1).into()))
    }
    fn count(&self) {
        let left = self.1.load(Ordering::Relaxed);
        if left > 0 {
            self.1.store(left - 1, Ordering::Relaxed);
            if left == 1 {
                self.set();
            }
        }
    }
}
