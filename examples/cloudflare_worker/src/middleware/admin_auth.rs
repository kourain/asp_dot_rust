use asp_dot_rust::cloudflare_worker::{CfgOption, Next, RouteContext};
use worker::{Request, Response, Result};

/// `/admin/` requires `Authorization: Bearer <API_TOKEN>`, and is closed when no token is set.
pub async fn admin_auth(req: Request, ctx: RouteContext, token: CfgOption<String>, next: Next) -> Result<Response> {
    if req.path().starts_with("/admin/") {
        let expected = token.as_ref().map(|token| format!("Bearer {token}"));
        if expected.is_none() || req.headers().get("Authorization")? != expected {
            return Response::error("Unauthorized", 401);
        }
    }
    next.run(req, ctx).await
}
