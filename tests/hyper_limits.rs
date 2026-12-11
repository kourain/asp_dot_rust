use asp_dot_rust::{ApplicationBuilder, configuration::HyperConfig};
use http_body_util::{BodyExt, Empty};
use hyper::{
    Request,
    body::Bytes,
    client::conn::{http1, http2},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::{io::ErrorKind, net::TcpListener, sync::Arc, time::Duration};
use tokio::{
    io::AsyncReadExt,
    net::TcpStream,
    sync::Notify,
    task::JoinHandle,
    time::{sleep, timeout},
};

async fn start_server(idle_seconds: u64) -> ([u16; 2], TcpStream, Arc<Notify>, JoinHandle<()>) {
    let reservations = [(); 2].map(|()| TcpListener::bind(("127.0.0.1", 0)).unwrap());
    let ports = reservations.each_ref().map(|listener| listener.local_addr().unwrap().port());
    let mut builder = ApplicationBuilder::new("hyper-limits");
    builder.with_loopback_ip().with_http_port(ports[0]).with_http_port(ports[1]);
    builder.configuration.update::<HyperConfig>(|cfg| {
        cfg.max_socket_connections = 1;
        cfg.max_http2_requests_per_socket = 2;
        cfg.max_http_requests_per_socket_idle_timeout = idle_seconds;
        cfg.http2_keep_alive_interval = 1;
    });
    let mut app = builder.build();
    let release = Arc::new(Notify::new());
    let finish_response = release.clone();
    app.Use(async move |ctx, _| {
        ctx.response.write_async(b"first").await.unwrap();
        finish_response.notified().await;
        ctx.response.write_async(b"last").await.unwrap();
    });
    drop(reservations);
    let server = tokio::spawn(app.run());
    let stream = loop {
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", ports[0])).await {
            break stream;
        }
        sleep(Duration::from_millis(10)).await;
    };
    (ports, stream, release, server)
}

fn request(port: u16) -> Request<Empty<Bytes>> {
    Request::get("/").header("host", format!("127.0.0.1:{port}")).body(Empty::new()).unwrap()
}

#[tokio::test]
async fn socket_limit_is_shared_and_http1_idle_timeout_spares_active_streams() {
    timeout(Duration::from_secs(10), async {
        let (ports, socket, release, server) = start_server(1).await;
        let (mut sender, connection) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(connection);
        let mut body = sender.send_request(request(ports[0])).await.unwrap().into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "first");

        let mut rejected = TcpStream::connect(("127.0.0.1", ports[1])).await.unwrap();
        let read = timeout(Duration::from_millis(750), rejected.read_u8())
            .await
            .expect("second listener admitted a socket above the shared cap");
        assert!(matches!(read.unwrap_err().kind(), ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted));

        sleep(Duration::from_millis(1_100)).await;
        release.notify_one();
        assert_eq!(body.collect().await.unwrap().to_bytes(), "last");
        timeout(Duration::from_secs(3), driver).await.expect("HTTP/1 connection stayed open while idle").unwrap().unwrap();

        let socket = TcpStream::connect(("127.0.0.1", ports[1])).await.unwrap();
        let (mut sender, connection) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        tokio::spawn(connection);
        release.notify_one();
        let response = sender.send_request(request(ports[1])).await.unwrap();
        assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "firstlast");
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn http2_advertises_stream_limit_and_closes_when_idle() {
    timeout(Duration::from_secs(12), async {
        let (ports, socket, release, server) = start_server(2).await;
        let (mut sender, mut connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(socket)).await.unwrap();
        let request = Request::get(format!("http://127.0.0.1:{}/", ports[0])).body(Empty::<Bytes>::new()).unwrap();
        let response = tokio::select! {
            response = sender.send_request(request) => response.unwrap(),
            result = &mut connection => panic!("HTTP/2 disconnected before responding: {result:?}"),
        };
        assert_eq!(connection.current_max_send_streams(), 2);
        let driver = tokio::spawn(connection);
        let mut body = response.into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "first");
        sleep(Duration::from_millis(2_100)).await;
        release.notify_one();
        let body = body.collect().await.unwrap().to_bytes();
        assert_eq!(body, "last");
        let _ = timeout(Duration::from_secs(5), driver).await.expect("HTTP/2 connection stayed open while idle").unwrap();
        server.abort();
    })
    .await
    .unwrap();
}
