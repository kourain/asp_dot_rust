use super::ServiceProviderScope;
use crate::dependency_injection::DependencyInjectableService;
use std::{
    any::Any,
    sync::Arc,
};
use tokio::sync::OnceCell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServiceType {
    Singleton,
    Scope,
    Transient,
}

type Erased = Arc<dyn Any + Send + Sync>;

#[async_trait::async_trait]
trait Factory: Send + Sync {
    async fn create(&self, scope: &ServiceProviderScope) -> Erased;
}

struct CastFactory<I: ?Sized, T>(fn(Arc<T>) -> Arc<I>);

#[async_trait::async_trait]
impl<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService> Factory for CastFactory<I, T> {
    async fn create(&self, scope: &ServiceProviderScope) -> Erased {
        Arc::new((self.0)(Arc::new(T::inject(scope).await)))
    }
}

pub(crate) struct ServiceInstance {
    pub concrete_name: &'static str,
    pub dependencies: fn() -> crate::dependency_injection::Dependency,
    pub service_type: ServiceType,
    pub instance: Arc<OnceCell<Erased>>,
    factory: Arc<dyn Factory>,
}

impl ServiceInstance {
    pub fn new<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(lifetime: ServiceType, cast: fn(Arc<T>) -> Arc<I>) -> Self {
        Self {
            concrete_name: std::any::type_name::<T>(),
            dependencies: T::dependencies,
            service_type: lifetime,
            instance: Default::default(),
            factory: Arc::new(CastFactory(cast)),
        }
    }

    pub async fn resolve<I: ?Sized + Send + Sync + 'static>(&self, scope: &ServiceProviderScope) -> Arc<I> {
        let value = match self.service_type {
            ServiceType::Transient => self.factory.create(scope).await,
            ServiceType::Singleton => self.instance.get_or_init(|| self.factory.create(scope)).await.clone(),
            ServiceType::Scope => {
                if !scope.is_child_scope {
                    panic!("Cannot resolve scoped service {} from the root provider", self.concrete_name);
                }
                self.instance.get_or_init(|| self.factory.create(scope)).await.clone()
            }
        };
        value.downcast_ref::<Arc<I>>().expect("Registration type mismatch").clone()
    }
}

impl Clone for ServiceInstance {
    fn clone(&self) -> Self {
        Self {
            concrete_name: self.concrete_name,
            dependencies: self.dependencies,
            factory: self.factory.clone(),
            service_type: self.service_type,
            instance: if self.service_type == ServiceType::Singleton { self.instance.clone() } else { Default::default() },
        }
    }
}
