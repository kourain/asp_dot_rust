use asp_dot_rust::macros::inject;

/// A service behind a trait, bound with `add_singleton_as` and injected as `Serv<dyn Clock>`.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

pub struct WorkerClock;

#[inject]
impl WorkerClock {
    fn new() -> Self {
        Self
    }
}

impl Clock for WorkerClock {
    fn now_ms(&self) -> u64 {
        worker::Date::now().as_millis()
    }
}
