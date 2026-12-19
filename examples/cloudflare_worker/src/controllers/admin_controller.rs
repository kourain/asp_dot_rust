use crate::services::VisitCounter;
use asp_dot_rust::{
    ApplicationBuilder,
    cloudflare_worker::{Controller, RouteContext},
};
use worker::{Method, Request, Response, Result};

/// Routes under `/admin/`, protected by `middleware::admin_auth`.
pub struct AdminController;

impl Controller for AdminController {
    fn register(app: &mut ApplicationBuilder) {
        app.map_action(Method::Post, "/admin/reset", reset);
    }
}

async fn reset(_req: Request, ctx: RouteContext) -> Result<Response> {
    ctx.services.get_service::<VisitCounter>().await.reset();
    Response::ok("reset")
}
