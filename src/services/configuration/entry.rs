use super::{
    layers::Layers,
    value::{KEY_SEPARATOR, Value},
};
use crate::{ArcAny, dependency_injection::CfgReload, logging::LOGGER};
use std::any::Any;
use arc_swap::ArcSwapOption;
use regex::Regex;
use serde::de::DeserializeOwned;
use std::{
    any::TypeId,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Value of an entry: `None` until the entry is loaded. Every `CfgReload` of the entry shares it,
/// so a reload is seen by all of them.
pub type EntryValue<T> = Arc<ArcSwapOption<T>>;

/// Which changed TOML files may update an entry.
pub enum CfgEntryAllowReloadFile {
    /// Files can supply the initial value during build. Later file changes are ignored.
    NotAllowed,
    /// The entry is updated only from these files, a file matches when its path ends with the given path, e.g. `appsettings.toml`.
    AllowedFileNames(Vec<&'static str>),
    /// the entry is updated only from these file_full_paths
    AllowedFullPaths(Vec<PathBuf>),
    /// The entry is updated only from files whose full path matches the pattern.
    AllowedRegexPattern(Regex),
    /// The entry is updated from any file.
    AllowedAll,
}

impl CfgEntryAllowReloadFile {
    pub fn is_allow(&self, full_path_file: &str) -> bool {
        match self {
            CfgEntryAllowReloadFile::NotAllowed => false,
            CfgEntryAllowReloadFile::AllowedFileNames(allowed_files) => allowed_files.iter().any(|file| Path::new(full_path_file).ends_with(file)),
            CfgEntryAllowReloadFile::AllowedFullPaths(allowed_files) => allowed_files.iter().any(|file| full_path_file == file),
            CfgEntryAllowReloadFile::AllowedRegexPattern(pattern) => pattern.is_match(full_path_file),
            CfgEntryAllowReloadFile::AllowedAll => true,
        }
    }
    pub fn is_not_allowed(&self) -> bool {
        match self {
            CfgEntryAllowReloadFile::NotAllowed => true,
            _ => false,
        }
    }
}

/// A change made in code, applied again after every value read from the other sources.
type PostConfigure = Box<dyn Fn(&mut dyn Any) + Send + Sync>;

/// Reads an entry from the priority of its file, if it has one, the value, and the name of its source.
type Updator = Box<dyn Fn(Option<usize>, Value, &str, &[PostConfigure]) + Send + Sync>;

pub struct CfgEntry {
    /// an `EntryValue<T>` of the type the entry was made for
    value: ArcAny,
    type_name: &'static str,
    key: &'static str,
    updator: Option<Updator>,
    allow_file: CfgEntryAllowReloadFile,
    post_configures: Vec<PostConfigure>,
}

impl CfgEntry {
    /// An entry bound to the section `toml_key`, its value is `None` until a file or another source loads it.
    pub(crate) fn create_new<T>(toml_key: &'static str, allow_file: CfgEntryAllowReloadFile, default_value: EntryValue<T>) -> Self
    where
        T: DeserializeOwned + Send + Sync + 'static,
    {
        let target = default_value.clone();
        // Missing or invalid sections retain the last successful value and its priority.
        let winning_file = std::sync::Mutex::new(None);
        let updator: Updator = Box::new(move |priority, value, source, post_configures| {
            let mut winner = winning_file.lock().unwrap();
            if *winner > priority {
                return;
            }
            match value.read::<T>() {
                Ok(mut new_value) => {
                    for post_configure in post_configures {
                        post_configure(&mut new_value);
                    }
                    *winner = priority;
                    target.store(Some(Arc::new(new_value)));
                }
                Err(error) => LOGGER::warn(format!("Failed to parse [{toml_key}] of {source} as {}: {}", std::any::type_name::<T>(), error.describe(toml_key))),
            }
        });
        Self {
            value: default_value as ArcAny,
            type_name: std::any::type_name::<T>(),
            key: toml_key,
            updator: Some(updator),
            allow_file,
            post_configures: Vec::new(),
        }
    }
    pub fn new<T>(toml_key: &'static str, allow_file: CfgEntryAllowReloadFile) -> Self
    where
        T: DeserializeOwned + Send + Sync + 'static,
    {
        let value: EntryValue<T> = Arc::new(ArcSwapOption::empty());
        Self::create_new(toml_key, allow_file, value)
    }
    pub fn new_with_default_init<T>(toml_key: &'static str, allow_file: CfgEntryAllowReloadFile) -> Self
    where
        T: Default + DeserializeOwned + Send + Sync + 'static,
    {
        let value: EntryValue<T> = Arc::new(ArcSwapOption::new(Some(Arc::new(T::default()))));
        Self::create_new(toml_key, allow_file, value)
    }
    /// An entry with a value that no other source changes.
    pub fn from_static_entry<T>(value: T) -> Self
    where
        T: Send + Sync + 'static,
    {
        let value: EntryValue<T> = Arc::new(ArcSwapOption::from_pointee(value));
        Self {
            value: value as ArcAny,
            type_name: std::any::type_name::<T>(),
            key: "",
            updator: None,
            allow_file: CfgEntryAllowReloadFile::NotAllowed,
            post_configures: Vec::new(),
        }
    }

    /// Keeps `custom` so it runs again on every value read from a file.
    /// An entry that no file updates does not keep it.
    pub(crate) fn add_post_configure<T: 'static>(&mut self, custom: impl Fn(&mut T) + Send + Sync + 'static) {
        if self.updator.is_none() {
            return;
        }
        self.post_configures.push(Box::new(move |value: &mut dyn Any| {
            if let Some(value) = value.downcast_mut::<T>() {
                custom(value);
            }
        }));
    }

    /// A section that is not in this file keeps the current value.
    pub(super) fn update_from_toml(&self, priority: usize, toml_value: &toml::Value, layers: &Layers, full_path_file: &str, is_first_time: bool) {
        if let Some(updator) = &self.updator
            && (self.allow_file.is_allow(full_path_file) || (is_first_time && self.allow_file.is_not_allowed()))
            && let Some(section) = self.key.split(KEY_SEPARATOR).try_fold(toml_value, |table, key| table.get(key))
            && let Some(value) = layers.merge(self.key, Some(section.clone().into()))
        {
            match layers.contains(self.key) {
                true => updator(Some(priority), value, &format!("{full_path_file}, environment variables and startup arguments"), &self.post_configures),
                false => updator(Some(priority), value, full_path_file, &self.post_configures),
            }
        }
    }

    /// Reads an entry that no file has supplied.
    pub(super) fn update_without_file(&self, layers: &Layers) {
        if let Some(updator) = &self.updator
            && let Some(value) = layers.merge(self.key, None)
        {
            updator(None, value, "environment variables and startup arguments", &self.post_configures);
        }
    }

    #[track_caller]
    pub fn downcast<T>(&self) -> CfgReload<T>
    where
        T: Send + Sync + 'static,
    {
        match self.value.clone().downcast::<ArcSwapOption<T>>() {
            Ok(value) => CfgReload(value),
            Err(_) => panic!("Configuration entry of type {} was asked as {}", self.type_name, std::any::type_name::<T>()),
        }
    }
}

#[track_caller]
pub(super) fn get_entry<T: Send + Sync + 'static>(entries: &HashMap<TypeId, CfgEntry>) -> CfgReload<T> {
    entries
        .get(&TypeId::of::<T>())
        .unwrap_or_else(|| {
            panic!(
                "Configuration of type {} was not registered, use `ConfigurationServiceBuilder::configure::<T>(key)`",
                std::any::type_name::<T>()
            )
        })
        .downcast::<T>()
}
