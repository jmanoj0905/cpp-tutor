//! Lets a whole-trace pass be given up half way.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// A flag shared by whoever wants a result and the passes computing it.
/// Once set it stays set.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    // Relaxed: the flag hands over no other data, and a pass that sees it a
    // moment late only does a little more work.
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}
