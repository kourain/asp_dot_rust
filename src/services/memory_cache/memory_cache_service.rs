use crate::macros::DependencyInjectableService;
use dashmap::mapref::entry::Entry;
use std::time::{Duration, Instant};

struct CacheItem {
    value: Box<dyn std::any::Any + Send + Sync>,
    expiration: Option<Instant>,
}

impl CacheItem {
    fn new<T: 'static + Send + Sync>(value: T, exp_seconds: Option<u64>) -> Self {
        Self {
            value: Box::new(value),
            // A lifetime beyond what `Instant` can represent never expires.
            expiration: exp_seconds.and_then(|seconds| Instant::now().checked_add(Duration::from_secs(seconds))),
        }
    }

    fn is_expired(&self) -> bool {
        self.expiration.is_some_and(|deadline| deadline <= Instant::now())
    }
}

#[derive(Default, DependencyInjectableService)]
pub struct MemoryCacheService {
    #[di(default)]
    _inner: dashmap::DashMap<std::any::TypeId, dashmap::DashMap<String, CacheItem>>,
}
impl MemoryCacheService {
    pub fn set<T>(&self, key: &str, value: T, exp_seconds: Option<u64>)
    where
        T: 'static + Send + Sync + Clone + Sized,
    {
        let type_id = std::any::TypeId::of::<T>();
        let type_map = self._inner.entry(type_id).or_default();
        type_map.insert(key.to_string(), CacheItem::new(value, exp_seconds));
    }
    pub fn get<T>(&self, key: &str) -> Option<T>
    where
        T: 'static + Send + Sync + Clone,
    {
        let type_id = std::any::TypeId::of::<T>();
        if let Some(type_map) = self._inner.get(&type_id)
            && let Some(value) = type_map.get(key)
            && !value.is_expired()
        {
            return value.value.downcast_ref::<T>().cloned();
        }
        None
    }
    pub fn remove<T>(&self, key: &str)
    where
        T: 'static + Send + Sync,
    {
        let type_id = std::any::TypeId::of::<T>();
        if let Some(type_map) = self._inner.get(&type_id) {
            type_map.remove(key);
        }
    }
    pub fn clear<T>(&self)
    where T: 'static + Send + Sync {
        let type_id = std::any::TypeId::of::<T>();
        if let Some(type_map) = self._inner.get(&type_id) {
            type_map.clear();
        }
    }
    pub fn get_or_update<T, F>(&self, key: &str, value_factory: F, exp_seconds: Option<u64>) -> T
    where
        T: 'static + Send + Sync + Clone,
        F: FnOnce() -> T
    {
        if let Some(value) = self.get::<T>(key) {
            return value;
        }
        let value = value_factory();
        let type_map = self._inner.entry(std::any::TypeId::of::<T>()).or_default();
        let new_item = || CacheItem::new(value, exp_seconds);
        let entry = match type_map.entry(key.to_string()) {
            Entry::Occupied(mut entry) => {
                if entry.get().is_expired() {
                    *entry.get_mut() = new_item();
                }
                entry.into_ref()
            }
            Entry::Vacant(entry) => entry.insert(new_item()),
        };
        entry.value.downcast_ref::<T>().cloned().unwrap()
    }
    /// Concurrent misses may run multiple factories. An unexpired value inserted while a factory
    /// is running takes precedence over that factory's result.
    pub async fn get_or_update_async<T, F>(&self, key: &str, value_factory: F, exp_seconds: Option<u64>) -> Option<T>
    where
        T: 'static + Send + Sync + Clone,
        F: AsyncFnOnce() -> T,
    {
        if let Some(value) = self.get::<T>(key) {
            return Some(value);
        }
        let value = value_factory().await;
        Some(self.get_or_update(key, || value, exp_seconds))
    }
    pub fn release_expired_cache(&self) {
        for type_map in self._inner.iter() {
            type_map.value().retain(|_, item| !item.is_expired());
        }
    }
}
