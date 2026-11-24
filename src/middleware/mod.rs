pub(crate) mod app_middlewares;
pub(crate) mod authorize;
pub use authorize::AuthUser;
pub(crate) mod auto_route;
pub(crate) mod compression;
pub(crate) mod cors;
pub(crate) mod middleware_fn;
pub use middleware_fn::MiddlewareFnNext;
pub(crate) mod rate_limit;
pub(crate) mod request_timeout;
pub(crate) mod static_file;
pub(crate) mod swagger;
#[cfg(feature = "websocket")]
pub(crate) mod web_sockets;

use crate::dependency_injection::{Dependency, DependencyInjectableMiddleware};
use crate::http_context::HttpContext;
use std::pin::Pin;
use std::sync::Arc;

/// The next middleware of the chain, given to the constructor of a middleware (like `RequestDelegate` in ASP.NET).
#[derive(Clone)]
pub struct MiddlewareNext(Arc<dyn Middleware>);
impl MiddlewareNext {
    pub(crate) fn new<M: Middleware + 'static>(middleware: M) -> Self {
        Self(Arc::new(middleware))
    }
    #[inline]
    pub fn next_async<'a>(&'a self, http_context: &'a mut HttpContext) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        self.0.inject_invoke_async(http_context)
    }
}

/// A middleware of the chain, `#[middleware]` implements it.
#[async_trait::async_trait]
pub trait Middleware: DependencyInjectableMiddleware + Send + Sync {
    fn dependencies() -> Dependency
    where
        Self: Sized,
    {
        Dependency {
            constructor: Self::constructor_dependencies(),
            ..Default::default()
        }
    }
    async fn inject_invoke_async(&self, http_context: &mut HttpContext);
}

/// Defines a middleware that has only the field `next`: `middleware!(pub Name, |ctx, next| { next.next_async(ctx).await; });`
#[macro_export]
macro_rules! middleware {
    ($vis:vis $name:ident, |$ctx:ident, $next:ident| $body:block) => {
        #[derive($crate::macros::DependencyInjectableMiddleware)]
        $vis struct $name {
            next: $crate::middleware::MiddlewareNext,
        }
        #[$crate::macros::middleware]
        impl $name {
            pub async fn invoke_async(&self, $ctx: &mut $crate::http_context::HttpContext) {
                let $next = &self.next;
                $body
            }
        }
    };
}
