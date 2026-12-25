use super::{ports::free_port, start, status_of};
use asp_dot_rust::configuration::HyperConfig;
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_can_read_an_early_response_while_it_still_uploads() {
    const UPLOAD: usize = 8 * 1024 * 1024;
    let port = free_port();
    start(port, |builder| _ = builder.configuration.insert::<HyperConfig>(|limits| limits.max_request_body_size = UPLOAD), |_| {}).await;
    // The first action never reads its body. The second request is refused for its length.
    for (length, status) in [(UPLOAD, 200), (UPLOAD + 1, 413)] {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let head = format!("POST /upload HTTP/1.1\r\nHost: localhost\r\nContent-Length: {length}\r\n\r\n");
        socket.write_all(head.as_bytes()).await.unwrap();
        // The server has answered long before the upload ends.
        for _ in 0..8 {
            socket.write_all(&vec![b'x'; UPLOAD / 8]).await.unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let mut response = String::new();
        socket.read_to_string(&mut response).await.unwrap();
        assert_eq!(status_of(&response), status, "{response}");
    }
}
