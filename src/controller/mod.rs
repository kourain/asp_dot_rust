//! Register controller actions with `ApplicationBuilder::add_controllers`.
//! The constructor receives the request's `HttpContext`. The action below
//! overrides the controller's default rate limit and accepts up to 10 MiB.
//!
//! ```
//! use asp_dot_rust::{
//!     api_controller, controller::{attr, max_body_size, route},
//!     prelude::*,
//! };
//!
//! api_controller!(pub FilesController {});
//!
//! #[controller_route("files")]
//! #[attr(rate_limit = 100)]
//! #[controller_inject]
//! impl FilesController {
//!     fn new(http_context: HttpContext) -> Self {
//!         Self { http_context }
//!     }
//!
//!     #[route(["POST", "PUT"], "/upload")]
//!     #[max_body_size(10 * 1024 * 1024)]
//!     #[attr(rate_limit = 5u8)]
//!     pub async fn upload(&self, #[validate(length(1, 80))] name: FromQuery<String>) -> impl ActionResult {
//!         results::ok(format!("Accepted {}", *name))
//!     }
//! }
//! ```

pub mod action_params;
mod action_result;
mod model_state;
pub mod macro_rules;
pub(crate) mod routing;
pub mod validation;

use crate::dependency_injection::DependencyInjectableController;
pub use crate::macros::{action_timeout, attr, bind, controller_inject, controller_route, delete, get, head, max_body_size, options, patch, post, put, query, route, validate};
pub use action_params::{
    BindError, Body, FieldError, Form, FromBody, FromForm, FromOptionBody, FromOptionForm, FromOptionQuery, FromParamField, FromParamValue, FromQuery, FromRoute, OptionalField, RequiredField,
};
pub(crate) use action_result::write_result;
pub use action_result::{ActionResult, results, write_borrowed_result};
pub use model_state::{InvalidModelStateResponseFactory, ModelState};
pub use routing::*;
pub use crate::macros::allow_anonymous;
pub use crate::macros::Validate;
pub use validation::{ControllerActionFieldValidate, Validate, ValidationError};

#[async_trait::async_trait]
pub trait Controller: DependencyInjectableController + Send + 'static {
    /// Return an owned result for the router to write after dropping the
    /// controller, or `None` to leave the response as the action wrote it.
    async fn routing(&mut self, method_name: &'static str) -> Result<Option<Box<dyn ActionResult>>, RoutingError>;
}
