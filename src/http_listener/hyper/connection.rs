use super::activity::Activity;
use std::{
    io::{self, IoSlice},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf},
    net::TcpStream,
    runtime::Handle,
    sync::{OwnedSemaphorePermit, Semaphore},
};

/// The most bytes written to the socket at once. Windows accepts a write of any size whole, and the next
/// one after the client has read about as much, but at least 256 KB. Larger writes would make a slow
/// client look like one that stopped reading.
const MAX_WRITE: usize = if cfg!(windows) { 256 * 1024 } else { usize::MAX };

/// Smaller writes are no progress: HTTP/2 PINGs must not keep a connection open.
const MIN_PROGRESS: usize = 256;

/// The longest time to discard the rest of an upload after an early response, as in Kestrel.
const DISCARD_TIMEOUT: Duration = Duration::from_secs(5);

/// The TCP connection and its slot of `max_socket_connections`.
struct Connection {
    stream: TcpStream,
    _permit: OwnedSemaphorePermit,
}

/// Keep the slot until the TCP socket closes, including TLS and upgrades.
pub(crate) struct ClientSocket {
    /// Present until the drop.
    connection: Option<Connection>,
    pub(super) activity: Arc<Activity>,
    shut_down: bool,
}

impl ClientSocket {
    pub(super) fn try_open(stream: TcpStream, socket_slots: &Arc<Semaphore>) -> Option<Self> {
        Some(Self {
            connection: Some(Connection {
                stream,
                _permit: socket_slots.clone().try_acquire_owned().ok()?,
            }),
            activity: Arc::new(Activity::new()),
            shut_down: false,
        })
    }

    fn stream(&mut self) -> Pin<&mut TcpStream> {
        Pin::new(&mut self.connection.as_mut().expect("the connection is present until the drop").stream)
    }

    fn record(&self, written: Poll<io::Result<usize>>) -> Poll<io::Result<usize>> {
        if matches!(written, Poll::Ready(Ok(count)) if count >= MIN_PROGRESS) {
            self.activity.record_progress();
        }
        written
    }
}

impl Drop for ClientSocket {
    fn drop(&mut self) {
        // Closing a socket with unread data resets the connection, and the client loses the response.
        if self.shut_down
            && self.activity.has_upload()
            && let Some(connection) = self.connection.take()
            && let Ok(runtime) = Handle::try_current()
        {
            runtime.spawn(discard_upload(connection));
        }
    }
}

/// Reads until the client has seen the response and closes, too.
async fn discard_upload(mut connection: Connection) {
    let mut discarded = vec![0; 16 * 1024];
    let _ = tokio::time::timeout(DISCARD_TIMEOUT, async {
        while connection.stream.read(&mut discarded).await.is_ok_and(|count| count > 0) {}
    })
    .await;
}

impl AsyncRead for ClientSocket {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        self.stream().poll_read(cx, buf)
    }
}

impl AsyncWrite for ClientSocket {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let written = self.stream().poll_write(cx, &buf[..buf.len().min(MAX_WRITE)]);
        self.record(written)
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[IoSlice<'_>]) -> Poll<io::Result<usize>> {
        let mut parts = [IoSlice::new(&[]); 64];
        let mut room = MAX_WRITE;
        for (part, buf) in parts.iter_mut().zip(bufs) {
            *part = IoSlice::new(&buf[..buf.len().min(room)]);
            room -= part.len();
        }
        let written = self.stream().poll_write_vectored(cx, &parts[..bufs.len().min(64)]);
        self.record(written)
    }

    fn is_write_vectored(&self) -> bool {
        self.connection.as_ref().is_some_and(|connection| connection.stream.is_write_vectored())
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.stream().poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let result = self.stream().poll_shutdown(cx);
        self.shut_down |= matches!(result, Poll::Ready(Ok(())));
        result
    }
}
