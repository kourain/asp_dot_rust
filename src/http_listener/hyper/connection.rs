use super::activity::Activity;
use std::{
    io::{self, IoSlice},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
    sync::{OwnedSemaphorePermit, Semaphore},
};

/// The most bytes written to the socket at once. Windows accepts a write of any size whole, and the next
/// one after the client has read about as much, but at least 256 KB. Larger writes would make a slow
/// client look like one that stopped reading.
const MAX_WRITE: usize = if cfg!(windows) { 256 * 1024 } else { usize::MAX };

/// Smaller writes are no progress: HTTP/2 PINGs must not keep a connection open.
const MIN_PROGRESS: usize = 256;

/// Keep the slot until the TCP socket closes, including TLS and upgrades.
pub(crate) struct ClientSocket {
    stream: TcpStream,
    pub(super) activity: Arc<Activity>,
    _permit: OwnedSemaphorePermit,
}

impl ClientSocket {
    pub(super) fn try_open(stream: TcpStream, socket_slots: &Arc<Semaphore>) -> Option<Self> {
        Some(Self {
            stream,
            activity: Arc::new(Activity::new()),
            _permit: socket_slots.clone().try_acquire_owned().ok()?,
        })
    }

    fn record(&self, written: Poll<io::Result<usize>>) -> Poll<io::Result<usize>> {
        if matches!(written, Poll::Ready(Ok(count)) if count >= MIN_PROGRESS) {
            self.activity.record_progress();
        }
        written
    }
}

impl AsyncRead for ClientSocket {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for ClientSocket {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write(cx, &buf[..buf.len().min(MAX_WRITE)]);
        self.record(written)
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[IoSlice<'_>]) -> Poll<io::Result<usize>> {
        let mut parts = [IoSlice::new(&[]); 64];
        let mut room = MAX_WRITE;
        for (part, buf) in parts.iter_mut().zip(bufs) {
            *part = IoSlice::new(&buf[..buf.len().min(room)]);
            room -= part.len();
        }
        let written = Pin::new(&mut self.stream).poll_write_vectored(cx, &parts[..bufs.len().min(64)]);
        self.record(written)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
