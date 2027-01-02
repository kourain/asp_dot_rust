//! Mount gRPC handlers on the application's HTTP/2 listener.
use crate::{Application, http_context::HttpContext};
use futures::{SinkExt, channel::mpsc, future};
use http::{Method, Request, Response, StatusCode, Version, header};
use http_body_util::{BodyExt, StreamBody, combinators::UnsyncBoxBody};
use hyper::body::{Body, Bytes, Frame};
use std::{future::Future, io, pin::pin};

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
            let (mut frames_tx, frames_rx) = mpsc::channel::<Result<Frame<Bytes>, io::Error>>(0);
            let mut request = Request::new(StreamBody::new(frames_rx).boxed_unsync());
            *request.method_mut() = Method::POST;
            *request.version_mut() = Version::HTTP_2;
            *request.uri_mut() = ctx.request.uri.clone();
            *request.headers_mut() = ctx.request.headers.clone();
            *request.extensions_mut() = ctx.request.extensions.clone();
            let value = &mut **ctx;
            let request_body = &mut value.request.body;
            let response = &mut value.response;
            // The request body cannot leave the context, so it is pumped into the handler's body while the response is written.
            let pump = async move {
                while let Some(frame) = request_body.frame().await {
                    let frame = frame.map_err(io::Error::other);
                    let failed = frame.is_err();
                    if frames_tx.send(frame).await.is_err() || failed {
                        break;
                    }
                }
                drop(frames_tx);
                future::pending::<()>().await
            };
            let handle = async move {
                let Ok(reply) = handler(request).await else {
                    response.status_code = StatusCode::OK;
                    response.headers.insert(header::CONTENT_TYPE, "application/grpc".parse().unwrap());
                    response.headers.insert("grpc-status", "13".parse().unwrap());
                    return;
                };
                let (head, body) = reply.into_parts();
                response.status_code = head.status;
                response.headers.extend(head.headers);
                if response.start_async().await.is_err() {
                    return;
                }
                let mut body = pin!(body);
                while let Some(frame) = body.frame().await {
                    let Ok(frame) = frame else {
                        response.abort();
                        return;
                    };
                    match frame.into_data() {
                        Ok(data) => {
                            if response.write_bytes_async(data).await.is_err() {
                                return;
                            }
                        }
                        Err(frame) => {
                            if let Ok(trailers) = frame.into_trailers() {
                                let _ = response.send_trailers(trailers).await;
                                return;
                            }
                        }
                    }
                }
            };
            future::select(pin!(handle), pin!(pump)).await;
        })
    }
}
