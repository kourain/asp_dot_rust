use super::{
    FromServices, RouteContext,
    routing::{Handler, Reply},
};
use std::{future::Future, rc::Rc};
use worker::{Request, Response, Result};

pub(super) type Middleware = Rc<dyn Fn(Request, RouteContext, Next) -> Reply>;

/// The rest of the pipeline: the remaining middleware, then the endpoint.
pub struct Next {
    middleware: std::vec::IntoIter<Middleware>,
    endpoint: Handler,
}

impl Next {
    pub(super) fn new(middleware: Vec<Middleware>, endpoint: Handler) -> Self {
        Self {
            middleware: middleware.into_iter(),
            endpoint,
        }
    }

    pub async fn run(mut self, request: Request, context: RouteContext) -> Result<Response> {
        match self.middleware.next() {
            Some(invoke) => invoke(request, context, self).await,
            None => (self.endpoint)(request, context).await,
        }
    }
}

/// A middleware that resolves D from the request scope immediately before calling `invoke`.
pub(super) fn inject<D, F, Fut>(invoke: F) -> Middleware
where
    D: FromServices + 'static,
    F: Fn(Request, RouteContext, D, Next) -> Fut + 'static,
    Fut: Future<Output = Result<Response>> + 'static,
{
    let invoke = Rc::new(invoke);
    Rc::new(move |req, ctx, next| {
        let invoke = invoke.clone();
        Box::pin(async move {
            let dependencies = D::from_services(&ctx.services).await;
            invoke(req, ctx, dependencies, next).await
        })
    })
}
