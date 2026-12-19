use std::collections::HashMap;

use crate::{
    AspError, AspResult,
    controller::{ActionResult, BindError, results},
    services::routing::RouteAttributeMap,
};

#[deprecated(note = "Routing will be removed, use Controller instead")]
pub use crate::controller::Controller as Routing;

/// A failure to dispatch an action, bind its arguments, or run it.
#[derive(Debug)]
pub enum RoutingError {
    ActionNotFound,
    /// Binding ended with this error. The router sends it as text.
    Bind(BindError),
    /// The response comes from the `InvalidModelStateResponseFactory`.
    InvalidModel(super::ModelState),
    Action(AspError),
}

impl From<BindError> for RoutingError {
    fn from(error: BindError) -> Self {
        Self::Bind(error)
    }
}

/// Converts a controller action's return value to the dispatch result.
#[doc(hidden)]
pub trait IntoActionResult<'a> {
    fn into_action_result(self) -> Result<Box<dyn ActionResult + 'a>, RoutingError>;
}

impl<'a, T: Into<Box<dyn ActionResult + 'a>>> IntoActionResult<'a> for T {
    fn into_action_result(self) -> Result<Box<dyn ActionResult + 'a>, RoutingError> {
        Ok(self.into())
    }
}

impl<'a, T: Into<Box<dyn ActionResult + 'a>>> IntoActionResult<'a> for AspResult<T> {
    fn into_action_result(self) -> Result<Box<dyn ActionResult + 'a>, RoutingError> {
        self.map(Into::into).map_err(RoutingError::Action)
    }
}

impl<'a> IntoActionResult<'a> for AspResult {
    fn into_action_result(self) -> Result<Box<dyn ActionResult + 'a>, RoutingError> {
        self.map(|()| results::no_content().into()).map_err(RoutingError::Action)
    }
}

/// An `Err` that is itself an action result is written as the response.
impl<'a, T: Into<Box<dyn ActionResult + 'a>>, E: ActionResult + 'a> IntoActionResult<'a> for Result<T, E> {
    fn into_action_result(self) -> Result<Box<dyn ActionResult + 'a>, RoutingError> {
        Ok(match self {
            Ok(result) => result.into(),
            Err(result) => Box::new(result),
        })
    }
}

impl<'a, E: ActionResult + 'a> IntoActionResult<'a> for Result<(), E> {
    fn into_action_result(self) -> Result<Box<dyn ActionResult + 'a>, RoutingError> {
        Ok(match self {
            Ok(()) => results::no_content().into(),
            Err(result) => Box::new(result),
        })
    }
}

#[derive(Debug)]
pub struct ActionRoute {
    pub action_name: &'static str,
    pub method: Vec<&'static str>,
    pub route: &'static str,
    pub route_attribute_map: RouteAttributeMap,
}

impl ActionRoute {
    pub fn new(action_name: &'static str, method: Vec<&'static str>, route: &'static str) -> Self {
        Self {
            action_name,
            method,
            route,
            route_attribute_map: HashMap::default(),
        }
    }

    /// Sets an attribute of this route, an attribute with the same key is replaced.
    /// Read the value with `EndpointMetadata::get::<T>` using its exact stored type.
    pub fn with_attribute<V: std::any::Any + Send + Sync + 'static>(mut self, key: &'static str, value: V) -> Self {
        self.route_attribute_map.insert(key, Box::new(value));
        self
    }
}
