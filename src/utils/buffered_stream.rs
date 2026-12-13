use http_body_util::BodyExt;
use hyper::body::{Body, Bytes, Frame};
use std::{
    error::Error,
    fmt, io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, ReadBuf};

type BodyError = Box<dyn Error + Send + Sync>;

// Keep the original error discoverable through source() on every replay.
#[derive(Clone, Debug)]
struct BufferedFailure(Arc<dyn Error + Send + Sync>);

impl fmt::Display for BufferedFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Error for BufferedFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.0.as_ref())
    }
}

/// A stream that can cache bytes for replay after buffering is enabled.
pub struct BufferStream<S> {
    source: S,
    buffer: Option<Vec<u8>>,
    pub position: usize,
    eof: bool,
    // A bounded byte read may consume only part of an HTTP data frame.
    pending: Bytes,
    failure: Option<BufferedFailure>,
}

impl<S> BufferStream<S> {
    pub fn new(source: S) -> Self {
        Self {
            source,
            buffer: None,
            position: 0,
            eof: false,
            pending: Bytes::new(),
            failure: None,
        }
    }

    pub fn buffered(&self) -> &[u8] {
        self.as_buffered_slice().unwrap_or_default()
    }
    /// Start caching at the current source position. Repeated calls preserve the cursor.
    pub fn enable_buffering(&mut self) {
        self.buffer.get_or_insert_with(Vec::new);
    }

    pub fn can_read(&self) -> bool {
        true
    }
    pub fn can_write(&self) -> bool {
        false
    }
    pub fn can_seek(&self) -> bool {
        self.buffer.is_some()
    }
    pub fn is_buffered(&self) -> bool {
        self.buffer.is_some() && self.eof
    }
    pub fn as_buffered_slice(&self) -> Option<&[u8]> {
        self.buffer.as_deref()
    }
    pub fn len_buffered(&self) -> Option<usize> {
        self.as_buffered_slice().map(|bytes| bytes.len())
    }
    pub fn length(&self) -> io::Result<usize> {
        self.len_buffered().ok_or_else(|| io::ErrorKind::Unsupported.into())
    }
    pub fn position(&self) -> io::Result<usize> {
        self.can_seek().then_some(self.position).ok_or_else(|| io::ErrorKind::Unsupported.into())
    }
    pub fn seek(&mut self, origin: io::SeekFrom) -> io::Result<usize> {
        let len = self.length()?;
        let pos = match origin {
            io::SeekFrom::Start(n) => i128::from(n),
            io::SeekFrom::Current(n) => self.position as i128 + i128::from(n),
            io::SeekFrom::End(_) if !self.eof => return Err(io::ErrorKind::Unsupported.into()),
            io::SeekFrom::End(n) => len as i128 + i128::from(n),
        };
        let pos = usize::try_from(pos).map_err(|_| io::ErrorKind::InvalidInput)?;
        if !self.eof && pos > len {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.position = pos;
        Ok(pos)
    }
    fn replay(&mut self, max: usize) -> Option<&[u8]> {
        let buffer = self.buffer.as_deref()?;
        let start = self.position;
        if start >= buffer.len() {
            return None;
        }
        self.position = start.saturating_add(max).min(buffer.len());
        Some(&buffer[start..self.position])
    }

    fn record(&mut self, bytes: &[u8]) {
        if let Some(buffer) = &mut self.buffer {
            buffer.extend_from_slice(bytes);
            self.position = buffer.len();
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for BufferStream<S> {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, dst: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let stream = self.get_mut();
        if dst.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        if let Some(bytes) = stream.replay(dst.remaining()) {
            dst.put_slice(bytes);
        } else if !stream.eof {
            let start = dst.filled().len();
            std::task::ready!(Pin::new(&mut stream.source).poll_read(cx, dst))?;
            let bytes = &dst.filled()[start..];
            stream.eof = bytes.is_empty();
            stream.record(bytes);
        }
        Poll::Ready(Ok(()))
    }
}

impl<S> BufferStream<S>
where
    S: Body<Data = Bytes> + Unpin,
    S::Error: Into<BodyError>,
{
    #[cfg(feature = "controller")]
    pub(crate) async fn buffer_to_end(&mut self) -> Result<(), BodyError> {
        self.enable_buffering();
        self.position = self.buffered().len();
        while let Some(frame) = self.read_source_frame(usize::MAX).await {
            frame?;
        }
        Ok(())
    }

    pub async fn read_to_end(&mut self) -> Result<Vec<u8>, BodyError> {
        let mut bytes = self.replay(usize::MAX).unwrap_or_default().to_vec();
        while let Some(frame) = self.read_source_frame(usize::MAX).await {
            if let Ok(data) = frame?.into_data() {
                bytes.extend_from_slice(&data);
            }
        }
        Ok(bytes)
    }
    pub async fn frame(&mut self) -> Option<Result<Frame<Bytes>, BodyError>> {
        if let Some(bytes) = self.replay(usize::MAX) {
            return Some(Ok(Frame::data(Bytes::copy_from_slice(bytes))));
        }
        self.read_source_frame(usize::MAX).await
    }

    async fn read_source_frame(&mut self, max: usize) -> Option<Result<Frame<Bytes>, BodyError>> {
        if let Some(error) = &self.failure {
            return Some(Err(error.clone().into()));
        }
        if self.pending.is_empty() {
            if self.eof {
                return None;
            }
            match self.source.frame().await {
                Some(Ok(frame)) => match frame.into_data() {
                    Ok(bytes) => self.pending = bytes,
                    Err(frame) => return Some(Ok(frame)),
                },
                Some(Err(error)) if self.buffer.is_none() => return Some(Err(error.into())),
                Some(Err(error)) => {
                    let failure = BufferedFailure(Arc::from(error.into()));
                    self.failure = Some(failure.clone());
                    return Some(Err(failure.into()));
                }
                None => {
                    self.eof = true;
                    return None;
                }
            }
        }
        let bytes = self.pending.split_to(max.min(self.pending.len()));
        self.record(&bytes);
        Some(Ok(Frame::data(bytes)))
    }

    pub async fn read(&mut self, dst: &mut [u8]) -> Result<usize, BodyError> {
        if dst.is_empty() {
            return Ok(0);
        }
        if let Some(bytes) = self.replay(dst.len()) {
            dst[..bytes.len()].copy_from_slice(bytes);
            return Ok(bytes.len());
        }
        while let Some(frame) = self.read_source_frame(dst.len()).await {
            let Ok(bytes) = frame?.into_data() else { continue };
            if !bytes.is_empty() {
                dst[..bytes.len()].copy_from_slice(&bytes);
                return Ok(bytes.len());
            }
        }
        Ok(0)
    }
    pub async fn read_exact(&mut self, size: usize) -> Result<Vec<u8>, BodyError> {
        let mut result = vec![0; size];
        let mut offset = 0;
        while offset < size {
            let count = self.read(&mut result[offset..]).await?;
            if count == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            offset += count;
        }
        Ok(result)
    }
}
