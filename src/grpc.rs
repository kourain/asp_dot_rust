//! Mount gRPC handlers on the application's HTTP/2 listener.
use crate::{
    Application,
    http_context::{HttpContext, RequestBody},
};
use http::{Method, Request, Response, StatusCode, Version, header};
use http_body_util::{BodyExt, StreamBody, combinators::UnsyncBoxBody};
use hyper::body::{Body, Bytes};
use std::{future::Future, io};

pub type GrpcBody = UnsyncBoxBody<Bytes, io::Error>;

impl Application {
    /// Mount an async request handler under its fully qualified protobuf service name.
    pub fn map_grpc_service<F, Fut, B, E>(&mut self, name: &str, handler: F) -> &mut Self
    where
        F: Fn(Request<GrpcBody>) -> Fut + Clone + Send + Sync + 'static,
        Fut: Future<Output = Result<Response<B>, E>> + Send,
        E: Send,
        B::Error: Send,
        B: Body<Data = Bytes> + Send + 'static,
    {
        self.map(format!("/{name}/{{method}}"), async move |ctx: &mut HttpContext| {
            if ctx.request.http_version != Version::HTTP_2 {
                ctx.response.status_code = StatusCode::HTTP_VERSION_NOT_SUPPORTED;
                return;
            }
            if ctx.request.method != Method::POST {
                ctx.response.status_code = StatusCode::METHOD_NOT_ALLOWED;
                ctx.response.headers.insert(header::ALLOW, "POST".parse().unwrap());
                return;
            }
            let media = ctx
                .request
                .headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .split(';')
                .next()
                .unwrap_or("")
                .trim();
            if !(media.eq_ignore_ascii_case("application/grpc") || media.to_ascii_lowercase().starts_with("application/grpc+")) {
                ctx.response.status_code = StatusCode::UNSUPPORTED_MEDIA_TYPE;
                return;
            }
            let body = std::mem::replace(&mut ctx.request.body, RequestBody::Buffered { data: Bytes::new(), position: 0 });
            let frames = futures::stream::try_unfold(body, |mut body| async move { Ok(body.frame().await.transpose().map_err(io::Error::other)?.map(|frame| (frame, body))) });
            let mut request = Request::new(StreamBody::new(frames).boxed_unsync());
            *request.method_mut() = Method::POST;
            *request.version_mut() = Version::HTTP_2;
            *request.uri_mut() = ctx.request.uri.clone();
            *request.headers_mut() = ctx.request.headers.clone();
            *request.extensions_mut() = ctx.request.extensions.clone();
            let Ok(response) = handler(request).await else {
                ctx.response.status_code = StatusCode::OK;
                ctx.response.headers.insert(header::CONTENT_TYPE, "application/grpc".parse().unwrap());
                ctx.response.headers.insert("grpc-status", "13".parse().unwrap());
                return;
            };
            let (head, body) = response.into_parts();
            ctx.response.status_code = head.status;
            ctx.response.headers.extend(head.headers);
            if ctx.response.start_async().await.is_err() {
                return;
            }
            let mut body = Box::pin(body);
            while let Some(frame) = body.frame().await {
                let Ok(frame) = frame else {
                    ctx.response.abort();
                    return;
                };
                match frame.into_data() {
                    Ok(data) => {
                        if ctx.response.write_bytes_async(data).await.is_err() {
                            return;
                        }
                    }
                    Err(frame) => {
                        if let Ok(trailers) = frame.into_trailers() {
                            let _ = ctx.response.send_trailers(trailers).await;
                            return;
                        }
                    }
                }
            }
        })
    }
}
