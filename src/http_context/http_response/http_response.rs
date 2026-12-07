use http::{HeaderMap, HeaderValue, StatusCode};
use http_body_util::channel::{Channel, Sender};
use hyper::body::Bytes;
use std::io;
use tokio::sync::oneshot;

use crate::http_context::{CancellationToken, HttpHeaderExt};
use crate::http_listener::hyper::RequestLifetime;

/// Chunk size (64KB) used to write a complete body into the stream.
const BODY_CHUNK_SIZE: usize = 64 * 1024;
/// Chunks buffered between the handler and the connection, a full buffer makes `write_async` wait for a slow client.
const STREAM_BUFFER_CHUNKS: usize = 4;

/// Body of the response, filled by `HttpResponse` and read by hyper.
pub(crate) type ResponseBody = Channel<Bytes, io::Error>;
/// Status line, headers and the body stream, given to hyper when the response head is committed.
pub(crate) type ResponseHead = http::Response<ResponseBody>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
#[allow(non_camel_case_types)]
pub enum WritenPhase {
    None = 0,
    HttpHeaders = 1,
    HttpBody = 2,
    END = 255,
}

/// The response of a request, it is written in one of two ways:
/// - complete: set `status_code`, `headers` and `body` (a controller result does this), everything is written to the stream when the pipeline ends.
/// - streamed: call `write_async` (or `start_async`), the status and headers are sent with the first call and can not be changed after it.
///   A status that is still the default (204) is sent as 200.
pub struct HttpResponse {
    pub status_code: StatusCode,
    pub headers: HeaderMap<HeaderValue>,
    pub body: Vec<u8>,
    pub written_phase: WritenPhase,
    pub(crate) abort_token: CancellationToken,
    pub(crate) lifetime: RequestLifetime,
    is_head_request: bool,
    /// Waits for the head, it is `None` once the head is sent.
    head_tx: Option<oneshot::Sender<ResponseHead>>,
    /// Receiver half of the stream, moved into the head when it is sent.
    pending_body: Option<ResponseBody>,
    /// Sender half of the stream, it is `None` once the stream is closed.
    body_tx: Option<Sender<Bytes, io::Error>>,
    /// The status that was really sent, `status_code` can still be changed after the head is sent.
    committed_status: Option<StatusCode>,
}

fn closed_error() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "response stream is closed (the client disconnected or the response is finished)")
}

/// Statuses that never have a body (RFC 9110).
fn status_forbids_body(status: StatusCode) -> bool {
    status.is_informational() || status == StatusCode::NO_CONTENT || status == StatusCode::NOT_MODIFIED
}

impl HttpResponse {
    /// A shared action can inspect the current response while its result
    /// writes through the original transport. The router restores it on drop.
    #[cfg(feature = "controller")]
    pub(crate) fn take_writer(&mut self) -> Self {
        let view = Self {
            status_code: self.status_code,
            headers: self.headers.clone(),
            body: self.body.clone(),
            written_phase: self.written_phase,
            abort_token: self.abort_token.clone(),
            lifetime: self.lifetime.clone(),
            is_head_request: self.is_head_request,
            head_tx: None,
            pending_body: None,
            body_tx: None,
            committed_status: self.committed_status,
        };
        std::mem::replace(self, view)
    }

    pub(crate) fn reset_error(&mut self, status: StatusCode) {
        use http::header;
        self.status_code = status;
        self.body = status.canonical_reason().unwrap_or_default().as_bytes().to_vec();
        for name in [
            header::CONTENT_ENCODING,
            header::CONTENT_LENGTH,
            header::CONTENT_RANGE,
            header::CONTENT_DISPOSITION,
            header::CONTENT_LANGUAGE,
            header::CONTENT_LOCATION,
            header::ETAG,
            header::LAST_MODIFIED,
            header::ACCEPT_RANGES,
            header::TRANSFER_ENCODING,
            header::TRAILER,
            header::LOCATION,
            header::EXPIRES,
        ] {
            self.headers.remove(name);
        }
        for name in ["content-digest", "repr-digest", "digest", "content-md5"] {
            self.headers.remove(name);
        }
        self.headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
        self.headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }

