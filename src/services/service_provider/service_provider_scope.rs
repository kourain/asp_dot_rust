use std::{
    any::{Any, TypeId, type_name},
    collections::HashMap,
    sync::Arc,
};

use tokio::sync::OnceCell;

use crate::{
    dependency_injection::{DependencyInjectableService, Serv, Servs},
    services::service_provider::{ServiceInstance, ServiceInstanceType, ServiceType, TraitBinding, TraitBindings, TraitResolver},
};
pub struct ServiceProviderScope {
    _inner_map: HashMap<TypeId, ServiceInstance>,
    /// `TypeId` of `dyn Trait` -> its bindings. Shared between scopes, only written while registering.
    _trait_map: Arc<HashMap<TypeId, TraitBindings>>,
}

/// Resolves `T` from the scope and casts it to `dyn Trait`.
struct CastResolver<T, Tr: ?Sized> {
    cast: fn(Arc<T>) -> Arc<Tr>,
}

#[async_trait::async_trait]
impl<T, Tr> TraitResolver for CastResolver<T, Tr>
where
    T: DependencyInjectableService + Send + Sync + 'static,
    Tr: ?Sized + Send + Sync + 'static,
{
    async fn resolve(&self, scope: &ServiceProviderScope) -> Serv<dyn Any + Send + Sync> {
        let concrete: Arc<T> = scope.get_service::<T>().await.unwrap();
        // Wrap the fat pointer in a second Arc so it can be erased to Any
        Serv(Arc::new((self.cast)(concrete)) as Arc<dyn Any + Send + Sync>)
    }
}
impl ServiceProviderScope {
    pub(crate) fn new() -> Self {
        Self { _inner_map: HashMap::new(), _trait_map: Arc::new(HashMap::new()) }
    }
    pub async fn get_service<T>(&self) -> Serv<T>
    where
        T: DependencyInjectableService + Sized + Send + Sync + 'static,
    {
        let type_id = TypeId::of::<T>();
        match self._inner_map.get(&type_id) {
            Some(instance) => match instance.service_type {
                ServiceType::Singleton | ServiceType::Scope => {
                    let arc_any = instance
                        .instance
                        .get_or_init(|| async {
                            let sv = T::inject(self).await;
                            Serv(Arc::new(sv) as Arc<dyn std::any::Any + Send + Sync>)
                        })
                        .await;
                    Serv::<T>::downcast(arc_any).unwrap_or_else(|_| panic!("Type mismatch when downcasting service: {}", std::any::type_name::<T>()))
                }
                ServiceType::Transient => {
                    let sv = T::inject(self).await;
                    Serv(Arc::new(sv))
                }
            },
            None => {
                panic!("{}", T::forgot_register_message());
            }
        }
    }
    #[track_caller]
    pub fn add_instance<T>(&mut self, service: Arc<T>, service_type: ServiceType)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
    {
        if service_type == ServiceType::Transient {
            let type_name = type_name::<T>();
            panic!("Cann't add {type_name} to ServiceProviderScope as Transient")
        }
        let type_id = TypeId::of::<T>();
        if self.contains_type_id(&type_id) {
            let type_name = type_name::<T>();
            panic!("{type_name} already exist in ServiceProviderScope")
        }
        let instance: Arc<ServiceInstanceType> = Arc::new(OnceCell::new());
        let _ = instance.set(Serv(service));
        self._inner_map.insert(type_id, ServiceInstance { service_type, instance });
    }

