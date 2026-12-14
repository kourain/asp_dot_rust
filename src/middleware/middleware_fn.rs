use async_trait::async_trait;
use futures::future::BoxFuture;

use crate::{
    dependency_injection::DependencyInjectableMiddleware,
    http_context::HttpContext,
    AspResult,
    middleware::{Middleware, MiddlewareNext, MiddlewareOutcome},
    services::service_provider::ServiceProviderScope,
};

pub type MiddlewareFnNext = dyn for<'a> Fn(&'a mut HttpContext) -> BoxFuture<'a, AspResult> + Send + Sync;

// Calling a clone by value lets the future own its captures and borrow the request.
#[doc(hidden)]
pub trait SendMiddlewareCall<'a> {
    fn call(self, ctx: &'a mut HttpContext, next: &'a MiddlewareFnNext) -> impl Future<Output = AspResult> + Send + 'a;
}

impl<'a, F, Fut, R> SendMiddlewareCall<'a> for F
where
    F: FnOnce(&'a mut HttpContext, &'a MiddlewareFnNext) -> Fut + 'a,
    Fut: Future<Output = R> + Send + 'a,
    R: MiddlewareOutcome,
{
    fn call(self, ctx: &'a mut HttpContext, next: &'a MiddlewareFnNext) -> impl Future<Output = AspResult> + Send + 'a {
        let future = self(ctx, next);
        async move { future.await.into_middleware_result() }
    }
}

pub(crate) struct MiddlewareFn {
    invoker: Box<dyn for<'a> Fn(&'a mut HttpContext, &'a MiddlewareFnNext) -> BoxFuture<'a, AspResult> + Send + Sync>,
    next: Box<MiddlewareFnNext>,
}

impl MiddlewareFn {
    pub fn new<F>(invoker: F, next: MiddlewareNext) -> Self
    where
        F: for<'a> SendMiddlewareCall<'a> + Clone + Send + Sync + 'static,
    {
        Self {
            invoker: Box::new(move |ctx, next| Box::pin(invoker.clone().call(ctx, next))),
            next: Box::new(move |ctx| {
                let next = next.clone();
                Box::pin(async move { next.next_async(ctx).await })
            }),
        }
    }
}

#[async_trait]
impl DependencyInjectableMiddleware for MiddlewareFn {
    async fn inject(_: &ServiceProviderScope, next: MiddlewareNext) -> Self {
        async fn forward(ctx: &mut HttpContext, next: &MiddlewareFnNext) -> AspResult {
            next(ctx).await
        }
        Self::new(forward, next)
    }
}

#[async_trait]
impl Middleware for MiddlewareFn {
    async fn inject_invoke_async(&self, ctx: &mut HttpContext) -> AspResult {
        (self.invoker)(ctx, &*self.next).await
    }
}
