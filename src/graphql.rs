use crate::{
    Application,
    http_context::{HttpHeaderExt, content_type_media},
};
use async_graphql::{Executor, Request};
use http::{HeaderValue, Method, StatusCode, header::ALLOW};

impl Application {
    /// Serve a GraphQL executor at a JSON POST endpoint.
    pub fn map_graphql<E: Executor>(&mut self, path: impl Into<String>, executor: E) -> &mut Self {
        self.map(path, async move |ctx| {
            if ctx.request.method != Method::POST {
                ctx.response.status_code = StatusCode::METHOD_NOT_ALLOWED;
                ctx.response.headers.insert(ALLOW, HeaderValue::from_static("POST"));
                return;
            }
            if !content_type_media(&ctx.request.headers).is_some_and(|value| value.eq_ignore_ascii_case("application/json")) {
                ctx.response.status_code = StatusCode::UNSUPPORTED_MEDIA_TYPE;
                return;
            }
            let body = match ctx.request.body.read_to_end().await {
                Ok(body) => body,
                Err(error) => {
                    let too_large = std::iter::successors(Some(&error as &(dyn std::error::Error + 'static)), |cause| cause.source()).any(|cause| cause.is::<http_body_util::LengthLimitError>());
                    ctx.response.status_code = if ctx.request.body.read_timed_out() {
                        StatusCode::REQUEST_TIMEOUT
                    } else if too_large {
                        StatusCode::PAYLOAD_TOO_LARGE
                    } else {
                        StatusCode::BAD_REQUEST
                    };
                    return;
                }
            };
            ctx.response.headers.set_content_type("application/json");
            let Ok(request) = serde_json::from_slice::<Request>(&body) else {
                ctx.response.status_code = StatusCode::BAD_REQUEST;
                ctx.response.body = br#"{"errors":[{"message":"Invalid GraphQL request body"}]}"#.to_vec();
                return;
            };
            let result = executor.execute(request).await;
            match serde_json::to_vec(&result) {
                Ok(body) => {
                    ctx.response.headers.extend(result.http_headers);
                    ctx.response.status_code = StatusCode::OK;
                    ctx.response.body = body;
                }
                Err(_) => ctx.response.status_code = StatusCode::INTERNAL_SERVER_ERROR,
            }
        })
    }
}
