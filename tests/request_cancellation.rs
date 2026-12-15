use asp_dot_rust::{Application, ApplicationBuilder};
use http_body_util::{BodyExt, Empty};
use hyper::{
    Request,
    body::Bytes,
    client::conn::{http1, http2},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::time::Duration;
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::{sleep, timeout},
};

async fn start(configure: impl FnOnce(&mut Application)) -> (JoinHandle<()>, TcpStream, u16) {
    start_with_builder(ApplicationBuilder::new("cancellation"), configure).await
}

async fn start_with_builder(mut builder: ApplicationBuilder, configure: impl FnOnce(&mut Application)) -> (JoinHandle<()>, TcpStream, u16) {
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    builder.with_loopback_ip().with_http_port(port);
    let mut app = builder.build();
    configure(&mut app);
    let task = tokio::spawn(app.run());
    loop {
        if let Ok(socket) = TcpStream::connect(("127.0.0.1", port)).await {
            return (task, socket, port);
        }
        assert!(!task.is_finished());
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn disconnect_before_headers_signals_the_request_token() {
    use tokio::io::AsyncWriteExt;

    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, mut socket, _) = start(|app| {
            app.map("/", async move |ctx| {
                tx.send(ctx.request_aborted.clone()).unwrap();
                std::future::pending::<()>().await;
            });
        })
        .await;
        socket.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let token = rx.recv().await.unwrap();
        assert!(!token.is_cancelled());
        drop(socket);
        token.cancelled().await;
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn disconnect_after_head_headers_drops_the_handler_and_releases_the_slot() {
    timeout(Duration::from_secs(5), async {
        let mut builder = ApplicationBuilder::new("head-cancellation");
        builder.configuration.insert::<asp_dot_rust::configuration::HyperConfig>(|cfg| {
            cfg.max_concurrent_requests = 1;
            cfg.max_http_requests_per_socket_idle_timeout = 0;
        });
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start_with_builder(builder, |app| {
            app.map("/pending", async move |ctx| {
                ctx.response.start_async().await.unwrap();
                let (guard, dropped) = oneshot::channel::<()>();
                tx.send((ctx.request_aborted.clone(), dropped)).unwrap();
                std::future::pending::<()>().await;
                drop(guard);
            });
            app.map("/ready", async |ctx| {
                ctx.response.status_code = http::StatusCode::OK;
            });
        })
        .await;
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        let response = client.send_request(Request::head("/pending").body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
        assert_eq!(response.status(), 200);
        assert!(response.into_body().collect().await.unwrap().to_bytes().is_empty());
        let (token, dropped) = rx.recv().await.unwrap();
        assert!(!token.is_cancelled());
        driver.abort();
        token.cancelled().await;
        assert!(dropped.await.is_err());

        let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        let response = client.send_request(Request::get("/ready").body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
        assert_eq!(response.status(), 200);
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn replacing_request_aborted_does_not_abort_a_successful_response() {
    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, _) = start(|app| {
            app.Use(async move |ctx, next| {
                let original = ctx.request_aborted.clone();
                ctx.request_aborted = original.child_token();
                ctx.request_aborted.cancel();
                tx.send(original).unwrap();
                next(ctx).await
            });
            app.map("/", async |ctx| {
                assert!(ctx.request_aborted.is_cancelled());
                ctx.response.status_code = http::StatusCode::OK;
                ctx.response.body = b"done".to_vec();
            });
        })
        .await;
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        for method in [http::Method::GET, http::Method::HEAD] {
            let req = Request::builder().method(method).uri("/").body(Empty::<Bytes>::new()).unwrap();
            let response = client.send_request(req).await.unwrap();
            assert_eq!(response.status(), 200);
            response.into_body().collect().await.unwrap();
            assert!(!rx.recv().await.unwrap().is_cancelled());
        }
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cancellation_interrupts_pending_requests_and_streams_independently() {
    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start(|app| {
            app.Use(async move |ctx, _| {
                if ctx.request.raw_path() == "/stream" {
                    ctx.response.write_async("first").await.unwrap();
                }
                let (guard, dropped) = oneshot::channel::<()>();
                tx.send((ctx.request_aborted.clone(), dropped)).unwrap();
                std::future::pending::<()>().await;
                drop(guard);
            });
        })
        .await;
        let (mut client, conn) = http2::handshake(TokioExecutor::new(), TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        let request = |path| Request::get(format!("http://127.0.0.1:{port}/{path}")).body(Empty::<Bytes>::new()).unwrap();
        let mut body = client.send_request(request("stream")).await.unwrap().into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "first");
        let (stream, stream_dropped) = rx.recv().await.unwrap();
        let pending = client.send_request(request("pending"));
        let (token, dropped) = rx.recv().await.unwrap();

        token.cancel();
        assert!(dropped.await.is_err());
        assert!(pending.await.is_err());
        assert!(!stream.is_cancelled());

        stream.cancel();
        assert!(stream_dropped.await.is_err());
        assert!(body.collect().await.is_err());
        let reset = client.send_request(request("reset"));
        let (reset_token, reset_dropped) = rx.recv().await.unwrap();
        drop(reset);
        reset_token.cancelled().await;
        assert!(reset_dropped.await.is_err());
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cancelling_and_returning_in_one_poll_skips_the_endpoint_and_buffered_response() {
    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, _) = start(|app| {
            let signal = tx.clone();
            app.Use(async move |ctx, next| {
                ctx.response.status_code = http::StatusCode::OK;
                ctx.response.body = b"discard".to_vec();
                let token = ctx.request_aborted.clone();
                ctx.abort();
                signal.send(token.is_cancelled()).unwrap();
                next(ctx).await
            });
            app.map("/", async move |_| {
                tx.send(false).unwrap();
            });
        })
        .await;
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        assert!(client.send_request(Request::get("/").body(Empty::<Bytes>::new()).unwrap()).await.is_err());
        assert!(rx.recv().await.unwrap());
        assert!(rx.try_recv().is_err());
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn shutdown_drops_a_streaming_handler_without_another_write() {
    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, _) = start(|app| {
            app.map("/", async move |ctx| {
                ctx.response.write_async("started").await.unwrap();
                let (guard, dropped) = oneshot::channel::<()>();
                tx.send((ctx.request_aborted.clone(), dropped)).unwrap();
                std::future::pending::<()>().await;
                drop(guard);
            });
        })
        .await;
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        let mut body = client.send_request(Request::get("/").body(Empty::<Bytes>::new()).unwrap()).await.unwrap().into_body();
        assert!(body.frame().await.unwrap().is_ok());
        let (token, dropped) = rx.recv().await.unwrap();
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        token.cancelled().await;
        assert!(dropped.await.is_err());
        driver.abort();
    })
    .await
    .unwrap();
}

#[cfg(feature = "websocket")]
#[tokio::test]
async fn websocket_transport_failure_signals_request_aborted() {
    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start(|app| {
            app.use_web_sockets();
            app.map("/ws", async move |ctx| {
                let _ws = ctx.web_sockets().accept_web_socket_async().await.unwrap();
                tx.send(ctx.request_aborted.clone()).unwrap();
                std::future::pending::<()>().await;
            });
        })
        .await;
        let (ws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{port}/ws"), socket).await.unwrap();
        let token = rx.recv().await.unwrap();
        assert!(!token.is_cancelled());
        drop(ws);
        token.cancelled().await;
        server.abort();
    })
    .await
    .unwrap();
}

#[cfg(feature = "websocket")]
#[tokio::test]
async fn shutdown_closes_upgraded_sockets() {
    use futures_util::StreamExt;
    timeout(Duration::from_secs(5), async {
        let (server, socket, port) = start(|app| {
            app.use_web_sockets();
            app.map("/ws", async |ctx| {
                let mut ws = ctx.web_sockets().accept_web_socket_async().await.unwrap();
                let _ = ws.receive_async().await;
            });
        })
        .await;
        let (mut ws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{port}/ws"), socket).await.unwrap();
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        assert!(!matches!(ws.next().await, Some(Ok(message)) if !message.is_close()));
    })
    .await
    .unwrap();
}

#[cfg(all(feature = "websocket", panic = "unwind"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hosted_service_panic_stops_websocket_echo_and_pong() {
    use asp_dot_rust::{hosted_service::BackGroundService, http_context::WebSocketMessage as Message, macros::DependencyInjectableService};
    use futures_util::{SinkExt, StreamExt};

    static FAIL: tokio::sync::Notify = tokio::sync::Notify::const_new();

    #[derive(DependencyInjectableService)]
    struct Worker;

    #[async_trait::async_trait]
    impl BackGroundService for Worker {
        async fn invoke_async(&mut self) {
            FAIL.notified().await;
            panic!("intentional hosted service failure");
        }
    }

    timeout(Duration::from_secs(5), async {
        let mut builder = ApplicationBuilder::new("websocket-shutdown");
        builder.add_hosted_service::<Worker>();
        let (tx, mut received) = mpsc::unbounded_channel();
        let (server, socket, port) = start_with_builder(builder, |app| {
            app.use_web_sockets();
            app.map("/ws", async move |ctx| {
                let mut ws = ctx.web_sockets().accept_web_socket_async().await.unwrap();
                while let Ok(Some(message)) = ws.receive_async().await {
                    tx.send(ctx.request_aborted.clone()).unwrap();
                    if ws.send_async(message).await.is_err() {
                        break;
                    }
                }
            });
        })
        .await;
        let (mut ws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{port}/ws"), socket).await.unwrap();
        ws.send(Message::text("before")).await.unwrap();
        assert_eq!(ws.next().await.unwrap().unwrap(), Message::text("before"));
        ws.send(Message::Ping("before".into())).await.unwrap();
        assert_eq!(ws.next().await.unwrap().unwrap(), Message::Pong("before".into()));
        let token = received.recv().await.unwrap();
        assert!(!token.is_cancelled());

        FAIL.notify_one();
        assert!(server.await.unwrap_err().is_panic());
        assert!(token.is_cancelled());
        // A local send can succeed before TCP reports that the peer closed.
        let _ = ws.send(Message::text("after")).await;
        let _ = ws.send(Message::Ping("after".into())).await;
        if let Some(Ok(message)) = ws.next().await {
            assert!(message.is_close(), "unexpected frame after shutdown: {message:?}");
        }
        assert!(received.recv().await.is_none(), "the handler received data after shutdown");
    })
    .await
    .unwrap();
}