    /// Creates the response and the receiver of its head, the receiver gets the head when the first byte is written or the response ends.
    pub(crate) fn new_streaming(method: &http::Method, abort_token: CancellationToken, lifetime: RequestLifetime) -> (Self, oneshot::Receiver<ResponseHead>) {
        let mut headers = HeaderMap::new();
        headers.insert("server", "ASP.RS".parse().unwrap());
        let (head_tx, head_rx) = oneshot::channel();
        let (body_tx, body_rx) = Channel::new(STREAM_BUFFER_CHUNKS);
        let response = Self {
            status_code: StatusCode::NO_CONTENT,
            headers,
            body: Vec::new(),
            written_phase: WritenPhase::None,
            abort_token,
            lifetime,
            is_head_request: *method == http::Method::HEAD,
            head_tx: Some(head_tx),
            pending_body: Some(body_rx),
            body_tx: Some(body_tx),
            committed_status: None,
        };
        (response, head_rx)
    }

    /// A response with an empty body, used when a request is refused before it reaches the pipeline.
    /// `close_connection` adds `Connection: close` (HTTP/1.x only), for a request body that was not read.
    pub(crate) fn status_only(status: StatusCode, close_connection: bool) -> ResponseHead {
        let (_, empty_body) = Channel::new(1);
        let mut response = http::Response::new(empty_body);
        *response.status_mut() = status;
        response.headers_mut().set_content_length(0);
        if close_connection {
            response.headers_mut().insert(http::header::CONNECTION, HeaderValue::from_static("close"));
        }
        response
    }

    /// A response with status 500 and an empty body, used when the pipeline ends without any response.
    pub(crate) fn internal_server_error() -> ResponseHead {
        Self::status_only(StatusCode::INTERNAL_SERVER_ERROR, false)
    }

    /// `true` once the status and headers are sent (like `HasStarted` of ASP.NET), they can not be changed after that.
    pub fn has_started(&self) -> bool {
        self.written_phase >= WritenPhase::HttpHeaders
    }

    /// Returns `true` once the response stream has been completed or aborted.
    pub fn has_finished(&self) -> bool {
        self.written_phase == WritenPhase::END
    }

    /// The status that is on the wire, or `status_code` if the head is not sent yet.
    pub(crate) fn final_status(&self) -> StatusCode {
        self.committed_status.unwrap_or(self.status_code)
    }

    /// Sends the status and headers, `content_length` (when known) replaces the Content-Length header.
    fn commit(&mut self, content_length: Option<usize>) -> io::Result<()> {
        if self.abort_token.is_cancelled() {
            return Err(closed_error());
        }
        if self.has_started() {
            return Ok(());
        }
        let (Some(head_tx), Some(body)) = (self.head_tx.take(), self.pending_body.take()) else {
            return Err(closed_error());
        };
        match content_length {
            // streaming: a status that was never set is still the default 204, which can not have a body
            None if self.status_code == StatusCode::NO_CONTENT => self.status_code = StatusCode::OK,
            None => {}
            Some(_) if status_forbids_body(self.status_code) => {
                self.headers.remove(http::header::CONTENT_LENGTH);
            }
            Some(length) => self.set_representation_length(length),
        }
        if self.is_head_request {
            self.body_tx = None;
        }
        let mut head = http::Response::new(body);
        *head.status_mut() = self.status_code;
        *head.headers_mut() = self.headers.clone();
        // the connection and the Keep-Alive header are managed by hyper, never set them here
        if head_tx.send(head).is_err() {
            self.body_tx = None;
            return Err(closed_error());
        }
        self.committed_status = Some(self.status_code);
        self.written_phase = WritenPhase::HttpHeaders;
        Ok(())
    }

    async fn send_chunk(&mut self, chunk: Bytes) -> io::Result<()> {
        let Some(body_tx) = self.body_tx.as_mut() else {
            return Err(closed_error());
        };
        if body_tx.send_data(chunk).await.is_err() {
            self.body_tx = None;
            return Err(closed_error());
        }
        if self.written_phase < WritenPhase::HttpBody {
            self.written_phase = WritenPhase::HttpBody;
        }
        Ok(())
    }

