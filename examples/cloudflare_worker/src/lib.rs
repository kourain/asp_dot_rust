//! A Cloudflare Worker built with the asp_dot_rust router and dependency injection.
//!
//! Run `npx wrangler dev` in this folder, then try:
//!   curl http://localhost:8787/hello/Rust
//!   curl http://localhost:8787/stats
//!   curl -X POST -H "Authorization: Bearer local-token" http://localhost:8787/admin/reset

mod configuration;
mod controllers;
mod middleware;
mod services;
mod startup;

use asp_dot_rust::Application;
use std::{cell::OnceCell, rc::Rc};
use worker::{Context, Env, Request, Response, Result, event};

thread_local! {
    // Built on the first request and kept for the life of the isolate.
    static APP: OnceCell<Rc<Application>> = const { OnceCell::new() };
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let app = APP.with(|app| app.get_or_init(|| Rc::new(startup::build(&env))).clone());
    app.fetch(req, env).await
}
