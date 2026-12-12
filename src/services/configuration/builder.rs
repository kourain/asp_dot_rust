use super::{CfgEntry, CfgEntryAllowReloadFile, ConfigurationService, entry::get_entry};
use crate::{configuration::HyperConfig, dependency_injection::CfgReload};
use serde::de::DeserializeOwned;
use std::{
    any::TypeId,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Default)]
pub struct ConfigurationServiceBuilder {
    _inner: HashMap<TypeId, CfgEntry>,
    /// files in the order they were added, the flag tells if a change of the file reloads the configuration
    _toml_file_path: Vec<(PathBuf, bool)>,
}

impl ConfigurationServiceBuilder {
    pub fn new() -> Self {
        let mut _self = Self::default();
        let default_file = Path::new("appsettings.toml");
        let default_file = std::path::absolute(default_file).unwrap_or_else(|_| default_file.to_path_buf());
        _self.add_toml_file(&default_file, true);
        _self.insert::<crate::configuration::StartupArgsConfiguration>(|_| {});
        _self.insert::<crate::configuration::Environment>(|mode| *mode = crate::configuration::Environment::from_process());
        #[cfg(feature = "websocket")]
        _self.add_web_sockets(|_| {});
        _self.configure_default_entry::<HyperConfig>(
            "hyper_server",
            CfgEntryAllowReloadFile::AllowedFullPaths(vec![default_file]),
        );
        _self
    }
    /// Bind the configuration of type T to the section `key`, it is updated from any file.
    /// Nothing is read here, the value is `None` until the builder is consumed.
    pub fn configure<T>(&mut self, key: &'static str) -> &mut Self
    where
        T: DeserializeOwned + Send + Sync + 'static,
    {
        self.configure_entry::<T>(key, CfgEntryAllowReloadFile::AllowedAll)
    }

    /// Same as `configure`, `allow_file` tells which files may update the configuration.
    pub fn configure_entry<T>(&mut self, toml_key: &'static str, allow_file: CfgEntryAllowReloadFile) -> &mut Self
    where
        T: DeserializeOwned + Send + Sync + 'static,
    {
        let entry = CfgEntry::new::<T>(toml_key, allow_file);
        self._inner.insert(TypeId::of::<T>(), entry);
        self
    }

    pub fn configure_default_entry<T>(&mut self, toml_key: &'static str, allow_file: CfgEntryAllowReloadFile) -> &mut Self
    where
        T: Default + DeserializeOwned + Send + Sync + 'static,
    {
        let entry = CfgEntry::new_with_default_init::<T>(toml_key, allow_file);
        self._inner.insert(TypeId::of::<T>(), entry);
        self
    }

    /// Add a TOML file, `reload_on_change` tells if a change of the file reloads the configuration.
    /// A file that does not exist is skipped, it is read when it is created later.
    pub fn add_toml_file(&mut self, file_path: impl AsRef<Path>, reload_on_change: bool) -> &mut Self {
        let file_path = std::path::absolute(file_path.as_ref()).unwrap_or_else(|_| file_path.as_ref().to_path_buf());
        match self._toml_file_path.iter_mut().find(|(path, _)| *path == file_path) {
            Some((_, watch)) => *watch = reload_on_change,
            None => self._toml_file_path.push((file_path, reload_on_change)),
        }
        self
    }

    /// Insert a configuration of type T made from `T::default()` and `custom`, no file changes it.
    /// A configuration of type T that already exists is replaced.
    pub fn insert<T>(&mut self, custom: impl Fn(&mut T)) -> &mut Self
    where
        T: Default + Send + Sync + 'static,
    {
        let mut value: T = Default::default();
        custom(&mut value);
        self._inner.insert(TypeId::of::<T>(), CfgEntry::from_static_entry(value));
        self
    }

    /// Update an existing configuration (its default if it has no value yet) with `custom`, or insert a new one.
    /// For a configuration bound to a file, `custom` runs again after every value read from a file,
    /// so a change made in code is not lost when the file is loaded or reloaded.
    pub fn update<T>(&mut self, custom: impl Fn(&mut T) + Send + Sync + 'static) -> &mut Self
    where
        T: Default + Clone + Send + Sync + 'static,
    {
        if let Some(instance) = self._inner.get_mut(&TypeId::of::<T>()) {
            let custom = Arc::new(custom);
            let reloader = instance.downcast::<T>();
            let mut new_cfg = (**reloader.capture().unwrap_or_default()).clone();
            custom(&mut new_cfg);
            reloader.0.store(Some(Arc::new(new_cfg)));
            instance.add_post_configure::<T>(move |value| custom(value));
        } else {
            self.insert::<T>(custom);
        }
        self
    }

    /// check if a configuration of type T is registered, it may still have no value
    pub fn contains<T>(&self) -> bool
    where
        T: 'static,
    {
        self._inner.contains_key(&TypeId::of::<T>())
    }

    /// Returns a reloadable handle for a registered configuration.
    /// Panics if `T` has not been registered.
    #[track_caller]
    pub fn get<T>(&self) -> CfgReload<T>
    where
        T: Send + Sync + 'static,
    {
        get_entry(&self._inner)
    }

    pub(crate) fn has_watched_files(&self) -> bool {
        self._toml_file_path.iter().any(|(_, watch)| *watch)
    }

    /// Consumes the registrations and reads each TOML file once, in registration order.
    pub fn build(self) -> ConfigurationService {
        ConfigurationService::from_entries(self._inner, self._toml_file_path)
    }

    #[cfg(test)]
    pub(super) fn watched_files_for_test(&self) -> Vec<PathBuf> {
        self._toml_file_path.iter().filter(|(_, watch)| *watch).map(|(path, _)| path.clone()).collect()
    }

    #[cfg(test)]
    pub(super) fn allow_file_for_test<T: 'static>(&self, full_path_file: &str) -> bool {
        self._inner.get(&TypeId::of::<T>()).is_some_and(|entry| entry.allows_file(full_path_file))
    }
}
