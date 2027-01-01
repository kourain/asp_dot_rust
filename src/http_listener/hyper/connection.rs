use crate::http_context::TlsClientHello;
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

/// Keep the slot until the TCP socket closes, including TLS and upgrades.
pub(crate) struct ClientSocket {
    stream: TcpStream,
    pub(crate) client_hello: Option<Arc<TlsClientHello>>,
    _permit: OwnedSemaphorePermit,
}

/// A stream that requests are served from, with or without TLS.
pub(crate) trait ClientStream: AsyncRead + AsyncWrite + Unpin + Send + 'static {
    fn client_hello(&self) -> Option<Arc<TlsClientHello>>;
}

impl ClientStream for ClientSocket {
    fn client_hello(&self) -> Option<Arc<TlsClientHello>> {
        self.client_hello.clone()
    }
}

#[cfg(feature = "https")]
impl ClientStream for tokio_rustls::server::TlsStream<ClientSocket> {
    fn client_hello(&self) -> Option<Arc<TlsClientHello>> {
        self.get_ref().0.client_hello()
    }
}

impl ClientSocket {
    pub(super) fn try_open(stream: TcpStream, socket_slots: &Arc<Semaphore>) -> Option<Self> {
        Some(Self {
            stream,
            client_hello: None,
            _permit: socket_slots.clone().try_acquire_owned().ok()?,
        })
    }
}

impl AsyncRead for ClientSocket {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for ClientSocket {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[IoSlice<'_>]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(cx, bufs)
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
