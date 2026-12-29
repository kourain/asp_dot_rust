use super::HttpRequestError;
use http::HeaderValue;
use hyper::body::Bytes;
use serde::Serialize;

/// The body of a request and its `Content-Type`.
#[derive(Clone, Debug, Default)]
pub struct HttpContent {
    pub bytes: Bytes,
    pub content_type: Option<HeaderValue>,
}

impl HttpContent {
    pub fn new(bytes: impl Into<Bytes>, content_type: HeaderValue) -> Self {
        Self { bytes: bytes.into(), content_type: Some(content_type) }
    }

    pub fn json<T: Serialize + ?Sized>(value: &T) -> Result<Self, HttpRequestError> {
        let bytes = serde_json::to_vec(value).map_err(|error| HttpRequestError::InvalidContent(error.into()))?;
        Ok(Self::new(bytes, HeaderValue::from_static("application/json")))
    }
}

/// Plain text in UTF-8.
impl From<String> for HttpContent {
    fn from(text: String) -> Self {
        Self::new(text, HeaderValue::from_static("text/plain; charset=utf-8"))
    }
}

/// Plain text in UTF-8.
impl From<&str> for HttpContent {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

/// Bytes without a `Content-Type`.
impl From<Vec<u8>> for HttpContent {
    fn from(bytes: Vec<u8>) -> Self {
        Self { bytes: bytes.into(), content_type: None }
    }
}

/// Bytes without a `Content-Type`.
impl From<Bytes> for HttpContent {
    fn from(bytes: Bytes) -> Self {
        Self { bytes, content_type: None }
    }
}
