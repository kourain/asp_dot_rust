use std::{future::Future, pin::Pin, sync::Arc};

use crate::{
    Application,
    dependency_injection::Dependency,
    http_context::HttpContext,
    logging::LOGGER,
    middleware::{
        Middleware, MiddlewareNext,
        auto_route::RoutingMiddleware,
        middleware_fn::{MiddlewareFn, MiddlewareFnNext, SendMiddlewareCall},
    },
    services::service_provider::service_provider_scope::ServiceProviderScope,
};

/// Creates a middleware from the next one, called once when the pipeline is built.
/// The factory is async so that `DependencyInjectableMiddleware::inject` can resolve services.
type Factory = Box<dyn for<'a> Fn(&'a ServiceProviderScope, MiddlewareNext) -> Pin<Box<dyn Future<Output = MiddlewareNext> + Send + 'a>> + Send + Sync>;

struct MiddlewareBuilder {
    type_name: &'static str,
    dependencies: fn() -> Dependency,
    factory: Factory,
}

pub(crate) struct ApplicationMiddlewaresBuilder {
    item: Vec<MiddlewareBuilder>,
}
impl ApplicationMiddlewaresBuilder {
    pub fn new() -> Self {
        Self { item: Vec::new() }
    }
    fn add<M: Middleware + 'static>(&mut self, dependencies: fn() -> Dependency, factory: Factory) {
        self.item.push(MiddlewareBuilder {
            type_name: std::any::type_name::<M>(),
            dependencies,
            factory,
        });
    }
    pub(crate) fn declared_dependencies(&self) -> impl Iterator<Item = (&'static str, Dependency)> + '_ {
        self.item.iter().map(|builder| (builder.type_name, (builder.dependencies)()))
    }

    /// Creates the middlewares from the last to the first, so each one receives the one after it as `next`.
    /// Must complete before the HTTP server opens any port.
    pub async fn build_pipeline(self, service_scope: &ServiceProviderScope) -> MiddlewareNext {
        LOGGER::info(format!("Building middleware pipeline {} middlewares", self.item.len()));
        let routing = MiddlewareNext::new(RoutingMiddleware);
        let mut root = routing;
        for builder in self.item.into_iter().rev() {
            root = (builder.factory)(service_scope, root).await;
        }
        root
    }
}

impl Application {
    pub fn use_middleware<T>(&mut self) -> &mut Self
    where
        T: Middleware + 'static,
    {
        LOGGER::info(format!("Adding middleware: {}", std::any::type_name::<T>()));
        self._middlewares
            .add::<T>(T::dependencies, Box::new(|service_scope, next| Box::pin(async move { MiddlewareNext::new(T::inject(service_scope, next).await) })));
        self
    }
    /// Adds a middleware created by your own function, `factory` receives the next middleware.
    pub fn use_factory<M, F>(&mut self, factory: F) -> &mut Self
    where
        M: Middleware + 'static,
        F: Fn(MiddlewareNext) -> M + Send + Sync + 'static,
    {
        LOGGER::info(format!("Adding middleware factory: {}", std::any::type_name::<M>()));
        let factory = Arc::new(factory);
        self._middlewares.add::<M>(
            || Dependency { inject_call: M::dependencies().inject_call, ..Default::default() },
            Box::new(move |_, next| {
                let factory = factory.clone();
                Box::pin(async move { MiddlewareNext::new(factory(next)) })
            }),
        );
        self
    }
    /// Registers inline middleware. Await next(ctx) to continue down the pipeline.
    ///
    /// ```no_run
    /// # async fn serve(mut app: asp_dot_rust::Application) {
    /// app.Use(async |ctx, next| {
    ///     next(ctx).await;
    /// });
    /// app.run().await;
    /// # }
    /// ```
    #[allow(non_snake_case)]
    pub fn Use<F>(&mut self, handler: F) -> &mut Self
    where
        F: AsyncFnOnce(&mut HttpContext, &MiddlewareFnNext) + for<'a> SendMiddlewareCall<'a> + Clone + Send + Sync + 'static,
    {
        self.use_factory(move |next| MiddlewareFn::new(handler.clone(), next))
    }
}
