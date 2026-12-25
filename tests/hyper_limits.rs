mod ports;

use asp_dot_rust::{ApplicationBuilder, configuration::HyperConfig};
use http_body_util::{BodyExt, Empty};
use hyper::{
    Request,
    body::Bytes,
    client::conn::{http1, http2},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Semaphore,
    time::{sleep, timeout},
};

struct Server {
    ports: [u16; 2],
    release: Arc<Semaphore>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    async fn start(idle: u64) -> (Self, TcpStream) {
        Self::start_with(|cfg| {
            cfg.max_http_requests_per_socket_idle_timeout = idle;
            cfg.http2_keep_alive_interval = 1;
        })
        .await
    }

    async fn start_with(configure: impl Fn(&mut HyperConfig)) -> (Self, TcpStream) {
        let ports = [(); 2].map(|_| ports::free_port());
        let mut builder = ApplicationBuilder::new("hyper-limits");
        builder.with_loopback_ip().with_http_port(ports[0]).with_http_port(ports[1]);
        builder.configuration.insert::<HyperConfig>(|cfg| {
            cfg.max_socket_connections = 1;
            cfg.max_http2_requests_per_socket = 2;
            configure(cfg);
        });
        let mut app = builder.build();
        let release = Arc::new(Semaphore::new(0));
        let gate = release.clone();
        app.Use(async move |ctx, _| {
            ctx.response.write_async("first").await.unwrap();
            gate.acquire().await.unwrap().forget();
            ctx.response.write_async("last").await.unwrap();
        });
        let task = tokio::spawn(app.run());
        let socket = loop {
            if let Ok(socket) = TcpStream::connect(("127.0.0.1", ports[0])).await {
                break socket;
            }
            sleep(Duration::from_millis(10)).await;
        };
        (Self { ports, release, task }, socket)
    }

    fn request(&self) -> Request<Empty<Bytes>> {
        Request::get(format!("http://127.0.0.1:{}/", self.ports[0])).header("host", "localhost").body(Empty::new()).unwrap()
    }
}

#[test]
fn hyper_settings_default_omitted_fields() {
    let empty: HyperConfig = toml::from_str("").unwrap();
    assert_eq!(empty.max_request_body_size, 100 * 1024 * 1024);
    assert_eq!(empty.max_request_headers_size, 32 * 1024);
    assert_eq!(empty.header_read_timeout, 10);
    assert_eq!(empty.request_body_read_timeout, 30);
    assert_eq!(empty.min_request_body_data_rate, 0);
    assert_eq!(empty.min_request_body_data_rate_grace_period, 5);
    assert_eq!(empty.disconnect_timeout, 15);
    assert_eq!(empty.action_timeout, 0);
    assert_eq!(empty.http2_keep_alive_interval, 20);
    assert_eq!(empty.http2_keep_alive_timeout, 10);
    assert_eq!(empty.max_concurrent_requests, 1_000_000);

    let partial: HyperConfig = toml::from_str("max_http_requests_per_socket_idle_timeout = 0\nrequest_body_read_timeout = 0\ndisconnect_timeout = 0\naction_timeout = 10").unwrap();
    assert_eq!(partial.disconnect_timeout, 0);
    assert_eq!(partial.action_timeout, 10);
    assert_eq!(partial.request_body_read_timeout, 0);
    assert_eq!(partial.max_http_requests_per_socket_idle_timeout, 0);
    assert_eq!(partial.header_read_timeout, 10);
    assert_eq!(partial.max_socket_connections, HyperConfig::default().max_socket_connections);
}

#[test]
fn previous_hyper_settings_still_load() {
    let config: HyperConfig =
        toml::from_str("max_request_body_size = 4096\nmax_request_headers_size = 8192\nheader_read_timeout = 3\nhttp2_keep_alive_interval = 20\nhttp2_keep_alive_timeout = 10").unwrap();
    assert_eq!(config.max_request_body_size, 4096);
    assert_eq!(config.max_socket_connections, HyperConfig::default().max_socket_connections);
    assert_eq!(config.max_http2_requests_per_socket, 20);
    assert_eq!(config.max_http_requests_per_socket_idle_timeout, 30);
}

