use http_body_util::BodyExt;
use hyper::body::{Body, Bytes, Frame};
use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, ReadBuf};

type BodyError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug)]
struct BufferedFailure(std::sync::Arc<dyn std::error::Error + Send + Sync>);

impl std::fmt::Display for BufferedFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for BufferedFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

/// bufferable stream
pub struct BufferStream<S> {
    source: S,
    buffering: bool,
    data: Vec<u8>,
    pub position: usize,
    eof: bool,
    // A bounded byte read may consume only part of an HTTP data frame.
    pending: Bytes,
    failure: Option<std::sync::Arc<dyn std::error::Error + Send + Sync>>,
}

impl<S> BufferStream<S> {
    pub fn new(source: S) -> Self {
        Self {
            source,
            buffering: false,
            data: Vec::new(),
            position: 0,
            eof: false,
            pending: Bytes::new(),
            failure: None,
        }
    }

    pub fn buffered(&self) -> &[u8] {
        &self.data
    }
    /// Start caching at the current source position. Repeated calls preserve the cursor.
    pub fn enable_buffering(&mut self) {
        self.buffering = true;
    }

    pub fn can_read(&self) -> bool {
        true
    }
    pub fn can_write(&self) -> bool {
        false
    }
    pub fn can_seek(&self) -> bool {
        self.buffering
    }
    pub fn is_buffered(&self) -> bool {
        self.buffering && self.eof
    }
    pub fn as_buffered_slice(&self) -> Option<&[u8]> {
        self.buffering.then_some(self.buffered())
    }
    pub fn len_buffered(&self) -> Option<usize> {
        self.buffering.then_some(self.data.len())
    }
    pub fn length(&self) -> io::Result<usize> {
        self.len_buffered().ok_or_else(|| io::ErrorKind::Unsupported.into())
    }
    pub fn position(&self) -> io::Result<usize> {
        self.buffering.then_some(self.position).ok_or_else(|| io::ErrorKind::Unsupported.into())
    }
    pub fn seek(&mut self, origin: io::SeekFrom) -> io::Result<usize> {
        if !self.buffering {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let pos = match origin {
            io::SeekFrom::Start(n) => i128::from(n),
            io::SeekFrom::Current(n) => self.position as i128 + i128::from(n),
            io::SeekFrom::End(_) if !self.eof => return Err(io::ErrorKind::Unsupported.into()),
            io::SeekFrom::End(n) => self.data.len() as i128 + i128::from(n),
        };
        let pos = usize::try_from(pos).map_err(|_| io::ErrorKind::InvalidInput)?;
        if !self.eof && pos > self.data.len() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.position = pos;
        Ok(pos)
    }
    fn replay(&mut self, max: usize) -> &[u8] {
        let start = self.position;
        self.position = start.saturating_add(max).min(self.data.len());
        &self.data[start..self.position]
    }

    fn record(&mut self, bytes: &[u8]) {
        if !self.buffering {
            return;
        }
        self.data.extend_from_slice(bytes);
        self.position = self.data.len();
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for BufferStream<S> {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, dst: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let stream = self.get_mut();
        if dst.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        if stream.position < stream.data.len() {
            dst.put_slice(stream.replay(dst.remaining()));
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
        self.position = self.data.len();
        while let Some(frame) = self.frame().await {
            frame?;
        }
        Ok(())
    }

    pub async fn read_to_end(&mut self) -> Result<Vec<u8>, BodyError> {
        let mut bytes = Vec::new();
        while let Some(frame) = self.frame().await {
            if let Ok(data) = frame?.into_data() {
                bytes.extend_from_slice(&data);
            }
        }
        Ok(bytes)
    }
    pub async fn frame(&mut self) -> Option<Result<Frame<Bytes>, BodyError>> {
        self.next_frame(usize::MAX).await
    }

    async fn next_frame(&mut self, max: usize) -> Option<Result<Frame<Bytes>, BodyError>> {
        if self.position < self.data.len() {
            return Some(Ok(Frame::data(Bytes::copy_from_slice(self.replay(max)))));
        }
        if let Some(error) = &self.failure {
            return Some(Err(Box::new(BufferedFailure(error.clone()))));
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
                Some(Err(error)) => {
                    let error = error.into();
                    if self.buffering {
                        let shared = std::sync::Arc::from(error);
                        self.failure = Some(std::sync::Arc::clone(&shared));
                        return Some(Err(Box::new(BufferedFailure(shared))));
                    }
                    return Some(Err(error));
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
        while let Some(frame) = self.next_frame(dst.len()).await {
            if let Ok(bytes) = frame?.into_data() {
                if !bytes.is_empty() {
                    dst[..bytes.len()].copy_from_slice(&bytes);
                    return Ok(bytes.len());
                }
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
