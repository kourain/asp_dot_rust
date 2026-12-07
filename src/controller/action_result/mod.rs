mod content_negotiation;
pub mod results;

use crate::{
    controller::RoutingError,
    http_context::{HttpContext, HttpResponse},
    logging::LOGGER,
};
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

pub(crate) async fn write_result(request_headers: &HeaderMap, response: &mut HttpResponse, result: Box<dyn ActionResult + '_>) {
    if response.has_finished() {
        return;
    }
    if !response.has_started() {
        let status_code = result.status_code();
        let mut headers = HeaderMap::new();
        result.write_header(&mut headers);
        response.status_code = status_code;
        response.headers.extend(headers);
    }
    response.body.clear();
    let written = result.write_body_async(request_headers, response).await;
    drop(result);
    if let Err(error) = written {
        LOGGER::debug(format!("Action result body not fully written: {error}"));
        if response.has_started() {
            response.abort();
        } else {
            response.reset_error(StatusCode::INTERNAL_SERVER_ERROR);
        }
    }
    response.set_buffered_content_length();
}

/// Keep the controller available for an action result borrowing its shared
/// receiver. Only the separate writer owns the live response channel.
#[doc(hidden)]
pub async fn write_borrowed_result<C: Send + Sync>(
    controller: &mut C,
    context: fn(&mut C) -> &mut HttpContext,
    invoke: impl for<'a> FnOnce(&'a C) -> futures::future::BoxFuture<'a, Result<Box<dyn ActionResult + 'a>, RoutingError>> + Send,
) -> Result<(), RoutingError> {
    struct Writer<'a, C> {
        controller: &'a mut C,
        context: fn(&mut C) -> &mut HttpContext,
        response: HttpResponse,
    }
    impl<C> Drop for Writer<'_, C> {
        fn drop(&mut self) {
            std::mem::swap(&mut (self.context)(self.controller).response, &mut self.response);
        }
    }

    let ctx = context(controller);
    let headers = ctx.request.headers.clone();
    let response = ctx.response.take_writer();
    let mut writer = Writer { controller, context, response };
    let result = invoke(writer.controller).await?;
    write_result(&headers, &mut writer.response, result).await;
    Ok(())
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