#[tokio::test]
async fn zero_header_timeout_allows_a_delayed_http1_header() {
    timeout(Duration::from_secs(5), async {
        let (server, mut socket) = Server::start_with(|cfg| cfg.header_read_timeout = 0).await;
        server.release.add_permits(1);
        socket.write_all(b"GET / HTTP/1.1\r\nHost: ").await.unwrap();
        sleep(Duration::from_millis(150)).await;
        socket.write_all(b"localhost\r\nConnection: close\r\n\r\n").await.unwrap();
        let mut response = Vec::new();
        socket.read_to_end(&mut response).await.unwrap();
        assert!(response.starts_with(b"HTTP/1.1 200"));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn http2_keep_alive_requires_both_timers() {
    for (interval, ack_timeout) in [(0, 1), (1, 0), (1, 1)] {
        let (_server, mut socket) = Server::start_with(|cfg| {
            cfg.http2_keep_alive_interval = interval;
            cfg.http2_keep_alive_timeout = ack_timeout;
        })
        .await;
        // Send the client preface and empty SETTINGS. A regular HTTP/2 client
        // would acknowledge PINGs automatically and hide them from this test.
        socket.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0").await.unwrap();
        let wait_for_ping = async {
            loop {
                let mut header = [0; 9];
                socket.read_exact(&mut header).await.unwrap();
                let length = u32::from_be_bytes([0, header[0], header[1], header[2]]) as usize;
                socket.read_exact(&mut vec![0; length]).await.unwrap();
                match header[3] {
                    0x04 if header[4] == 0 => socket.write_all(b"\0\0\0\x04\x01\0\0\0\0").await.unwrap(),
                    0x06 => return,
                    0x07 => panic!("unexpected GOAWAY"),
                    _ => {}
                }
            }
        };
        let ping = timeout(Duration::from_secs(2), wait_for_ping).await.is_ok();
        assert_eq!(ping, interval != 0 && ack_timeout != 0, "interval={interval}, timeout={ack_timeout}");
    }
}

#[tokio::test]
async fn socket_limit_covers_idle_connections_across_ports_and_releases_on_close() {
    timeout(Duration::from_secs(10), async {
        let (server, socket) = Server::start(0).await;
        // Complete one request so the first connection is known to be admitted and idle.
        let (mut sender, connection) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(connection);
        server.release.add_permits(1);
        let body = sender.send_request(server.request()).await.unwrap().into_body();
        assert_eq!(body.collect().await.unwrap().to_bytes(), "firstlast");

        let mut refused = TcpStream::connect(("127.0.0.1", server.ports[1])).await.unwrap();
        assert!(timeout(Duration::from_secs(1), refused.read_u8()).await.unwrap().is_err());
        drop(sender);
        driver.await.unwrap().unwrap();

        // The server may still be processing the first socket's FIN.
        server.release.add_permits(1);
        loop {
            let mut other = TcpStream::connect(("127.0.0.1", server.ports[1])).await.unwrap();
            let mut response = Vec::new();
            if other.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await.is_ok() && other.read_to_end(&mut response).await.is_ok() && !response.is_empty() {
                assert!(response.starts_with(b"HTTP/1.1 200"));
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn http1_idle_timer_starts_after_streaming_finishes() {
    timeout(Duration::from_secs(10), async {
        let (server, socket) = Server::start(1).await;
        let (mut sender, connection) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(connection);
        let mut body = sender.send_request(server.request()).await.unwrap().into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "first");
        sleep(Duration::from_millis(1200)).await;
        server.release.add_permits(1);
        assert_eq!(body.collect().await.unwrap().to_bytes(), "last");
        timeout(Duration::from_secs(3), driver).await.unwrap().unwrap().unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn http2_limits_streams_and_pings_do_not_extend_idle_time() {
    timeout(Duration::from_secs(12), async {
        let (server, socket) = Server::start(2).await;
        let (mut sender, mut connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(socket)).await.unwrap();
        let first = tokio::select! {
            result = sender.send_request(server.request()) => result.unwrap(),
            result = &mut connection => panic!("connection ended early: {result:?}"),
        };
        assert_eq!(connection.current_max_send_streams(), 2);
        let driver = tokio::spawn(connection);
        let second = sender.send_request(server.request()).await.unwrap();
        let mut first = std::pin::pin!(first.into_body().collect());
        let mut second = std::pin::pin!(second.into_body().collect());
        server.release.add_permits(1);
        let last = tokio::select! {
            result = &mut first => {
                assert_eq!(result.unwrap().to_bytes(), "firstlast");
                second
            },
            result = &mut second => {
                assert_eq!(result.unwrap().to_bytes(), "firstlast");
                first
            }
        };
        sleep(Duration::from_millis(2200)).await;
        server.release.add_permits(1);
        assert_eq!(last.await.unwrap().to_bytes(), "firstlast");
        timeout(Duration::from_secs(5), driver).await.unwrap().unwrap().unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn request_limit_is_shared_across_connections_and_released_after_the_body() {
    timeout(Duration::from_secs(10), async {
        let port = ports::free_port();
        let mut builder = ApplicationBuilder::new("request-limit");
        builder.with_loopback_ip().with_http_port(port);
        builder.configuration.insert::<HyperConfig>(|cfg| cfg.max_concurrent_requests = 1);
        let mut app = builder.build();
        let release = Arc::new(Semaphore::new(0));
        let gate = release.clone();
        app.Use(async move |ctx, _| {
            ctx.response.write_async("first").await.unwrap();
            gate.acquire().await.unwrap().forget();
            ctx.response.write_async("last").await.unwrap();
        });
        let task = tokio::spawn(app.run());
        let connect = || async {
            loop {
                if let Ok(socket) = TcpStream::connect(("127.0.0.1", port)).await {
                    break socket;
                }
                sleep(Duration::from_millis(10)).await;
            }
        };
        let request = || Request::get(format!("http://127.0.0.1:{port}/")).header("host", "localhost").body(Empty::<Bytes>::new()).unwrap();

        let (mut h2, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(connect().await)).await.unwrap();
        let h2_driver = tokio::spawn(connection);
        let first = h2.send_request(request()).await.unwrap();
        assert_eq!(first.status(), 200);

        // A stream on the same connection and a request on another one are both refused.
        assert_eq!(h2.send_request(request()).await.unwrap().status(), 503);
        let (mut h1, connection) = http1::handshake(TokioIo::new(connect().await)).await.unwrap();
        let h1_driver = tokio::spawn(connection);
        assert_eq!(h1.send_request(request()).await.unwrap().status(), 503);

        release.add_permits(1);
        assert_eq!(first.into_body().collect().await.unwrap().to_bytes(), "firstlast");

        // The refused HTTP/1.1 connection stays open and is admitted once the slot is free.
        release.add_permits(1);
        let response = loop {
            h1.ready().await.unwrap();
            let response = h1.send_request(request()).await.unwrap();
            if response.status() != 503 {
                break response;
            }
            sleep(Duration::from_millis(10)).await;
        };
        assert_eq!(response.status(), 200);
        assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "firstlast");

        h1_driver.abort();
        h2_driver.abort();
        task.abort();
    })
    .await
    .unwrap();
}

#[cfg(feature = "websocket")]
#[tokio::test]
async fn upgraded_socket_stays_active_until_websocket_close() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{client_async, tungstenite::Message};

    timeout(Duration::from_secs(8), async {
        let port = ports::free_port();
        let mut builder = ApplicationBuilder::new("upgraded-socket");
        builder.with_loopback_ip().with_http_port(port);
        builder.configuration.insert::<HyperConfig>(|cfg| {
            cfg.max_socket_connections = 2;
            cfg.max_concurrent_requests = 1;
            cfg.max_http_requests_per_socket_idle_timeout = 1;
        });
        let mut app = builder.build();
        app.use_web_sockets().Use(async |ctx, _| {
            if !ctx.web_sockets().is_web_socket_request() {
                return;
            }
            let mut ws = ctx.web_sockets().accept_web_socket_async().await.unwrap();
            while let Ok(Some(message)) = ws.receive_async().await {
                if message.is_close() || ws.send_async(message).await.is_err() {
                    break;
                }
            }
        });
        let task = tokio::spawn(app.run());
        let socket = loop {
            if let Ok(socket) = TcpStream::connect(("127.0.0.1", port)).await {
                break socket;
            }
            sleep(Duration::from_millis(10)).await;
        };
        let (mut ws, _) = client_async(format!("ws://127.0.0.1:{port}/"), socket).await.unwrap();
        sleep(Duration::from_millis(1200)).await;
        // The upgraded socket gave back its request slot, so a plain request is admitted.
        let mut plain = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        plain.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let mut status = [0; 12];
        plain.read_exact(&mut status).await.unwrap();
        assert_eq!(&status, b"HTTP/1.1 204");
        let mut refused = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        assert!(timeout(Duration::from_millis(750), refused.read_u8()).await.unwrap().is_err());
        ws.send(Message::text("open")).await.unwrap();
        assert_eq!(ws.next().await.unwrap().unwrap(), Message::text("open"));
        ws.close(None).await.unwrap();
        drop(ws);
        task.abort();
    })
    .await
    .unwrap();
}

/// The idle timeout is one second. `/wait` answers after three seconds, other paths send `size` bytes.
async fn start_download(size: usize, limit: impl Fn(&mut HyperConfig)) -> (u16, tokio::task::JoinHandle<()>) {
    let port = ports::free_port();
    let mut builder = ApplicationBuilder::new("download");
    builder.with_loopback_ip().with_http_port(port);
    builder.configuration.insert::<HyperConfig>(|cfg| {
        cfg.max_http_requests_per_socket_idle_timeout = 1;
        cfg.http2_keep_alive_interval = 1;
        limit(cfg);
    });
    let mut app = builder.build();
    app.Use(async move |ctx, _| {
        if ctx.request.path() == "/wait" {
            sleep(Duration::from_secs(3)).await;
            ctx.response.write_async("done").await.unwrap();
            return;
        }
        ctx.response.headers.insert("content-length", size.into());
        let chunk = [b'x'; 64 * 1024];
        for _ in 0..size / chunk.len() {
            if ctx.response.write_async(&chunk).await.is_err() {
                return;
            }
        }
        let _ = ctx.response.complete_async().await;
        let _ = ctx.request.body.read_to_end().await;
    });
    (port, tokio::spawn(app.run()))
}

async fn connect(port: u16) -> TcpStream {
    loop {
        if let Ok(socket) = TcpStream::connect(("127.0.0.1", port)).await {
            return socket;
        }
        sleep(Duration::from_millis(10)).await;
    }
}

/// Reads the status line and leaves the rest of the response unread.
async fn start_reading(port: u16, request: &str) -> std::io::Result<(TcpStream, [u8; 12])> {
    let mut socket = connect(port).await;
    socket.write_all(format!("{request} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes()).await?;
    let mut status = [0; 12];
    socket.read_exact(&mut status).await?;
    Ok((socket, status))
}

/// Waits until another client is served again.
async fn wait_for_a_free_slot(port: u16) {
    let served = async {
        while !matches!(start_reading(port, "GET /").await, Ok((_, status)) if status == *b"HTTP/1.1 200") {
            sleep(Duration::from_millis(100)).await;
        }
    };
    // The kernel takes some more data in the first seconds after the client stops.
    timeout(Duration::from_secs(15), served).await.expect("the stalled client still holds its slot");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_that_stops_reading_loses_its_request_slot() {
    let (port, server) = start_download(64 * 1024 * 1024, |cfg| cfg.max_concurrent_requests = 1).await;
    let (_stalled, status) = start_reading(port, "GET /").await.unwrap();
    assert_eq!(&status, b"HTTP/1.1 200");
    assert_eq!(&start_reading(port, "GET /").await.unwrap().1, b"HTTP/1.1 503");
    wait_for_a_free_slot(port).await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_behind_an_unread_response_does_not_keep_the_connection_open() {
    // The response fits into the buffers of the kernel and of Hyper, but not into those of the kernel alone.
    // The request body ends after it, so Hyper takes the next request while the end of the response is unsent.
    let stall = async |chunks: usize| {
        let (port, server) = start_download(chunks * 64 * 1024, |cfg| cfg.max_socket_connections = 1).await;
        let mut stalled = connect(port).await;
        stalled.write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1\r\n\r\n").await.unwrap();
        sleep(Duration::from_millis(500)).await;
        stalled.write_all(b"xGET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        assert!(start_reading(port, "GET /").await.is_err(), "the stalled client uses the only socket");
        wait_for_a_free_slot(port).await;
        server.abort();
    };
    tokio::join!(stall(14), stall(19));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_http2_client_that_keeps_its_window_closed_loses_its_request_slot() {
    let (port, server) = start_download(64 * 1024 * 1024, |cfg| cfg.max_concurrent_requests = 1).await;
    let (mut sender, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(connect(port).await)).await.unwrap();
    // The client keeps reading the socket and answers PINGs, but does not take the body.
    let driver = tokio::spawn(connection);
    let request = Request::get(format!("http://127.0.0.1:{port}/")).header("host", "localhost").body(Empty::<Bytes>::new()).unwrap();
    let stalled = sender.send_request(request).await.unwrap();
    assert_eq!(stalled.status(), 200);
    assert_eq!(&start_reading(port, "GET /").await.unwrap().1, b"HTTP/1.1 503");
    wait_for_a_free_slot(port).await;
    driver.abort();
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_http2_download_does_not_end_other_streams() {
    let (port, server) = start_download(64 * 1024 * 1024, |_| {}).await;
    let (mut sender, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(connect(port).await)).await.unwrap();
    let driver = tokio::spawn(connection);
    let request = |path: &str| Request::get(format!("http://127.0.0.1:{port}{path}")).header("host", "localhost").body(Empty::<Bytes>::new()).unwrap();
    let paused = sender.send_request(request("/")).await.unwrap();
    let other = sender.send_request(request("/wait")).await.unwrap();
    assert_eq!(other.into_body().collect().await.unwrap().to_bytes(), "done");
    // Now only the paused download is left, so the connection counts as idle.
    let _ = timeout(Duration::from_secs(5), driver).await.expect("the connection is still open");
    drop(paused);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slow_client_receives_the_whole_response() {
    // More than the buffers hold, so the server has to see that the client keeps reading.
    let size = 40 * 64 * 1024;
    let (port, server) = start_download(size, |_| {}).await;
    let (mut socket, _) = start_reading(port, "GET /").await.unwrap();
    let mut response = Vec::new();
    loop {
        sleep(Duration::from_millis(300)).await;
        let mut part = vec![0; 64 * 1024];
        let count = socket.read(&mut part).await.unwrap();
        if count == 0 {
            break;
        }
        response.extend_from_slice(&part[..count]);
    }
    let head = response.windows(4).position(|bytes| bytes == b"\r\n\r\n").unwrap() + 4;
    assert_eq!(response.len() - head, size);
    server.abort();
}
