use super::ServiceProviderScope;
use crate::{ArcAny, dependency_injection::DependencyInjectableService};
use std::sync::Arc;
use tokio::sync::OnceCell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServiceType {
    Singleton,
    Scoped,
    Transient,
}

#[async_trait::async_trait]
trait Factory: Send + Sync {
    async fn create(&self, scope: &ServiceProviderScope) -> ArcAny;
}

struct CastFactory<I: ?Sized, T>(fn(Arc<T>) -> Arc<I>);

#[async_trait::async_trait]
impl<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService> Factory for CastFactory<I, T> {
    async fn create(&self, scope: &ServiceProviderScope) -> ArcAny {
        Arc::new((self.0)(Arc::new(T::inject(scope).await)))
    }
}

pub(crate) struct ServiceInstance {
    pub concrete_name: &'static str,
    pub dependencies: fn() -> crate::dependency_injection::Dependency,
    pub service_type: ServiceType,
    pub instance: Arc<OnceCell<ArcAny>>,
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

    /// `id` is this registration's index in `scope.registrations`.
    pub async fn resolve<I: ?Sized + Send + Sync + 'static>(&self, scope: &ServiceProviderScope, id: usize) -> Arc<I> {
        let value = match self.service_type {
            ServiceType::Transient => self.factory.create(scope).await,
            ServiceType::Scoped if !scope.is_child_scope && scope.scope_validation_enabled() => {
                panic!("Cannot resolve scoped service {} from the root provider. Create a scope with create_scope().", self.concrete_name);
            }
            ServiceType::Singleton => {
                let create = || async {
                    // Checked when the singleton is first created, independent of validate_on_build.
                    if scope.scope_validation_enabled() {
                        scope.check_singleton_lifetime(id);
                    }
                    self.factory.create(scope).await
                };
                self.instance.get_or_init(create).await.clone()
            }
            ServiceType::Scoped => self.instance.get_or_init(|| self.factory.create(scope)).await.clone(),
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
