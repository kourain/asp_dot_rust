//! Logging for the Worker build, written to the Workers console.

#[allow(non_camel_case_types)]
pub struct LOGGER;

impl LOGGER {
    pub fn trace(message: impl Into<String>) {
        worker::console_debug!("{}", message.into());
    }
    pub fn debug(message: impl Into<String>) {
        worker::console_debug!("{}", message.into());
    }
    pub fn info(message: impl Into<String>) {
        worker::console_log!("{}", message.into());
    }
    pub fn warn(message: impl Into<String>) {
        worker::console_warn!("{}", message.into());
    }
    pub fn error(message: impl Into<String>) {
        worker::console_error!("{}", message.into());
    }
}
