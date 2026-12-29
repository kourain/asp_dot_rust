use super::HttpRequestError;
use http::{HeaderMap, StatusCode, Version, header::CONTENT_LENGTH};
use http_body_util::BodyExt;
use hyper::body::{Bytes, Incoming};
use serde::de::DeserializeOwned;
use std::error::Error;
use tokio::time::Instant;
use url::Url;

/// One request on its way, with the limits that also apply to its response body.
pub(super) struct Exchange {
    pub(super) address: Url,
    pub(super) deadline: Option<Instant>,
    pub(super) limit: usize,
}

impl Exchange {
    fn server(&self) -> String {
        self.address.origin().ascii_serialization()
    }

    pub(super) async fn run<T, E: Error + Send + Sync + 'static>(&self, work: impl Future<Output = Result<T, E>>) -> Result<T, HttpRequestError> {
        let result = match self.deadline {
            Some(deadline) => tokio::time::timeout_at(deadline, work).await.map_err(|_| HttpRequestError::Timeout { server: self.server() })?,
            None => work.await,
        };
        result.map_err(|error| HttpRequestError::Transport { server: self.server(), source: error.into() })
    }
}

/// A response whose body has not been read yet. Dropping it ends the transfer.
pub struct HttpResponseMessage {
    pub status_code: StatusCode,
    pub version: Version,
    pub headers: HeaderMap,
    body: Incoming,
    exchange: Exchange,
}

impl HttpResponseMessage {
    pub(super) fn new(response: http::Response<Incoming>, exchange: Exchange) -> Self {
        let (head, body) = response.into_parts();
        Self {
            status_code: head.status,
            version: head.version,
            headers: head.headers,
            body,
            exchange,
        }
    }

    /// The address that answered, after any redirects.
    pub fn request_uri(&self) -> &str {
        self.exchange.address.as_str()
    }

    /// Tells if the status is 2xx.
    pub fn is_success_status_code(&self) -> bool {
        self.status_code.is_success()
    }

    /// Returns the response when its status is 2xx, and an error otherwise.
    pub fn ensure_success_status_code(self) -> Result<Self, HttpRequestError> {
        match self.is_success_status_code() {
            true => Ok(self),
            false => Err(HttpRequestError::UnsuccessfulStatus { server: self.exchange.server(), status_code: self.status_code }),
        }
    }

    /// Returns the next part of the body, or `None` at its end. Use it for bodies of any size.
    pub async fn read_chunk_async(&mut self) -> Result<Option<Bytes>, HttpRequestError> {
        loop {
            let frame = self.exchange.run(async { self.body.frame().await.transpose() }).await?;
            match frame.map(|frame| frame.into_data()) {
                None => return Ok(None),
                Some(Ok(data)) if !data.is_empty() => return Ok(Some(data)),
                // Trailers and empty frames.
                Some(_) => {}
            }
        }
    }

    pub async fn read_as_bytes_async(mut self) -> Result<Vec<u8>, HttpRequestError> {
        let limit = self.exchange.limit;
        let too_large = |response: &Self| HttpRequestError::ResponseTooLarge { server: response.exchange.server(), limit };
        let declared = self.headers.get(CONTENT_LENGTH).and_then(|length| length.to_str().ok()?.parse::<u64>().ok());
        // The body of a response to HEAD is empty, whatever its length says.
        if declared.is_some_and(|length| length > limit as u64) && !hyper::body::Body::is_end_stream(&self.body) {
            return Err(too_large(&self));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = self.read_chunk_async().await? {
            if chunk.len() > limit - bytes.len() {
                return Err(too_large(&self));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    /// Returns the body as text. It must be UTF-8.
    pub async fn read_as_string_async(self) -> Result<String, HttpRequestError> {
        String::from_utf8(self.read_as_bytes_async().await?).map_err(|error| HttpRequestError::InvalidContent(error.into()))
    }

    pub async fn read_from_json_async<T: DeserializeOwned>(self) -> Result<T, HttpRequestError> {
        serde_json::from_slice(&self.read_as_bytes_async().await?).map_err(|error| HttpRequestError::InvalidContent(error.into()))
    }
}
