use asp_dot_rust::{ApplicationBuilder, configuration::HyperConfig};
use http_body_util::{BodyExt, Empty};
use hyper::{
    Request,
    body::Bytes,
    client::conn::{http1, http2},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::{net::TcpListener, sync::Arc, time::Duration};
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
        let listeners = [(); 2].map(|_| TcpListener::bind(("127.0.0.1", 0)).unwrap());
        let ports = listeners.each_ref().map(|listener| listener.local_addr().unwrap().port());
        let mut builder = ApplicationBuilder::new("hyper-limits");
        builder.with_loopback_ip().with_http_port(ports[0]).with_http_port(ports[1]);
        builder.configuration.insert::<HyperConfig>(|cfg| {
            cfg.max_socket_connections = 1;
            cfg.max_http2_requests_per_socket = 2;
            cfg.max_http_requests_per_socket_idle_timeout = idle;
            cfg.http2_keep_alive_interval = 1;
        });
        let mut app = builder.build();
        let release = Arc::new(Semaphore::new(0));
        let gate = release.clone();
        app.Use(async move |ctx, _| {
            ctx.response.write_async("first").await.unwrap();
            gate.acquire().await.unwrap().forget();
            ctx.response.write_async("last").await.unwrap();
        });
        drop(listeners);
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
        Request::get(format!("http://127.0.0.1:{}/", self.ports[0])).body(Empty::new()).unwrap()
    }
}

#[test]
fn hyper_settings_default_omitted_fields() {
    let empty: HyperConfig = toml::from_str("").unwrap();
    assert_eq!(empty.max_request_body_size, 100 * 1024 * 1024);
    assert_eq!(empty.max_request_headers_size, 32 * 1024);
    assert_eq!(empty.header_read_timeout, 10);
    assert_eq!(empty.http2_keep_alive_interval, 20);
    assert_eq!(empty.http2_keep_alive_timeout, 10);

    let partial: HyperConfig = toml::from_str("max_http_requests_per_socket_idle_timeout = 0").unwrap();
    assert_eq!(partial.max_http_requests_per_socket_idle_timeout, 0);
    assert_eq!(partial.header_read_timeout, 10);
    assert_eq!(partial.max_socket_connections, 65_536);
}

#[test]
fn previous_hyper_settings_still_load() {
    let config: HyperConfig =
        toml::from_str("max_request_body_size = 4096\nmax_request_headers_size = 8192\nheader_read_timeout = 3\nhttp2_keep_alive_interval = 20\nhttp2_keep_alive_timeout = 10").unwrap();
    assert_eq!(config.max_request_body_size, 4096);
    assert_eq!(config.max_socket_connections, 65_536);
    assert_eq!(config.max_http2_requests_per_socket, 20);
    assert_eq!(config.max_http_requests_per_socket_idle_timeout, 30);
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

#[cfg(feature = "websocket")]
#[tokio::test]
async fn upgraded_socket_stays_active_until_websocket_close() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{client_async, tungstenite::Message};

    timeout(Duration::from_secs(8), async {
        let port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let mut builder = ApplicationBuilder::new("upgraded-socket");
        builder.with_loopback_ip().with_http_port(port);
        builder.configuration.insert::<HyperConfig>(|cfg| {
            cfg.max_socket_connections = 1;
            cfg.max_http_requests_per_socket_idle_timeout = 1;
        });
        let mut app = builder.build();
        app.use_web_sockets().Use(async |ctx, _| {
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