    /// Stores a built instance in an existing registration, preserving its lifetime.
    #[track_caller]
    pub(crate) fn store_instance<T>(&mut self, service: Arc<T>)
    where
        T: DependencyInjectableService,
    {
        let registration = self._inner_map.get_mut(&TypeId::of::<T>()).unwrap_or_else(|| panic!("{}", T::forgot_register_message()));
        assert!(registration.service_type != ServiceType::Transient, "Cannot store a transient service {}", type_name::<T>());
        let service: Serv<dyn std::any::Any + Send + Sync> = Serv(service);
        if registration.instance.set(service.clone()).is_err() {
            registration.instance = Arc::new(OnceCell::from(service));
        }
    }
    pub(crate) fn store_instace_if_exist<T>(&mut self, service: Arc<T>)
    where
        T: DependencyInjectableService,
    {
        if self.contains_service::<T>() {
            self.store_instance(service);
        }
    }
    fn add<T>(&mut self, service_type: ServiceType)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
    {
        let type_id = TypeId::of::<T>();
        self._inner_map.insert(
            type_id,
            ServiceInstance {
                service_type,
                instance: Arc::new(OnceCell::new()),
            },
        );
    }
    pub fn add_singleton<T>(&mut self)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
    {
        self.add::<T>(ServiceType::Singleton);
    }
    pub fn add_scope<T>(&mut self)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
    {
        self.add::<T>(ServiceType::Scope);
    }
    pub fn add_transient<T>(&mut self)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
    {
        self.add::<T>(ServiceType::Transient);
    }
    pub fn create_scope(&self) -> ServiceProviderScope {
        ServiceProviderScope { _inner_map: self._inner_map.clone(), _trait_map: self._trait_map.clone() }
    }
    pub fn contains_service<T>(&self) -> bool
    where
        T: 'static,
    {
        let type_id = TypeId::of::<T>();
        self._inner_map.contains_key(&type_id)
    }
    pub fn contains_type_id(&self, type_id: &TypeId) -> bool {
        self._inner_map.contains_key(type_id)
    }
    pub(crate) fn registration(&self, type_id: &TypeId) -> Option<&ServiceInstance> {
        self._inner_map.get(type_id)
    }

