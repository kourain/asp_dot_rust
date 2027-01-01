use std::{
    backtrace::Backtrace,
    error::Error,
    fmt::{self, Display},
    io,
};

use http::{HeaderMap, StatusCode};

pub(crate) const SOURCE_FILE: &str = file!();

/// A result with the framework's shared error type.
pub type AspResult<T = ()> = Result<T, AspError>;

/// A framework error that keeps the original error available through [Error::source].
#[derive(Debug)]
pub struct AspError {
    source: Box<dyn Error + Send + Sync>,
    backtrace: Backtrace,
    response: Option<Box<HttpErrorResponse>>,
}

/// The public HTTP response attached to an [AspError].
#[derive(Debug)]
pub struct HttpErrorResponse {
    pub status_code: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl HttpErrorResponse {
    pub fn new(status_code: StatusCode, body: impl Into<Vec<u8>>) -> Self {
        Self { status_code, headers: HeaderMap::new(), body: body.into() }
    }
}

impl Default for HttpErrorResponse {
    fn default() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, b"Internal Server Error".to_vec())
    }
}

impl AspError {
    /// Wraps an error or a message.
    #[track_caller]
    pub fn new(error: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self { source: error.into(), backtrace: Backtrace::capture(), response: None }
    }

    /// Returns the backtrace captured when this error was created. Set
    /// `RUST_LIB_BACKTRACE=1` to enable capture.
    pub fn backtrace(&self) -> &Backtrace {
        &self.backtrace
    }

    /// Attaches the response to send if this error reaches the HTTP listener
    /// before the response has started.
    #[must_use]
    #[track_caller]
    #[deprecated(since = "0.3.3", note = "Use `with_error_response` instead.")]
    pub fn with_response(self, response: HttpErrorResponse) -> Self {
        self.with_error_response(response)
    }

    /// Attaches the response to send if this error reaches the HTTP listener
    /// before the response has started.
    #[track_caller]
    pub fn with_error_response(mut self, response: HttpErrorResponse) -> Self {
        self.response = Some(Box::new(response));
        self
    }

    pub fn response(&self) -> Option<&HttpErrorResponse> {
        self.response.as_deref()
    }

    pub(crate) fn into_response(self) -> Option<HttpErrorResponse> {
        self.response.map(|response| *response)
    }
}

impl Display for AspError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.source, formatter)
    }
}

impl Error for AspError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

impl From<io::Error> for AspError {
    fn from(error: io::Error) -> Self {
        Self::new(error)
    }
}

impl From<Box<dyn Error + Send + Sync>> for AspError {
    fn from(error: Box<dyn Error + Send + Sync>) -> Self {
        Self::new(error)
    }
}

impl From<String> for AspError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

impl From<&str> for AspError {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}
