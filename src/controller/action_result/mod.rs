mod content_negotiation;
pub mod results;

use crate::http_context::HttpResponse;
use http::{HeaderMap, StatusCode};
use std::io;

#[async_trait::async_trait]
pub trait ActionResult: Send + Sync {
    /// Returns the HTTP status for this result.
    fn status_code(&self) -> StatusCode {
        StatusCode::OK
    }

    /// Writes headers to merge into the response.
    fn write_header(&self, _headers: &mut HeaderMap) {}

    /// Buffers or streams the body, using the request headers for content negotiation when needed.
    /// If the response has not started, the router applies the result's status and headers first.
    async fn write_body_async(&self, _request_headers: &HeaderMap, _response: &mut HttpResponse) -> io::Result<()> {
        Ok(())
    }
}

impl<'a, T: ActionResult + 'a> From<T> for Box<dyn ActionResult + 'a> {
    fn from(result: T) -> Self {
        Box::new(result)
    }
}

#[cfg(feature = "graphql")]
#[async_trait::async_trait]
impl ActionResult for async_graphql::Response {
    fn write_header(&self, headers: &mut HeaderMap) {
        headers.extend(self.http_headers.clone());
    }

    async fn write_body_async(&self, _: &HeaderMap, response: &mut HttpResponse) -> io::Result<()> {
        content_negotiation::write_format(content_negotiation::Format::Json, self, response)
    }
}
