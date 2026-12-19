use super::{ServiceInstance, ServiceType};
use crate::{
    dependency_injection::{DependencyInjectableService, Serv, ServiceProviderOptions, Servs},
    logging::LOGGER,
};
use std::{
    any::{TypeId, type_name},
    backtrace::Backtrace,
    collections::HashMap,
    sync::Arc,
};

#[derive(Clone, Default)]
struct TraitBindings {
    unkeyed: Vec<usize>,
    keyed: HashMap<String, Vec<usize>>,
}

#[derive(Default)]
pub struct ServiceProviderScope {
    pub(crate) options: ServiceProviderOptions,
    pub(super) is_child_scope: bool,
    pub(crate) registrations: Vec<ServiceInstance>,
    instance_map: Arc<HashMap<TypeId, usize>>,
    trait_map: Arc<HashMap<TypeId, TraitBindings>>,
}

impl ServiceProviderScope {
    /// Override lifetime checks for this provider and scopes subsequently created from it.
    pub fn validate_scopes(&mut self, enabled: bool) -> &mut Self {
        self.options.validate_scopes = enabled;
        self
    }

    /// Whether root resolution and constructor lifetime checks are enabled.
    pub fn scope_validation_enabled(&self) -> bool {
        self.options.validate_scopes
    }

    fn add_struct<T: DependencyInjectableService>(&mut self, lifetime: ServiceType) -> &mut ServiceInstance {
        let registration = ServiceInstance::new::<T, T>(lifetime, |value| value);
        let previous = Arc::make_mut(&mut self.instance_map).insert(TypeId::of::<T>(), self.registrations.len());
        if let Some(id) = previous
            && self.registrations[id].service_type == ServiceType::Singleton
        {
            LOGGER::warn(format!(
                "Registering {} in this scope overrides the inherited singleton. Parent and sibling scopes keep the original registration.\n {}",
                type_name::<T>(),
                Backtrace::force_capture()
            ));
        }
        self.registrations.push(registration);
        self.registrations.last_mut().unwrap()
    }

    fn add_trait<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(&mut self, key: Option<String>, lifetime: ServiceType, cast: fn(Arc<T>) -> Arc<I>) {
        let bindings = Arc::make_mut(&mut self.trait_map).entry(TypeId::of::<I>()).or_default();
        let entries = match key {
            Some(key) => bindings.keyed.entry(key).or_default(),
            None => &mut bindings.unkeyed,
        };
        entries.push(self.registrations.len());
        self.registrations.push(ServiceInstance::new(lifetime, cast));
    }

