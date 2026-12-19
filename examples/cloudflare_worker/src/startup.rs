use crate::{
    configuration::GreetingOptions,
    controllers::{AdminController, HelloController},
    middleware,
    services::{Clock, Greeter, Stats, VisitCounter, WorkerClock},
};
use asp_dot_rust::{Application, ApplicationBuilder};
use worker::Env;

pub fn build(env: &Env) -> Application {
    let mut app = ApplicationBuilder::new();

    // Configuration is read from `env` once, in `build`.
    app.configure::<GreetingOptions>("GREETING");
    // A secret: `.dev.vars` locally, `wrangler secret put API_TOKEN` when deployed. Optional here.
    app.configure::<String>("API_TOKEN");

    app.services.add_singleton::<VisitCounter>();
    app.services.add_singleton_as::<dyn Clock, WorkerClock>(|clock| clock);
    app.services.add_scoped::<Greeter>();
    app.services.add_transient::<Stats>();

    app.inject_invoke(middleware::admin_auth);

    app.add_controller::<HelloController>();
    app.add_controller::<AdminController>();
    app.build(env)
}
