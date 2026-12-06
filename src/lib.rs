// private extern internal
extern crate self as asp_dot_rust;

mod application;
pub mod configuration;
pub mod controller;
pub mod dependency_injection;
pub mod extensions;
pub mod hosted_service;
pub mod http_context;
pub mod http_listener;
pub mod logging;
pub mod middleware;
pub mod services;
pub mod macros {
    pub use asp_dot_rust_macros::*;
}
pub mod prelude {
    pub use crate::controller::{
        ActionResult, BindError, Body, Form, FromBody, FromForm, FromOptionBody, FromOptionForm, FromOptionQuery, FromQuery, FromRoute, controller_inject, controller_route, delete, get, head, options, patch, post, put, query, results,
        results::RouteResult,
        ControllerActionFieldValidate, bind, validate, Validate, ValidationError,
    };
    #[allow(deprecated)]
    pub use crate::dependency_injection::Cfg;
    pub use crate::dependency_injection::{CfgOption, CfgReload, CfgRequire, Serv, Servs};
    pub use crate::http_context::{HttpContext, HttpContextRef};
    pub use crate::middleware::Middleware;
    pub use crate::services::app_queue::AppQueueService;
}
pub mod utils;
pub mod third_party {
    pub use async_trait;
    pub use chrono;
    pub use http;
    pub use http_body;
    pub use http_body_util;
    pub use inventory;
    #[cfg(feature = "jwt_auth")]
    pub use jsonwebtoken;
    #[cfg(feature = "basic_auth")]
    pub use base64;
    pub use matchit;
    pub use quick_xml;
    pub use regex;
    pub use serde;
    pub use serde_json;
    pub use serde_urlencoded;
    pub use tokio;
    pub use toml;
    pub use urlencoding;
    pub use uuid;
}

pub use application::{Application, ApplicationBuilder};

pub type MutexAsync<T> = tokio::sync::Mutex<T>;
pub type ArcAny = std::sync::Arc<dyn std::any::Any + Send + Sync + 'static>;
