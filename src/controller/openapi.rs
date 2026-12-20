//! What `#[controller_route]` records about an action for the OpenAPI document: its responses
//! from `#[produces]`, and its route, query, body and form parameters from its signature.
//!
//! The macro always emits these calls. Without the `openapi` feature they record nothing.

use std::marker::PhantomData;

/// Builds the JSON schema of a type and registers the schemas it references.
#[cfg(feature = "openapi")]
pub type SchemaFn = fn(&mut schemars::SchemaGenerator) -> schemars::Schema;

/// Without the `openapi` feature no schema is built.
#[cfg(not(feature = "openapi"))]
pub type SchemaFn = fn();

/// A response that an action declares with `#[produces(status)]` or `#[produces(status, Type)]`.
#[derive(Debug, Clone, Copy)]
pub struct ProducesResponse {
    pub status: u16,
    /// The body schema, `None` for a response without a body.
    #[cfg_attr(not(feature = "openapi"), allow(dead_code))]
    pub(crate) schema: Option<SchemaFn>,
}

impl ProducesResponse {
    /// A response without a body, such as 204.
    #[track_caller]
    pub fn empty(status: u16) -> Self {
        Self::check(status);
        Self { status, schema: None }
    }

    /// A response whose body is described by the JSON schema of `T`. `T` is `()` for a response without a body.
    #[cfg(feature = "openapi")]
    #[track_caller]
    pub fn of<T: ?Sized + schemars::JsonSchema + 'static>(status: u16) -> Self {
        Self::check(status);
        let has_body = std::any::TypeId::of::<T>() != std::any::TypeId::of::<()>();
        let schema: SchemaFn = |generator| generator.subschema_for::<T>();
        Self { status, schema: has_body.then_some(schema) }
    }

    /// Without the `openapi` feature nothing is documented, so any type is accepted.
    #[cfg(not(feature = "openapi"))]
    #[track_caller]
    pub fn of<T: ?Sized>(status: u16) -> Self {
        Self::empty(status)
    }

    #[track_caller]
    fn check(status: u16) {
        assert!((100..=599).contains(&status), "#[produces] status {status} is not an HTTP status code between 100 and 599");
    }
}

/// Where a parameter is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterLocation {
    /// `FromRoute<T>`
    Path,
    /// `FromQuery<T>` and `FromOptionQuery<T>`
    Query,
}

/// A route or query parameter of an action.
#[derive(Debug, Clone, Copy)]
pub struct ParameterDoc {
    pub name: &'static str,
    pub location: ParameterLocation,
    pub required: bool,
    #[cfg_attr(not(feature = "openapi"), allow(dead_code))]
    pub(crate) schema: Option<SchemaFn>,
}

impl ParameterDoc {
    pub fn new(name: &'static str, location: ParameterLocation, required: bool, schema: Option<SchemaFn>) -> Self {
        Self { name, location, required, schema }
    }
}

/// How the request body is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyEncoding {
    /// `Body<T>` and `FromBody<T>`: JSON or XML, text for `Body<String>`.
    Serialized,
    /// `Form<T>` and `FromForm<T>`: `application/x-www-form-urlencoded`.
    Form,
}

#[cfg(feature = "openapi")]
/// One field of the body read with `FromBody<T>` or `FromForm<T>`.
#[derive(Debug, Clone, Copy)]
pub struct BodyFieldDoc {
    pub name: &'static str,
    pub required: bool,
    pub(crate) schema: Option<SchemaFn>,
}

#[cfg(feature = "openapi")]
/// The request body of an action.
#[derive(Debug, Clone)]
pub struct RequestBodyDoc {
    pub encoding: BodyEncoding,
    pub required: bool,
    pub content: RequestBodyContent,
}

#[cfg(feature = "openapi")]
#[derive(Debug, Clone)]
pub enum RequestBodyContent {
    /// The whole body: `Body<T>` or `Form<T>`.
    Whole(Option<SchemaFn>),
    /// The fields of an object read one by one: `FromBody<T>` or `FromForm<T>`.
    Fields(Vec<BodyFieldDoc>),
}

#[cfg(feature = "openapi")]
/// Everything documented about one action.
#[derive(Debug, Clone, Default)]
pub struct ActionDoc {
    pub produces: Vec<ProducesResponse>,
    pub parameters: Vec<ParameterDoc>,
    pub request_body: Option<RequestBodyDoc>,
}

#[cfg(feature = "openapi")]
impl ActionDoc {
    /// A response with the same status is replaced, so an action overrides what its controller declares.
    pub(crate) fn add_produces(&mut self, response: ProducesResponse) {
        match self.produces.iter_mut().find(|existing| existing.status == response.status) {
            Some(existing) => *existing = response,
            None => self.produces.push(response),
        }
    }

    pub(crate) fn add_body_field(&mut self, encoding: BodyEncoding, field: BodyFieldDoc) {
        match &mut self.request_body {
            Some(RequestBodyDoc { content: RequestBodyContent::Fields(fields), required, .. }) => {
                *required |= field.required;
                fields.push(field);
            }
            _ => {
                self.request_body = Some(RequestBodyDoc { encoding, required: field.required, content: RequestBodyContent::Fields(vec![field]) });
            }
        }
    }
}

/// Picks the schema of `T`: its `JsonSchema` impl when it has one, otherwise no schema.
/// The macro calls `(&&SchemaOf::<T>::new()).schema()`, which prefers [`SchemaFromJsonSchema`].
#[doc(hidden)]
pub struct SchemaOf<T: ?Sized>(PhantomData<T>);

impl<T: ?Sized> SchemaOf<T> {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

#[doc(hidden)]
pub trait SchemaFromJsonSchema {
    fn schema(&self) -> Option<SchemaFn>;
}

#[cfg(feature = "openapi")]
impl<T: ?Sized + schemars::JsonSchema> SchemaFromJsonSchema for &SchemaOf<T> {
    fn schema(&self) -> Option<SchemaFn> {
        Some(|generator| generator.subschema_for::<T>())
    }
}

#[doc(hidden)]
pub trait SchemaFallback {
    fn schema(&self) -> Option<SchemaFn>;
}

impl<T: ?Sized> SchemaFallback for SchemaOf<T> {
    fn schema(&self) -> Option<SchemaFn> {
        None
    }
}
