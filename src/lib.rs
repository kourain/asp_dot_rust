// private extern internal
extern crate self as asp_dot_rust;

mod application;
#[cfg(feature = "graphql")]
mod graphql;
pub mod configuration;
#[cfg(feature = "controller")]
pub mod controller;
pub mod dependency_injection;
mod error;
pub mod extensions;
pub mod hosted_service;
pub mod http_context;
pub mod http_listener;
pub mod logging;
pub mod middleware;
pub mod services;
pub mod macros {
    #[cfg(feature = "controller")]
    pub use asp_dot_rust_macros::*;
    #[cfg(not(feature = "controller"))]
    pub use asp_dot_rust_macros::{DependencyInjectableMiddleware, DependencyInjectableService, di, inject, middleware};
}
pub mod prelude {
    #[cfg(feature = "controller")]
    pub use crate::controller::{
        ActionResult, BindError, Body, ControllerActionFieldValidate, Form, FromBody, FromForm, FromOptionBody, FromOptionForm, FromOptionQuery, FromQuery, FromRoute, Validate, ValidationError,
        action_timeout, bind, controller_inject, controller_route, delete, get, head, options, patch, post, put, query, results, results::RouteResult, validate,
    };
    #[cfg(feature = "controller")]
    pub use crate::controller::{InvalidModelStateResponseFactory, ModelState};
    #[allow(deprecated)]
    pub use crate::dependency_injection::Cfg;
    pub use crate::dependency_injection::{CfgOption, CfgReload, CfgRequire, Serv, Servs};
    #[cfg(feature = "controller")]
    pub use crate::controller::allow_anonymous;
    pub use crate::http_context::HttpContext;
    #[allow(deprecated)]
    pub use crate::http_context::HttpContextRef;
    pub use crate::middleware::Middleware;
    pub use crate::services::app_queue::AppQueueService;
    pub use crate::{AspError, AspResult, HttpErrorResponse};
}
pub mod utils;
pub mod third_party {
    #[cfg(feature = "graphql")]
    pub use async_graphql;
    pub use async_trait;
    #[cfg(feature = "basic_auth")]
    pub use base64;
    pub use http;
    pub use http_body;
    pub use http_body_util;
    #[cfg(feature = "controller")]
    pub use inventory;
    #[cfg(feature = "jwt_auth")]
    pub use jsonwebtoken;
    pub use matchit;
    #[cfg(feature = "controller")]
    pub use quick_xml;
    pub use regex;
    pub use serde;
    pub use serde_json;
    #[cfg(feature = "controller")]
    pub use serde_urlencoded;
    pub use time;
    pub use tokio;
    pub use toml;
    pub use urlencoding;
    pub use uuid;
}

pub use application::{Application, ApplicationBuilder};
pub use error::{AspError, AspResult, HttpErrorResponse};

pub type MutexAsync<T> = tokio::sync::Mutex<T>;
pub type ArcAny = std::sync::Arc<dyn std::any::Any + Send + Sync + 'static>;
