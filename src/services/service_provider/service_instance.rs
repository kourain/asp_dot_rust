use std::{any::{Any, TypeId}, collections::HashMap, sync::Arc};
use tokio::sync::OnceCell;

use crate::dependency_injection::Serv;
use crate::services::service_provider::ServiceProviderScope;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServiceType {
    Singleton,
    Scope,
    Transient,
}
pub(crate) type ServiceInstanceType = OnceCell<Serv<dyn Any + Send + Sync>>;
pub(crate) struct ServiceInstance {
    pub service_type: ServiceType,
    pub instance: Arc<ServiceInstanceType>,
}
impl Clone for ServiceInstance {
    fn clone(&self) -> Self {
        if self.service_type == ServiceType::Singleton {
            return ServiceInstance {
                service_type: self.service_type,
                instance: self.instance.clone(),
            };
        }
        ServiceInstance {
            service_type: self.service_type,
            instance: Arc::new(OnceCell::new()),
        }
    }
}

/// Resolves the concrete service of a binding and returns it as an erased `Arc<Arc<dyn Trait>>`.
#[async_trait::async_trait]
pub(crate) trait TraitResolver: Send + Sync {
    async fn resolve(&self, scope: &ServiceProviderScope) -> Serv<dyn Any + Send + Sync>;
}

/// Binding from a trait object type (`dyn Trait`) to the concrete service that implements it.
#[derive(Clone)]
pub(crate) struct TraitBinding {
    pub concrete_id: TypeId,
    pub resolver: Arc<dyn TraitResolver>,
}

/// All bindings of one `dyn Trait`: non-keyed and keyed ones are separate tables, each in registration order.
#[derive(Clone, Default)]
pub(crate) struct TraitBindings {
    pub unkeyed: Vec<TraitBinding>,
    pub keyed: HashMap<String, Vec<TraitBinding>>,
}

impl TraitBindings {
    pub fn select(&self, key: Option<&str>) -> &[TraitBinding] {
        match key {
            None => &self.unkeyed,
            Some(key) => self.keyed.get(key).map(Vec::as_slice).unwrap_or(&[]),
        }
    }
}
