use std::any::TypeId;

use crate::services::configuration::ConfigurationService;

#[derive(Default)]
pub struct Dependency {
    pub constructor: Vec<DependencyEdge>,
    pub inject_call: Vec<DependencyEdge>,
}

pub enum DependencyEdge {
    Service {
        type_id: TypeId,
        name: &'static str,
        forgot_register_message: fn() -> String,
    },
    Configuration {
        type_id: TypeId,
        name: &'static str,
        problem: fn(&ConfigurationService) -> Option<&'static str>,
    },
    /// `Serv<dyn Trait>` (the last binding) or `Servs<dyn Trait>` (every binding), optionally keyed
    Trait {
        trait_id: TypeId,
        name: &'static str,
        key: Option<&'static str>,
        all: bool,
    },
}

impl DependencyEdge {
    pub fn service<T: super::DependencyInjectableService>() -> Self {
        Self::Service {
            type_id: TypeId::of::<T>(),
            name: std::any::type_name::<T>(),
            forgot_register_message: T::forgot_register_message,
        }
    }

    pub fn trait_service<Tr: ?Sized + 'static>(key: Option<&'static str>, all: bool) -> Self {
        Self::Trait {
            trait_id: TypeId::of::<Tr>(),
            name: std::any::type_name::<Tr>(),
            key,
            all,
        }
    }

    pub fn configuration<T: Send + Sync + 'static, const REQUIRE_VALUE: bool>() -> Self {
        Self::Configuration {
            type_id: TypeId::of::<T>(),
            name: std::any::type_name::<T>(),
            problem: ConfigurationService::registration_problem::<T, REQUIRE_VALUE>,
        }
    }
}
