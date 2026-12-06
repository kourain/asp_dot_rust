use tokio;

use crate::{
    code::app::HttpContext,
    demo_mw::{CountNoDIMiddleware, CountRequestDIMiddleware, CountStartupDIMiddleware},
};

mod code;
mod demo_mw;
#[tokio::main]
async fn main() {
    let mut app = code::app::Application::new();
    app.use_middleware::<CountNoDIMiddleware>();
    app.use_middleware::<CountRequestDIMiddleware>();
    app.use_middleware::<CountStartupDIMiddleware>();
    let mut ctx = HttpContext::default();
    ctx.http_request = "requested\n".into();
    app.run(&mut ctx).await;
    println!("END");
}
