use std::{any::TypeId, collections::HashSet, future::Future, pin::Pin, sync::Arc};

use crate::{
    Application,
    logging::LOGGER,
    middleware::{Middleware, MiddlewareNext, auto_route::RoutingMiddleware},
    services::service_provider::service_provider_scope::ServiceProviderScope,
};

/// Creates a middleware from the next one, called once when the pipeline is built.
/// The factory is async so that `DependencyInjectableMiddleware::inject` can resolve services.
type Factory = Box<dyn for<'a> Fn(&'a ServiceProviderScope, MiddlewareNext) -> Pin<Box<dyn Future<Output = MiddlewareNext> + Send + 'a>> + Send + Sync>;

pub(crate) struct ApplicationMiddlewaresBuilder {
    pub(crate) dependencies: Vec<(&'static str, fn() -> Vec<crate::dependency_injection::DependencyEdge>)>,
    registered_types: HashSet<TypeId>,
    builder: Vec<Factory>,
}
impl ApplicationMiddlewaresBuilder {
    pub fn new() -> Self {
        Self {
            builder: Vec::new(),
            dependencies: Vec::new(),
            registered_types: HashSet::new(),
        }
    }
    pub fn add<M: Middleware + 'static>(&mut self, factory: Factory) {
        if self.registered_types.insert(TypeId::of::<M>()) {
            self.dependencies.push((std::any::type_name::<M>(), || M::dependencies().inject_call));
        }
        self.builder.push(factory);
    }
    /// Creates the middlewares from the last to the first, so each one receives the one after it as `next`.
    /// Must complete before the HTTP server opens any port.
    pub async fn build_pipeline(self, service_scope: &ServiceProviderScope) -> MiddlewareNext {
        LOGGER::info(format!("Building middleware pipeline {} middlewares", self.builder.len()));
        let routing = MiddlewareNext::new(RoutingMiddleware);
        let mut root = routing;
        for factory in self.builder.into_iter().rev() {
            root = factory(service_scope, root).await;
        }
        root
    }
}

impl Application {
    pub fn add_middleware<T>(&mut self) -> &mut Self
    where
        T: Middleware + 'static,
    {
        LOGGER::info(format!("Adding middleware: {}", std::any::type_name::<T>()));
        self._middlewares
            .add::<T>(Box::new(|service_scope, next| Box::pin(async move { MiddlewareNext::new(T::inject(service_scope, next).await) })));
        self
    }
    /// Adds a middleware created by your own function, `factory` receives the next middleware.
    pub fn add_middleware_factory<M, F>(&mut self, factory: F) -> &mut Self
    where
        M: Middleware + 'static,
        F: Fn(MiddlewareNext) -> M + Send + Sync + 'static,
    {
        LOGGER::info(format!("Adding middleware factory: {}", std::any::type_name::<M>()));
        let factory = Arc::new(factory);
        self._middlewares.add::<M>(Box::new(move |_, next| {
            let factory = factory.clone();
            Box::pin(async move { MiddlewareNext::new(factory(next)) })
        }));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_middleware_keeps_both_factories_and_one_dependency_list() {
        let mut pipeline = ApplicationMiddlewaresBuilder::new();
        for _ in 0..2 {
            pipeline.add::<RoutingMiddleware>(Box::new(|_, next| Box::pin(async move { next })));
        }
        assert_eq!(pipeline.dependencies.len(), 1);
        assert_eq!(pipeline.builder.len(), 2);
    }
}
