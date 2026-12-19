use asp_dot_rust::utils::BufferStream;
use http_body_util::{Full, LengthLimitError, Limited};
use hyper::body::Bytes;
use std::io::SeekFrom;
use tokio::io::AsyncReadExt;

#[tokio::test]
async fn async_read_replays_then_resumes_the_source() {
    let mut stream = BufferStream::new(&b"abc"[..]);
    assert_eq!(stream.as_buffered_slice(), None);
    stream.enable_buffering();
    assert_eq!(stream.len_buffered(), Some(0));
    let mut prefix = [0; 2];
    stream.read_exact(&mut prefix).await.unwrap();
    stream.seek(SeekFrom::Start(1)).unwrap();
    stream.enable_buffering();
    let mut tail = Vec::new();
    stream.read_to_end(&mut tail).await.unwrap();
    assert_eq!(tail, b"bc");
    assert_eq!(stream.buffered(), b"abc");
}

#[tokio::test]
async fn frame_replays_the_prefix_before_the_pending_bytes() {
    let mut body = BufferStream::new(Full::new(Bytes::from_static(b"abcd")));
    body.enable_buffering();
    assert_eq!(body.read_exact(2).await.unwrap(), b"ab");
    body.seek(SeekFrom::Start(0)).unwrap();
    let frame = body.frame().await.unwrap().unwrap();
    assert_eq!(frame.into_data().unwrap(), "ab");
    assert_eq!(body.read_to_end().await.unwrap(), b"cd");
    body.seek(SeekFrom::Start(1)).unwrap();
    assert_eq!(body.read_to_end().await.unwrap(), b"bcd");
}

#[tokio::test]
async fn buffered_body_replays_the_length_limit_error() {
    let mut body = BufferStream::new(Limited::new(Full::new(Bytes::from_static(b"abc")), 2));
    body.enable_buffering();
    for _ in 0..2 {
        let error = body.read_to_end().await.unwrap_err();
        let mut cause: &(dyn std::error::Error + 'static) = &error;
        while !cause.is::<LengthLimitError>() {
            cause = cause.source().expect("missing LengthLimitError in error chain");
        }
    }
}
