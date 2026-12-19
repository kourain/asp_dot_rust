use super::{ConfigurationServiceBuilder, logging::LOGGER};
use serde::de::DeserializeOwned;
use std::any::type_name;
use worker::Env;

/// Loads one configuration from the Worker `Env` into the builder, in `ApplicationBuilder::build`.
pub(super) type EnvConfiguration = Box<dyn FnOnce(&Env, &mut ConfigurationServiceBuilder)>;

/// Registers T from the binding `name`, or without a value when it is missing or does not fit T.
pub(super) fn from_env<T>(name: &'static str) -> EnvConfiguration
where
    T: DeserializeOwned + Send + Sync + 'static,
{
    Box::new(move |env, configuration| {
        configuration.insert_optional::<T>(name, read_env::<T>(env, name));
    })
}

/// The binding `name` deserialized into T, `None` if it is missing or does not fit T.
fn read_env<T: DeserializeOwned>(env: &Env, name: &str) -> Option<T> {
    let binding = worker::js_sys::Reflect::get(env, &name.into()).ok()?;
    if binding.is_undefined() {
        return None;
    }
    // Not `Env::object_var`: it rejects text values, and vars and secrets are usually text.
    serde_wasm_bindgen::from_value::<T>(binding)
        .inspect_err(|e| LOGGER::error(format!("Env binding {name} cannot be read as {}: {e}", type_name::<T>())))
        .ok()
}
