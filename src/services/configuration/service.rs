use super::{CfgEntry, ConfigurationServiceBuilder, builder::default_file, entry::get_entry, layers::Layers, toml_error::describe_syntax_error};
use crate::{configuration::StartupArgsConfiguration, dependency_injection::CfgReload, logging::{LOGGER, LogLevel}};
use asp_dot_rust_macros::inject;
use std::{
    any::TypeId,
    collections::{HashMap, HashSet},
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub struct ConfigurationService {
    _inner: HashMap<TypeId, CfgEntry>,
    /// files in the order they were added, the flag tells if a change of the file reloads the configuration
    _toml_file_path: Vec<(PathBuf, bool)>,
    layers: Layers,
}

impl ConfigurationService {
    pub(super) fn from_entries(entries: HashMap<TypeId, CfgEntry>, files: Vec<(PathBuf, bool)>) -> Self {
        let arguments = entries.get(&TypeId::of::<StartupArgsConfiguration>()).map(|entry| entry.downcast::<StartupArgsConfiguration>().capture());
        let service = Self {
            layers: Layers::new(arguments.as_ref().and_then(|arguments| arguments.as_deref())),
            _inner: entries,
            _toml_file_path: files,
        };
        for (priority, (path, _)) in service._toml_file_path.iter().enumerate() {
            service.apply_toml_file(priority, path, std::fs::read_to_string(path), true);
        }
        for entry in service._inner.values() {
            entry.update_without_file(&service.layers);
        }
        service
    }
}

#[inject]
impl ConfigurationService {
    pub fn new() -> Self {
        ConfigurationServiceBuilder::new().build()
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

    pub(crate) fn registration_problem<T: Send + Sync + 'static, const REQUIRE_VALUE: bool>(&self) -> Option<&'static str> {
        match self._inner.get(&TypeId::of::<T>()) {
            None => Some("is not registered"),
            Some(entry) if REQUIRE_VALUE && !entry.downcast::<T>().capture().has_value() => Some("has no value"),
            Some(_) => None,
        }
    }

    /// paths of the files that reload the configuration when they change
    pub(crate) fn watched_files(&self) -> Vec<PathBuf> {
        self._toml_file_path.iter().filter(|(_, watch)| *watch).map(|(path, _)| path.clone()).collect()
    }

    pub(crate) async fn reload_toml_file_paths(&self, file_paths: HashSet<PathBuf>) {
        for (priority, (path, watch)) in self._toml_file_path.iter().enumerate() {
            if *watch && file_paths.contains(path) {
                self.apply_toml_file(priority, path, tokio::fs::read_to_string(path).await, false);
            }
        }
    }

    /// a file that cannot be read or parsed is skipped, the current values are kept
    fn apply_toml_file(&self, priority: usize, file_path: &Path, content: std::io::Result<String>, is_firsttime: bool) {
        match content {
            Ok(toml_content) => match toml::from_str::<toml::Value>(&toml_content) {
                Ok(toml_value) => {
                    for entry in self._inner.values() {
                        entry.update_from_toml(priority, &toml_value, &self.layers, file_path.to_str().unwrap_or_default(), is_firsttime);
                    }
                }
                Err(e) => LOGGER::error(format!("Skipped {}: failed to parse ({})", file_path.display(), describe_syntax_error(&e, &toml_content))),
            },
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let level = if file_path == default_file() { LogLevel::Info } else { LogLevel::Error };
                LOGGER::log(level, format!("Configuration file {} does not exist, skipped", file_path.display()));
            }
            Err(e) => LOGGER::error(format!("Skipped {}: failed to read ({})", file_path.display(), e)),
        }
    }
}
