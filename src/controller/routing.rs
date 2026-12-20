use std::collections::HashMap;

use crate::{
    AspError, AspResult,
    controller::{ActionResult, BindError, results},
    controller::openapi::{BodyEncoding, ParameterDoc, ProducesResponse, SchemaFn},
    services::routing::RouteAttributeMap,
};

#[cfg(feature = "openapi")]
use crate::controller::openapi::{ActionDoc, BodyFieldDoc, RequestBodyContent, RequestBodyDoc};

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

#[derive(Debug)]
pub struct ActionRoute {
    pub action_name: &'static str,
    pub method: Vec<&'static str>,
    pub route: &'static str,
    pub route_attribute_map: RouteAttributeMap,
    /// What the OpenAPI document shows for this action.
    #[cfg(feature = "openapi")]
    pub(crate) doc: ActionDoc,
}

impl ActionRoute {
    pub fn new(action_name: &'static str, method: Vec<&'static str>, route: &'static str) -> Self {
        Self {
            action_name,
            method,
            route,
            route_attribute_map: HashMap::default(),
            #[cfg(feature = "openapi")]
            doc: ActionDoc::default(),
        }
    }

    /// Sets an attribute of this route, an attribute with the same key is replaced.
    /// Read the value with `EndpointMetadata::get::<T>` using its exact stored type.
    pub fn with_attribute<V: std::any::Any + Send + Sync + 'static>(mut self, key: &'static str, value: V) -> Self {
        self.route_attribute_map.insert(key, Box::new(value));
        self
    }

    /// Documents a response. A response with the same status is replaced, so an action
    /// overrides what its controller declares. `#[produces(status, Type)]` calls it.
    #[cfg_attr(not(feature = "openapi"), allow(unused_mut, unused_variables))]
    pub fn with_produces(mut self, response: ProducesResponse) -> Self {
        #[cfg(feature = "openapi")]
        self.doc.add_produces(response);
        self
    }

    /// Documents a route or query parameter. `#[controller_route]` calls it for each binder.
    #[doc(hidden)]
    #[cfg_attr(not(feature = "openapi"), allow(unused_mut, unused_variables))]
    pub fn with_parameter(mut self, parameter: ParameterDoc) -> Self {
        #[cfg(feature = "openapi")]
        self.doc.parameters.push(parameter);
        self
    }

    /// Documents the whole request body, read with `Body<T>` or `Form<T>`.
    #[doc(hidden)]
    #[cfg_attr(not(feature = "openapi"), allow(unused_mut, unused_variables))]
    pub fn with_request_body(mut self, encoding: BodyEncoding, required: bool, schema: Option<SchemaFn>) -> Self {
        #[cfg(feature = "openapi")]
        {
            self.doc.request_body = Some(RequestBodyDoc { encoding, required, content: RequestBodyContent::Whole(schema) });
        }
        self
    }

    /// Documents one field of the request body, read with `FromBody<T>` or `FromForm<T>`.
    #[doc(hidden)]
    #[cfg_attr(not(feature = "openapi"), allow(unused_mut, unused_variables))]
    pub fn with_body_field(mut self, encoding: BodyEncoding, name: &'static str, required: bool, schema: Option<SchemaFn>) -> Self {
        #[cfg(feature = "openapi")]
        self.doc.add_body_field(encoding, BodyFieldDoc { name, required, schema });
        self
    }
}
