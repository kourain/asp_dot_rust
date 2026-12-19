use super::VisitCounter;
use crate::configuration::GreetingOptions;
use asp_dot_rust::{
    cloudflare_worker::{CfgRequire, Serv},
    macros::inject,
};

/// Scoped: created once per request from the configuration and a singleton.
pub struct Greeter {
    options: CfgRequire<GreetingOptions>,
    counter: Serv<VisitCounter>,
}

#[inject]
impl Greeter {
    fn new(options: CfgRequire<GreetingOptions>, counter: Serv<VisitCounter>) -> Self {
        Self { options, counter }
    }
    pub fn greet(&self, name: &str) -> String {
        let visit = self.counter.increment();
        format!("{}, {name}{} (visit #{visit})", self.options.text, self.options.punctuation)
    }
}
