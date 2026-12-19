use super::{Clock, VisitCounter};
use asp_dot_rust::{cloudflare_worker::Serv, macros::DependencyInjectableService};
use serde::Serialize;

/// Transient: the derive resolves every field, a new value on each resolution.
#[derive(DependencyInjectableService)]
pub struct Stats {
    counter: Serv<VisitCounter>,
    clock: Serv<dyn Clock>,
}

#[derive(Serialize)]
pub struct StatsSnapshot {
    pub visits: u64,
    pub time_ms: u64,
}

impl Stats {
    pub fn snapshot(&self) -> StatsSnapshot {
        StatsSnapshot {
            visits: self.counter.get(),
            time_ms: self.clock.now_ms(),
        }
    }
}
