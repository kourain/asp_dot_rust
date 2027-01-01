use http::{Method, StatusCode};
use std::{borrow::Cow, fmt};
use crate::controller::ValidationError;

/// Error returned when binding a request parameter fails.
#[derive(Debug)]
pub enum BindError {
    /// Path parameter is missing from the matched route.
    MissingRouteParam(String),
    /// Path parameter could not be parsed into the target type.
    ParseRouteParam { name: String, value: String },
    /// Required query parameter is missing.
    MissingQueryParam(String),
    /// Query parameter could not be parsed into the target type.
    ParseQueryParam { name: String, value: String },
    /// A field bound by `FromForm<T>` or `FromBody<T>` is not in the form or body.
    MissingField(String),
    /// A form field could not be parsed into the target type.
    ParseField { name: String, value: String },
    /// Request body could not be read due to I/O failure or a closed connection.
    BodyRead(String),
    /// The client took too long to send the request body.
    RequestTimeout,
    /// Reading the request body exceeded its configured size limit.
    PayloadTooLarge,
    /// `Content-Type` is missing or not supported for this binder.
    UnsupportedMediaType(String),
    /// Body bytes could not be decoded as UTF-8.
    InvalidUtf8,
    /// Deserialization failed (JSON, XML, or form).
    Deserialize {
        /// The body field that `FromBody<T>` reads. `None` for the whole body.
        name: Option<String>,
        /// The field that does not fit its type, such as `address.zip` or `items[1].price`.
        /// Empty when the body itself is malformed, or when the type hides its fields from serde.
        field: String,
        message: String,
    },
    /// A bound DTO failed its validator.
    Validation(ValidationError),
}

impl BindError {
    /// HTTP status suggested for this bind failure.
    /// Route params → 404, invalid values → 422, body reads → 400, 408 or 413.
    pub fn status_code(&self) -> StatusCode {
        match self {
            Self::MissingRouteParam(_) | Self::ParseRouteParam { .. } => StatusCode::NOT_FOUND,
            Self::MissingQueryParam(_)
            | Self::ParseQueryParam { .. }
            | Self::MissingField(_)
            | Self::ParseField { .. }
            | Self::UnsupportedMediaType(_)
            | Self::InvalidUtf8
            | Self::Deserialize { .. }
            | Self::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::RequestTimeout => StatusCode::REQUEST_TIMEOUT,
            Self::BodyRead(_) => StatusCode::BAD_REQUEST,
        }
    }

    /// QUERY always describes its operation in the body, so the media type has a status of its own.
    pub(crate) fn status_code_for(&self, method: &Method) -> StatusCode {
        match self {
            Self::UnsupportedMediaType(_) if method == Method::QUERY => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            _ => self.status_code(),
        }
    }

    /// The name of the invalid value. Empty for an error of the whole body.
    pub fn field(&self) -> &str {
        match self {
            Self::MissingRouteParam(name) | Self::MissingQueryParam(name) | Self::MissingField(name) => name,
            Self::ParseRouteParam { name, .. } | Self::ParseQueryParam { name, .. } | Self::ParseField { name, .. } => name,
            Self::Deserialize { field, .. } => field,
            Self::Validation(error) => &error.field,
            Self::BodyRead(_) | Self::RequestTimeout | Self::PayloadTooLarge | Self::UnsupportedMediaType(_) | Self::InvalidUtf8 => "",
        }
    }

    /// The reason, for a reader who already knows the name of the field.
    pub fn message(&self) -> Cow<'_, str> {
        match self {
            Self::Deserialize { message, .. } => message.into(),
            Self::Validation(error) => error.message.as_str().into(),
            error => error.to_string().into(),
        }
    }

    /// Tells if the request failed, rather than one of its values.
    pub(crate) fn is_request_failure(&self) -> bool {
        matches!(self, Self::BodyRead(_) | Self::RequestTimeout | Self::PayloadTooLarge)
    }

    /// Tells if no value can be read from the body.
    pub(crate) fn is_unusable_body(&self) -> bool {
        match self {
            Self::UnsupportedMediaType(_) | Self::InvalidUtf8 => true,
            Self::Deserialize { field, .. } => field.is_empty(),
            _ => false,
        }
    }
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingRouteParam(name) => write!(f, "missing route parameter `{name}`"),
            Self::ParseRouteParam { name, value } => {
                write!(f, "cannot parse route parameter `{name}` from `{value}`")
            }
            Self::MissingQueryParam(name) => write!(f, "missing query parameter `{name}`"),
            Self::ParseQueryParam { name, value } => {
                write!(f, "cannot parse query parameter `{name}` from `{value}`")
            }
            Self::MissingField(name) => write!(f, "missing field `{name}` in the request body"),
            Self::ParseField { name, value } => write!(f, "cannot parse form field `{name}` from `{value}`"),
            Self::PayloadTooLarge => f.write_str("request body exceeds configured limit"),
            Self::RequestTimeout => f.write_str("request body read timed out"),
            Self::BodyRead(msg) => write!(f, "failed to read request body: {msg}"),
            Self::UnsupportedMediaType(ct) => write!(f, "unsupported Content-Type: {ct}"),
            Self::InvalidUtf8 => write!(f, "request body is not valid UTF-8"),
            Self::Deserialize { name: Some(name), message, .. } => write!(f, "failed to deserialize body: field `{name}`: {message}"),
            Self::Deserialize { message, .. } => write!(f, "failed to deserialize body: {message}"),
            Self::Validation(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for BindError {}
