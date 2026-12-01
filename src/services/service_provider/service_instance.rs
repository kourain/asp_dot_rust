use super::ServiceProviderScope;
use crate::dependency_injection::DependencyInjectableService;
use std::{
    any::{Any, TypeId},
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
    pub concrete_id: TypeId,
    pub service_type: ServiceType,
    pub instance: Arc<OnceCell<Erased>>,
    factory: Arc<dyn Factory>,
}

impl ServiceInstance {
    pub fn new<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(lifetime: ServiceType, cast: fn(Arc<T>) -> Arc<I>) -> Self {
        Self {
            concrete_id: TypeId::of::<T>(),
            service_type: lifetime,
            instance: Default::default(),
            factory: Arc::new(CastFactory(cast)),
        }
    }

    pub async fn resolve<I: ?Sized + Send + Sync + 'static>(&self, scope: &ServiceProviderScope) -> Arc<I> {
        let value = match self.service_type {
            ServiceType::Transient => self.factory.create(scope).await,
            _ => self.instance.get_or_init(|| self.factory.create(scope)).await.clone(),
        };
        value.downcast_ref::<Arc<I>>().expect("Registration type mismatch").clone()
    }
}

impl Clone for ServiceInstance {
    fn clone(&self) -> Self {
        Self {
            concrete_id: self.concrete_id,
            factory: self.factory.clone(),
            service_type: self.service_type,
            instance: if self.service_type == ServiceType::Singleton { self.instance.clone() } else { Default::default() },
        }
    }
}
