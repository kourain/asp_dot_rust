use http::StatusCode;
use serde::{Serialize, Serializer};

use super::{ActionResult, BindError, RoutingError, ValidationError};
use crate::http_context::HttpContext;

/// Creates the response to a request whose values do not fit the parameters of its action, like
/// `ApiBehaviorOptions.InvalidModelStateResponseFactory` in ASP.NET Core.
///
/// Register it before `build()` with
/// `builder.service.add_singleton_as::<dyn InvalidModelStateResponseFactory, ApiErrors>(|service| service)`.
/// Without one, binding ends at the first error, and the router sends it as text.
///
/// ```
/// use asp_dot_rust::{controller::results::Json, macros::DependencyInjectableService, prelude::*};
///
/// #[derive(serde::Serialize)]
/// struct ErrorBody {
///     code: &'static str,
///     errors: ModelState,
/// }
///
/// #[derive(DependencyInjectableService)]
/// struct ApiErrors;
///
/// impl InvalidModelStateResponseFactory for ApiErrors {
///     fn create(&self, _: &HttpContext, model_state: ModelState) -> Box<dyn ActionResult> {
///         // {"code":"INVALID","errors":{"age":["is not plausible"]}}
///         results::bad_request(Json(ErrorBody { code: "INVALID", errors: model_state })).into()
///     }
/// }
/// ```
pub trait InvalidModelStateResponseFactory: Send + Sync {
    fn create(&self, context: &HttpContext, model_state: ModelState) -> Box<dyn ActionResult>;
}

/// The errors of the values that a request supplies, like `ModelStateDictionary` in ASP.NET Core.
///
/// It serializes as an object with the messages of each field: `{"name":["is required"],"age":["is not plausible"]}`.
#[derive(Debug, Default)]
pub struct ModelState {
    errors: Vec<BindError>,
    status: Option<StatusCode>,
}

impl ModelState {
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    /// The errors in the order of the action parameters.
    pub fn errors(&self) -> &[BindError] {
        &self.errors
    }

    /// The status of the response that the router sends without a factory: 404 when the first error is a route
    /// parameter, otherwise 422, or 415 for the media type of a QUERY request.
    pub fn status_code(&self) -> StatusCode {
        self.status.unwrap_or(StatusCode::UNPROCESSABLE_ENTITY)
    }

    /// Adds an error of the field `key`, for example `address.zip`. An empty key stands for the whole model.
    pub fn add_model_error(&mut self, key: impl Into<String>, message: impl Into<String>) {
        self.errors.push(BindError::Validation(ValidationError::new(key, message)));
    }

    /// Adds the errors of a rule, such as [`ControllerActionFieldValidate::length`](super::ControllerActionFieldValidate::length),
    /// or of a nested model.
    pub fn check(&mut self, rule: Result<(), ValidationError>) {
        if let Err(error) = rule {
            self.errors.extend(error.into_list().map(BindError::Validation));
        }
    }

    /// Adds the errors of a nested model below its field: `zip` in the model `address` becomes `address.zip`.
    pub fn check_nested(&mut self, path: &str, model: Result<(), ValidationError>) {
        let Err(error) = model else { return };
        for error in error.into_list() {
            let separator = if path.is_empty() || error.field.is_empty() || error.field.starts_with('[') { "" } else { "." };
            self.add_model_error(format!("{path}{separator}{}", error.field), error.message);
        }
    }

    /// Ends [`Validate::validate`](super::Validate::validate) with all errors at once.
    pub fn into_result(self) -> Result<(), ValidationError> {
        let mut errors = self.errors.iter().map(|error| ValidationError::new(error.field(), error.message()));
        match errors.next() {
            Some(first) => Err(first.with_others(errors.collect())),
            None => Ok(()),
        }
    }

    /// Keeps an error for the factory, so that the other parameters are bound and checked too. Binding ends here
    /// when there is no factory, or when the request itself failed.
    #[doc(hidden)]
    pub fn accept<T>(&mut self, bound: Result<T, BindError>, context: &HttpContext) -> Result<Option<T>, RoutingError> {
        let error = match bound {
            Ok(value) => return Ok(Some(value)),
            Err(error) => error,
        };
        if error.is_request_failure() || !context.service_provider.contains_trait::<dyn InvalidModelStateResponseFactory>() {
            return Err(RoutingError::Bind(error));
        }
        self.status.get_or_insert_with(|| error.status_code_for(&context.request.method));
        match error {
            BindError::Validation(error) => self.check(Err(error)),
            // Every binder of a body finds that the body cannot be used.
            error if error.is_unusable_body() && self.errors.iter().any(BindError::is_unusable_body) => {}
            error => self.errors.push(error),
        }
        Ok(None)
    }
}

impl Serialize for ModelState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut fields: Vec<(&str, Vec<_>)> = Vec::new();
        for error in &self.errors {
            match fields.iter_mut().find(|(field, _)| *field == error.field()) {
                Some((_, messages)) => messages.push(error.message()),
                None => fields.push((error.field(), vec![error.message()])),
            }
        }
        serializer.collect_map(fields)
    }
}
