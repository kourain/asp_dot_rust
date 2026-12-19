use asp_dot_rust::macros::inject;
use std::sync::atomic::{AtomicU64, Ordering};

/// Singleton: one counter for every request this isolate serves.
#[derive(Default)]
pub struct VisitCounter(AtomicU64);

#[inject]
impl VisitCounter {
    fn new() -> Self {
        Self::default()
    }
}

impl VisitCounter {
    /// Counts a visit and returns the new total.
    pub fn increment(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    pub fn reset(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
}