    pub fn add_scoped<T: DependencyInjectableService>(&mut self) {
        self.add_struct::<T>(ServiceType::Scoped);
    }
    pub fn add_scoped_as<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(&mut self, cast: fn(Arc<T>) -> Arc<I>) {
        self.add_trait(None, ServiceType::Scoped, cast);
    }
    pub fn add_keyed_scoped_as<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(&mut self, key: impl Into<String>, cast: fn(Arc<T>) -> Arc<I>) {
        self.add_trait(Some(key.into()), ServiceType::Scoped, cast);
    }
    pub fn add_singleton<T: DependencyInjectableService>(&mut self) {
        self.add_struct::<T>(ServiceType::Singleton);
    }
    pub fn add_singleton_as<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(&mut self, cast: fn(Arc<T>) -> Arc<I>) {
        self.add_trait(None, ServiceType::Singleton, cast);
    }
    pub fn add_keyed_singleton_as<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(&mut self, key: impl Into<String>, cast: fn(Arc<T>) -> Arc<I>) {
        self.add_trait(Some(key.into()), ServiceType::Singleton, cast);
    }
    pub fn add_transient<T: DependencyInjectableService>(&mut self) {
        self.add_struct::<T>(ServiceType::Transient);
    }
    pub fn add_transient_as<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(&mut self, cast: fn(Arc<T>) -> Arc<I>) {
        self.add_trait(None, ServiceType::Transient, cast);
    }
    pub fn add_keyed_transient_as<I: ?Sized + Send + Sync + 'static, T: DependencyInjectableService>(&mut self, key: impl Into<String>, cast: fn(Arc<T>) -> Arc<I>) {
        self.add_trait(Some(key.into()), ServiceType::Transient, cast);
    }

    pub fn add_instance<T: DependencyInjectableService>(&mut self, service: Arc<T>, service_type: ServiceType) {
        assert!(service_type != ServiceType::Transient, "Cannot add {} to ServiceProviderScope as Transient", type_name::<T>());
        assert!(!self.instance_map.contains_key(&TypeId::of::<T>()), "{} already exist in ServiceProviderScope", type_name::<T>());
        let registration = self.add_struct::<T>(service_type);
        registration.instance.set(Arc::new(service)).unwrap();
        // A prebuilt singleton never needs injection. Scoped registrations still need it in child scopes.
        if service_type == ServiceType::Singleton {
            registration.dependencies = Default::default;
        }
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub(crate) fn store_instance<T: DependencyInjectableService>(&mut self, service: Arc<T>) {
        let id = self.instance_map.get(&TypeId::of::<T>()).unwrap_or_else(|| panic!("{}", T::forgot_register_message()));
        let registration = &mut self.registrations[*id];
        assert!(registration.service_type != ServiceType::Transient, "Cannot store a transient service {}", type_name::<T>());
        let value: crate::ArcAny = Arc::new(service);
        if registration.instance.set(value.clone()).is_err() {
            registration.instance = Arc::new(tokio::sync::OnceCell::from(value));
        }
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub(crate) fn store_instace_if_exist<T: DependencyInjectableService>(&mut self, service: Arc<T>) {
        if self.instance_map.contains_key(&TypeId::of::<T>()) {
            self.store_instance(service);
        }
    }

    pub fn create_scope(&self) -> Self {
        Self {
            options: self.options,
            is_child_scope: true,
            registrations: self.registrations.clone(),
            instance_map: self.instance_map.clone(),
            trait_map: self.trait_map.clone(),
        }
    }

    pub(crate) fn select_bindings(&self, id: &TypeId, key: Option<&str>) -> &[usize] {
        let Some(bindings) = self.trait_map.get(id) else { return &[] };
        match key {
            Some(key) => bindings.keyed.get(key).map(Vec::as_slice).unwrap_or_default(),
            None => &bindings.unkeyed,
        }
    }

    pub(crate) fn registration_id(&self, id: &TypeId) -> Option<usize> {
        self.select_bindings(id, None).last().or_else(|| self.instance_map.get(id)).copied()
    }

    pub fn contains_type_id(&self, id: &TypeId) -> bool {
        self.registration_id(id).is_some()
    }
    pub fn contains_service<T: ?Sized + 'static>(&self) -> bool {
        self.contains_type_id(&TypeId::of::<T>())
    }
    pub fn contains_trait<T: ?Sized + 'static>(&self) -> bool {
        !self.select_bindings(&TypeId::of::<T>(), None).is_empty()
    }
    pub fn contains_keyed_trait<T: ?Sized + 'static>(&self, key: &str) -> bool {
        !self.select_bindings(&TypeId::of::<T>(), Some(key)).is_empty()
    }

    /// Returns the last registration of `T`, or `None` when it is not registered, like `GetService` in ASP.NET Core.
    pub async fn try_get_service<T: ?Sized + Send + Sync + 'static>(&self) -> Option<Serv<T>> {
        let id = self.registration_id(&TypeId::of::<T>())?;
        Some(Serv(self.registrations[id].resolve(self, id).await))
    }

    /// Returns the last registration of `T`, like `GetRequiredService` in ASP.NET Core.
    ///
    /// # Panics
    /// When `T` is not registered.
    pub async fn get_service<T: ?Sized + Send + Sync + 'static>(&self) -> Serv<T> {
        match self.try_get_service().await {
            Some(service) => service,
            None => panic!("Service {} not found in scope, did you forget to register it?", type_name::<T>()),
        }
    }

    /// Returns the last registration of `T` under `key`, or `None` when there is none.
    pub async fn try_get_keyed_service<T: ?Sized + Send + Sync + 'static>(&self, key: &str) -> Option<Serv<T>> {
        let id = *self.select_bindings(&TypeId::of::<T>(), Some(key)).last()?;
        Some(Serv(self.registrations[id].resolve(self, id).await))
    }

    /// Returns the last registration of `T` under `key`.
    ///
    /// # Panics
    /// When `T` is not registered under `key`.
    pub async fn get_keyed_service<T: ?Sized + Send + Sync + 'static>(&self, key: &str) -> Serv<T> {
        match self.try_get_keyed_service(key).await {
            Some(service) => service,
            None => panic!("Service {} with key {key:?} not found in scope, did you forget to register it?", type_name::<T>()),
        }
    }

    /// Returns all registrations of the trait `T` in their order, empty when there is none.
    pub async fn get_services<T: ?Sized + Send + Sync + 'static>(&self) -> Servs<T> {
        self.resolve_all(None).await
    }
    pub async fn get_keyed_services<T: ?Sized + Send + Sync + 'static>(&self, key: &str) -> Servs<T> {
        self.resolve_all(Some(key)).await
    }

    async fn resolve_all<T: ?Sized + Send + Sync + 'static>(&self, key: Option<&str>) -> Servs<T> {
        let ids = self.select_bindings(&TypeId::of::<T>(), key);
        let mut values = Vec::with_capacity(ids.len());
        for &id in ids {
            values.push(Serv(self.registrations[id].resolve(self, id).await));
        }
        Servs(values)
    }
}
