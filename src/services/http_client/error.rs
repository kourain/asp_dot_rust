use crate::AspError;
use http::StatusCode;
use std::{error::Error, fmt};

/// Why a request to another server failed, like `HttpRequestException` in ASP.NET Core.
/// The messages name the server but not the rest of the address, which can contain a secret.
#[derive(Debug)]
#[non_exhaustive]
pub enum HttpRequestError {
    /// The address of the request or of a redirect cannot be used.
    InvalidAddress(String),
    /// The options of the client cannot be used.
    InvalidOptions(String),
    /// The connection or the exchange with the server failed.
    Transport { server: String, source: Box<dyn Error + Send + Sync> },
    /// The request took longer than `HttpClientOptions::timeout`.
    Timeout { server: String },
    /// `ensure_success_status_code` found another status than 2xx.
    UnsuccessfulStatus { server: String, status_code: StatusCode },
    /// The response body is larger than `HttpClientOptions::max_response_content_buffer_size`.
    ResponseTooLarge { server: String, limit: usize },
    /// The content cannot be converted from or to JSON or text.
    InvalidContent(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for HttpRequestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress(reason) => write!(formatter, "invalid request address: {reason}"),
            Self::InvalidOptions(reason) => write!(formatter, "invalid HTTP client options: {reason}"),
            Self::Transport { server, source } => {
                write!(formatter, "the request to {server} failed: {source}")?;
                let mut cause = source.source();
                while let Some(error) = cause {
                    write!(formatter, ": {error}")?;
                    cause = error.source();
                }
                Ok(())
            }
            Self::Timeout { server } => write!(formatter, "the request to {server} timed out"),
            Self::UnsuccessfulStatus { server, status_code } => write!(formatter, "{server} answered {status_code}"),
            Self::ResponseTooLarge { server, limit } => write!(formatter, "the response of {server} is larger than {limit} bytes"),
            Self::InvalidContent(error) => write!(formatter, "invalid content: {error}"),
        }
    }
}

impl Error for HttpRequestError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Transport { source, .. } | Self::InvalidContent(source) => Some(source.as_ref()),
            _ => None,
        }
    }
}

impl From<HttpRequestError> for AspError {
    #[track_caller]
    fn from(error: HttpRequestError) -> Self {
        Self::new(error)
    }
}