    /// Sends the status and headers now (like `StartAsync` of ASP.NET), without a body. The headers are sent as they are, no Content-Length is added.
    pub async fn start_async(&mut self) -> io::Result<()> {
        self.commit(None)
    }

    #[cfg(feature = "grpc")]
    pub(crate) async fn send_trailers(&mut self, trailers: HeaderMap) -> io::Result<()> {
        self.start_async().await?;
        self.body_tx.as_mut().ok_or_else(closed_error)?.send_trailers(trailers).await.map_err(|_| closed_error())
    }

    #[cfg(feature = "websocket")]
    /// Commits a protocol switch. All further bytes belong to the upgraded transport.
    pub(crate) fn commit_upgrade(&mut self) -> io::Result<()> {
        self.body.clear();
        self.headers.remove(http::header::CONTENT_LENGTH);
        self.headers.remove(http::header::TRANSFER_ENCODING);
        self.commit(None)?;
        // Hyper hands the connection to the upgraded transport, which now owns cancellation.
        self.lifetime.upgrade();
        self.body_tx = None;
        self.written_phase = WritenPhase::END;
        Ok(())
    }

    /// Writes `data` to the stream. The first call sends the status and headers (no Content-Length is added, so the body is chunked unless you set it).
    /// Waits when the client is slow, returns an error when the client is gone, so a loop can stop.
    pub async fn write_async(&mut self, data: impl AsRef<[u8]>) -> io::Result<()> {
        let data = data.as_ref();
        self.commit(None)?;
        if data.is_empty() || self.is_head_request {
            return Ok(());
        }
        self.send_chunk(Bytes::copy_from_slice(data)).await
    }

    /// Same as `write_async` but takes the bytes without copying them (`Vec<u8>`, `String`, `&'static str`, `Bytes`).
    pub async fn write_bytes_async(&mut self, data: impl Into<Bytes>) -> io::Result<()> {
        let data = data.into();
        self.commit(None)?;
        if data.is_empty() || self.is_head_request {
            return Ok(());
        }
        self.send_chunk(data).await
    }

    #[cfg(feature = "controller")]
    pub(crate) fn set_buffered_content_length(&mut self) {
        if !self.has_started() && !status_forbids_body(self.status_code) {
            self.set_representation_length(self.body.len());
        }
    }

    fn set_representation_length(&mut self, length: usize) {
        // A dedicated HEAD handler may supply the GET length without generating a body.
        if self.is_head_request && length == 0 && self.headers.contains_key(http::header::CONTENT_LENGTH) {
            return;
        }
        self.headers.set_content_length(length);
    }

    /// Writes the bytes of `body` to the stream, the head is sent first with Content-Length = `body.len()` if it is not sent yet.
    async fn flush_body_async(&mut self) -> io::Result<()> {
        let body = Bytes::from(std::mem::take(&mut self.body));
        let content_length = if self.has_started() { None } else { Some(body.len()) };
        self.commit(content_length)?;
        if self.is_head_request || status_forbids_body(self.final_status()) {
            return Ok(());
        }
        let mut offset = 0;
        while offset < body.len() {
            let end = (offset + BODY_CHUNK_SIZE).min(body.len());
            self.send_chunk(body.slice(offset..end)).await?;
            offset = end;
        }
        Ok(())
    }

    /// Writes what is left (head and `body`) and ends the stream, like `CompleteAsync` of ASP.NET.
    pub async fn complete_async(&mut self) -> io::Result<()> {
        let result = self.flush_body_async().await;
        self.body_tx = None;
        self.written_phase = WritenPhase::END;
        result
    }

    /// Ends the stream with an error, the client sees a broken response instead of a complete one. Use `HttpContext::abort`.
    pub(crate) fn abort(&mut self) {
        self.abort_token.cancel();
        if !self.has_started() {
            return;
        }
        if let Some(body_tx) = self.body_tx.take() {
            body_tx.abort(io::Error::new(io::ErrorKind::ConnectionAborted, "response aborted"));
        }
        self.written_phase = WritenPhase::END;
    }
}
