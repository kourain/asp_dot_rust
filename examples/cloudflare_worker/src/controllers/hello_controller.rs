use crate::services::{Greeter, Stats};
use asp_dot_rust::{
    ApplicationBuilder,
    cloudflare_worker::{Controller, RouteContext},
};
use worker::{Method, Request, Response, Result};

pub struct HelloController;

impl Controller for HelloController {
    fn register(app: &mut ApplicationBuilder) {
        app.map_action(Method::Get, "/hello/{name}", greet);
        app.map_action(Method::Get, "/stats", stats);
    }
}

async fn greet(_req: Request, ctx: RouteContext) -> Result<Response> {
    let greeter = ctx.services.get_service::<Greeter>().await;
    Response::ok(greeter.greet(ctx.param("name").unwrap()))
}

async fn stats(_req: Request, ctx: RouteContext) -> Result<Response> {
    let stats = ctx.services.get_service::<Stats>().await;
    Response::from_json(&stats.snapshot())
}
