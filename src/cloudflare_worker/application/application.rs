use crate::cloudflare_worker::{
    RouteContext, ServiceProviderScope,
    middleware::{Middleware, Next},
    routing::Router,
};
use std::rc::Rc;
use worker::{Env, Request, Response, Result};

/// Keep one `Application` per isolate (e.g. a `thread_local!` `OnceCell` filled on the first request)
/// so singletons are shared between requests and `Env` configuration is read once.
pub struct Application {
    pub(super) router: Router,
    pub(super) middleware: Vec<Middleware>,
    pub(super) services: ServiceProviderScope,
}

impl Application {
    /// The root provider: singletons resolve here, scoped services only in a request scope.
    pub fn services(&self) -> &ServiceProviderScope {
        &self.services
    }

    /// Runs the middleware and the matched endpoint in a new request scope.
    pub async fn fetch(&self, request: Request, env: Env) -> Result<Response> {
        let (endpoint, params) = self.router.find(request.url()?.path(), &request.method());
        let context = RouteContext::new(env, Rc::new(self.services.create_scope()), params);
        Next::new(self.middleware.clone(), endpoint).run(request, context).await
    }
}