    /// Bind `dyn Trait` to an already registered concrete service `T`.
    /// Usage: `scope.bind_trait::<MyService, dyn MyTrait>(|service| service)`.
    /// Binding the same trait more than once is allowed: `get_trait_service` resolves the last binding
    /// and `get_trait_services` resolves all of them in registration order.
    /// The trait must have `Send + Sync` as supertraits, because `dyn Trait + Send + Sync` is a different type from `dyn Trait`.
    #[track_caller]
    pub fn bind_trait<T, Tr>(&mut self, cast: fn(Arc<T>) -> Arc<Tr>)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
        Tr: ?Sized + Send + Sync + 'static,
    {
        self.bind_trait_with_key::<T, Tr>(None, cast);
    }
    /// Same as `bind_trait`, but registered under `key`. Keyed and non-keyed bindings are separate:
    /// a keyed binding is never returned by `get_trait_service`.
    #[track_caller]
    pub fn bind_keyed_trait<T, Tr>(&mut self, key: impl Into<String>, cast: fn(Arc<T>) -> Arc<Tr>)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
        Tr: ?Sized + Send + Sync + 'static,
    {
        self.bind_trait_with_key::<T, Tr>(Some(key.into()), cast);
    }
    #[track_caller]
    fn bind_trait_with_key<T, Tr>(&mut self, key: Option<String>, cast: fn(Arc<T>) -> Arc<Tr>)
    where
        T: DependencyInjectableService + Send + Sync + 'static,
        Tr: ?Sized + Send + Sync + 'static,
    {
        let concrete_id = TypeId::of::<T>();
        if !self._inner_map.contains_key(&concrete_id) {
            let trait_name = type_name::<Tr>();
            let concrete_name = type_name::<T>();
            panic!("Cann't bind {trait_name} to {concrete_name}: {concrete_name} is not registered in ServiceProviderScope");
        }
        let binding = TraitBinding {
            concrete_id,
            resolver: Arc::new(CastResolver::<T, Tr> { cast }),
        };
        let bindings = Arc::make_mut(&mut self._trait_map).entry(TypeId::of::<Tr>()).or_default();
        match key {
            None => bindings.unkeyed.push(binding),
            Some(key) => bindings.keyed.entry(key).or_default().push(binding),
        }
    }
    fn select_bindings(&self, trait_id: &TypeId, key: Option<&str>) -> &[TraitBinding] {
        match self._trait_map.get(trait_id) {
            Some(bindings) => bindings.select(key),
            None => &[],
        }
    }
    async fn resolve_binding<Tr>(&self, binding: &TraitBinding) -> Serv<Tr>
    where
        Tr: ?Sized + Send + Sync + 'static,
    {
        let erased = binding.resolver.resolve(self).await;
        let wrapped = erased.0.downcast::<Arc<Tr>>().unwrap_or_else(|_| panic!("Type mismatch when downcasting trait service: {}", type_name::<Tr>()));
        Serv((*wrapped).clone())
    }
    /// Resolve a service by trait object type (`Serv<dyn Trait>`): the last non-keyed binding.
    pub async fn get_trait_service<Tr>(&self) -> Serv<Tr>
    where
        Tr: ?Sized + Send + Sync + 'static,
    {
        match self.select_bindings(&TypeId::of::<Tr>(), None).last() {
            Some(binding) => self.resolve_binding::<Tr>(binding).await,
            None => panic!("Trait service {} not found in scope", type_name::<Tr>()),
        }
    }
    /// Resolve a keyed trait service (`#[di(key = "..")] Serv<dyn Trait>`): the last binding under `key`.
    pub async fn get_keyed_trait_service<Tr>(&self, key: &str) -> Serv<Tr>
    where
        Tr: ?Sized + Send + Sync + 'static,
    {
        match self.select_bindings(&TypeId::of::<Tr>(), Some(key)).last() {
            Some(binding) => self.resolve_binding::<Tr>(binding).await,
            None => panic!("Trait service {} with key \"{}\" not found in scope", type_name::<Tr>(), key),
        }
    }
    /// Resolve every non-keyed binding (`Servs<dyn Trait>`) in registration order. Empty if nothing is bound.
    pub async fn get_trait_services<Tr>(&self) -> Servs<Tr>
    where
        Tr: ?Sized + Send + Sync + 'static,
    {
        self.resolve_all_bindings::<Tr>(None).await
    }
    /// Resolve every binding under `key` in registration order. Empty if nothing is bound under `key`.
    pub async fn get_keyed_trait_services<Tr>(&self, key: &str) -> Servs<Tr>
    where
        Tr: ?Sized + Send + Sync + 'static,
    {
        self.resolve_all_bindings::<Tr>(Some(key)).await
    }
    async fn resolve_all_bindings<Tr>(&self, key: Option<&str>) -> Servs<Tr>
    where
        Tr: ?Sized + Send + Sync + 'static,
    {
        let bindings = self.select_bindings(&TypeId::of::<Tr>(), key);
        let mut services = Vec::with_capacity(bindings.len());
        for binding in bindings {
            services.push(self.resolve_binding::<Tr>(binding).await);
        }
        Servs(services)
    }
    pub fn contains_trait<Tr>(&self) -> bool
    where
        Tr: ?Sized + 'static,
    {
        !self.select_bindings(&TypeId::of::<Tr>(), None).is_empty()
    }
    pub fn contains_keyed_trait<Tr>(&self, key: &str) -> bool
    where
        Tr: ?Sized + 'static,
    {
        !self.select_bindings(&TypeId::of::<Tr>(), Some(key)).is_empty()
    }
    /// Concrete services a trait dependency resolves to:
    /// every binding for `Servs<dyn Trait>`, the last binding for `Serv<dyn Trait>` (`None` if unbound).
    pub(crate) fn trait_dependency_targets(&self, trait_id: &TypeId, key: Option<&str>, all: bool) -> Option<Vec<TypeId>> {
        let bindings = self.select_bindings(trait_id, key);
        if all {
            return Some(bindings.iter().map(|binding| binding.concrete_id).collect());
        }
        bindings.last().map(|binding| vec![binding.concrete_id])
    }
}
