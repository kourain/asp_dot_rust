mod ports;

use asp_dot_rust::{Application, ApplicationBuilder, configuration::HyperLimit};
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
    let port = ports::free_port();
    builder.with_loopback_ip().with_http_port(port);
    let mut app = builder.build();
    app.use_request_timeout();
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

#[cfg(feature = "controller")]
mod actions {
    use super::*;
    use asp_dot_rust::{
        api_controller,
        controller::{FromRoute, action_timeout, get},
        http_context::{CancellationToken, HttpContext},
        macros::controller,
    };

    api_controller!(CancellationController {});
    static STARTED: tokio::sync::Notify = tokio::sync::Notify::const_new();
    static ACTION: std::sync::OnceLock<(CancellationToken, tokio::sync::Notify)> = std::sync::OnceLock::new();

    #[controller]
    impl CancellationController {
        fn new(http_context: HttpContext) -> Self {
            Self { http_context }
        }

        #[get("/cancel/{id}")]
        async fn cancel(&self, id: FromRoute<u32>, cancellation: CancellationToken) {
            assert_eq!(*id, 42);
            assert!(!cancellation.is_cancelled());
            ACTION.set((cancellation.clone(), tokio::sync::Notify::new())).unwrap();
            STARTED.notify_one();
            cancellation.cancelled().await;
            tokio::task::yield_now().await;
            ACTION.get().unwrap().1.notify_one();
        }

        #[get("/slow")]
        async fn slow(&mut self) {
            self.http_context.response.body = b"discard me".to_vec();
            std::future::pending::<()>().await;
        }

        #[get("/limited")]
        #[action_timeout(1)]
        async fn limited(&self) {
            std::future::pending::<()>().await;
        }
    }

    api_controller!(TimedController {});

    #[controller("timed")]
    #[action_timeout(1)]
    impl TimedController {
        fn new(http_context: HttpContext) -> Self {
            Self { http_context }
        }

        #[get("/inherited")]
        async fn inherited(&self) {
            std::future::pending::<()>().await;
        }

        #[get("/unlimited")]
        #[action_timeout(0)]
        async fn unlimited(&mut self) {
            sleep(Duration::from_millis(1200)).await;
            self.http_context.response.status_code = http::StatusCode::OK;
            self.http_context.response.body = b"finished".to_vec();
        }
    }

    #[tokio::test]
    async fn route_and_controller_can_enable_a_timeout_when_the_global_limit_is_off() {
        timeout(Duration::from_secs(6), async {
            let mut builder = ApplicationBuilder::new("route-timeout");
            builder.add_controllers();
            let (server, socket, _) = start_with_builder(builder, |_| {}).await;
            let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
            let driver = tokio::spawn(conn);
            for path in ["/limited", "/timed/inherited"] {
                client.ready().await.unwrap();
                let response = client.send_request(Request::get(path).header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
                assert_eq!(response.status(), 408, "{path}");
                assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "Request Timeout");
            }
            driver.abort();
            server.abort();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn zero_on_an_action_disables_both_controller_and_global_action_limits() {
        timeout(Duration::from_secs(5), async {
            let mut builder = ApplicationBuilder::new("route-timeout-off");
            builder.add_controllers();
            builder.configuration.update::<HyperLimit>(|cfg| cfg.action_timeout = 1);
            let (server, socket, _) = start_with_builder(builder, |_| {}).await;
            let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
            let driver = tokio::spawn(conn);
            let response = client.send_request(Request::get("/timed/unlimited").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "finished");
            driver.abort();
            server.abort();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn controller_binds_request_aborted_and_times_out_an_unresponsive_action() {
        use tokio::io::AsyncWriteExt;
        timeout(Duration::from_secs(6), async {
            let mut builder = ApplicationBuilder::new("action-binding");
            builder.add_controllers();
            builder.configuration.insert::<HyperLimit>(|cfg| cfg.action_timeout = 1);
            let (server, mut socket, port) = start_with_builder(builder, |_| {}).await;
            socket.write_all(b"GET /cancel/42 HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
            STARTED.notified().await;
            drop(socket);
            let (token, finished) = ACTION.get().unwrap();
            timeout(Duration::from_millis(750), finished.notified()).await.unwrap();
            assert!(token.is_cancelled());

            let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
            let driver = tokio::spawn(conn);
            let response = client.send_request(Request::get("/slow").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
            assert_eq!(response.status(), 408);
            assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "Request Timeout");
            driver.abort();
            server.abort();
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn zero_action_timeout_allows_an_async_handler_to_finish() {
    timeout(Duration::from_secs(5), async {
        let mut builder = ApplicationBuilder::new("no-action-timeout");
        builder.configuration.update::<HyperLimit>(|cfg| cfg.action_timeout = 0);
        let (server, socket, _) = start_with_builder(builder, |app| {
            app.map("/", async |ctx| {
                sleep(Duration::from_millis(50)).await;
                ctx.response.status_code = http::StatusCode::OK;
                ctx.response.body = b"finished".to_vec();
            });
        })
        .await;
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        let response = client.send_request(Request::get("/").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "finished");
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn stream_can_finish_after_disconnect_but_connected_action_still_has_its_own_deadline() {
    timeout(Duration::from_secs(6), async {
        let mut builder = ApplicationBuilder::new("action-deadline");
        builder.configuration.insert::<HyperLimit>(|cfg| {
            cfg.action_timeout = 1;
            cfg.max_concurrent_requests = 1;
        });
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start_with_builder(builder, |app| {
            app.map("/stream", async move |ctx| {
                ctx.response.write_async("a").await.unwrap();
                let (done, finished) = oneshot::channel();
                tx.send((ctx.request_aborted.clone(), finished)).unwrap();
                ctx.request_aborted.cancelled().await;
                tokio::task::yield_now().await;
                done.send(()).unwrap();
            });
            app.map("/ready", async |ctx| ctx.response.status_code = http::StatusCode::OK);
        })
        .await;
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        let stream = || Request::get("/stream").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap();
        let mut body = client.send_request(stream()).await.unwrap().into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "a");
        let (token, finished) = rx.recv().await.unwrap();
        driver.abort();
        timeout(Duration::from_millis(750), async {
            token.cancelled().await;
            finished.await.unwrap();
        })
        .await
        .unwrap();

        let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        wait_for_slot(&mut client).await;
        client.ready().await.unwrap();
        let mut body = client.send_request(stream()).await.unwrap().into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "a");
        let (token, finished) = rx.recv().await.unwrap();
        assert!(body.collect().await.is_err());
        assert!(finished.await.is_err());
        assert!(token.is_cancelled());
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn disconnect_before_headers_allows_async_cleanup_and_keeps_the_slot() {
    use tokio::io::AsyncWriteExt;

    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut builder = ApplicationBuilder::new("disconnect");
        builder.configuration.update::<HyperLimit>(|cfg| cfg.max_concurrent_requests = 1);
        let (server, mut socket, port) = start_with_builder(builder, |app| {
            app.map("/", async move |ctx| {
                let (resume, wait) = oneshot::channel();
                let (done, finished) = oneshot::channel();
                tx.send((ctx.request_aborted.clone(), resume, finished)).unwrap();
                wait.await.unwrap();
                done.send(ctx.response.write_async("too late").await.unwrap_err().kind()).unwrap();
            });
            app.map("/ready", async |ctx| ctx.response.status_code = http::StatusCode::OK);
        })
        .await;
        socket.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let (token, resume, finished) = rx.recv().await.unwrap();
        assert!(!token.is_cancelled());
        drop(socket);
        token.cancelled().await;
        let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        assert_eq!(client.send_request(Request::get("/ready").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap().status(), 503);
        resume.send(()).unwrap();
        assert_eq!(finished.await.unwrap(), std::io::ErrorKind::BrokenPipe);
        wait_for_slot(&mut client).await;
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn zero_disconnect_timeout_drops_the_handler_after_headers_and_releases_the_slot() {
    for path in ["/head", "/not-modified", "/zero", "/partial"] {
        check_header_disconnect(path).await;
    }
}

async fn check_header_disconnect(path: &'static str) {
    timeout(Duration::from_secs(5), async {
        let mut builder = ApplicationBuilder::new("header-cancellation");
        builder.configuration.insert::<asp_dot_rust::configuration::HyperConfig>(|cfg| {
            cfg.max_concurrent_requests = 1;
            cfg.max_http_requests_per_socket_idle_timeout = 0;
            cfg.disconnect_timeout = 0;
        });
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start_with_builder(builder, |app| {
            app.map(path, async move |ctx| {
                match path {
                    "/not-modified" => ctx.response.status_code = http::StatusCode::NOT_MODIFIED,
                    "/zero" => {
                        ctx.response.headers.insert(http::header::CONTENT_LENGTH, "0".parse().unwrap());
                    }
                    "/partial" => {
                        ctx.response.headers.insert(http::header::CONTENT_LENGTH, "2".parse().unwrap());
                        ctx.response.write_async("x").await.unwrap();
                    }
                    _ => {}
                }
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
        let req = if path == "/head" { Request::head(path) } else { Request::get(path) };
        let req = req.header("host", "localhost");
        let response = client.send_request(req.body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
        assert_eq!(response.status(), if path == "/not-modified" { 304 } else { 200 });
        let mut body = response.into_body();
        if path == "/partial" {
            assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "x");
        } else {
            assert!(body.collect().await.unwrap().to_bytes().is_empty());
        }
        let (token, dropped) = rx.recv().await.unwrap();
        assert!(!token.is_cancelled());
        driver.abort();
        token.cancelled().await;
        assert!(dropped.await.is_err());

        let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        wait_for_slot(&mut client).await;
        driver.abort();
        server.abort();
    })
    .await
    .unwrap_or_else(|_| panic!("disconnect did not release {path}"));
}

#[tokio::test]
async fn disconnect_after_last_write_allows_cleanup_and_releases_the_slot() {
    for path in ["/fixed", "/complete", "/empty"] {
        timeout(Duration::from_secs(5), async {
            let mut builder = ApplicationBuilder::new("after-last-write");
            builder.configuration.insert::<asp_dot_rust::configuration::HyperConfig>(|cfg| cfg.max_concurrent_requests = 1);
            let (tx, mut rx) = mpsc::unbounded_channel();
            let (server, socket, port) = start_with_builder(builder, |app| {
                app.map(path, async move |ctx| {
                    ctx.response.status_code = http::StatusCode::OK;
                    if path == "/fixed" {
                        ctx.response.headers.insert(http::header::CONTENT_LENGTH, "2".parse().unwrap());
                        ctx.response.write_async("a").await.unwrap();
                        ctx.response.write_async("b").await.unwrap();
                    } else {
                        if path == "/complete" {
                            ctx.response.write_async("ab").await.unwrap();
                        }
                        ctx.response.complete_async().await.unwrap();
                    }
                    let (done, finished) = oneshot::channel();
                    tx.send((ctx.request_aborted.clone(), finished)).unwrap();
                    ctx.request_aborted.cancelled().await;
                    tokio::task::yield_now().await;
                    done.send(()).unwrap();
                });
                app.map("/ready", async |ctx| ctx.response.status_code = http::StatusCode::OK);
            })
            .await;
            let (mut client, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
            let driver = tokio::spawn(conn);
            let response = client.send_request(Request::get(path).header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), if path == "/empty" { "" } else { "ab" });
            let (token, finished) = rx.recv().await.unwrap();
            assert!(!token.is_cancelled());
            let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let (mut other, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
            let other_driver = tokio::spawn(conn);
            assert_eq!(other.send_request(Request::get("/ready").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap().status(), 503);
            driver.abort();
            token.cancelled().await;
            finished.await.unwrap();
            wait_for_slot(&mut other).await;
            other_driver.abort();
            server.abort();
        })
        .await
        .unwrap_or_else(|_| panic!("cleanup stalled for {path}"));
    }
}

#[tokio::test]
async fn http2_disconnect_after_complete_allows_cleanup() {
    timeout(Duration::from_secs(5), async {
        let mut builder = ApplicationBuilder::new("http2-cleanup");
        builder.configuration.insert::<asp_dot_rust::configuration::HyperConfig>(|cfg| cfg.max_concurrent_requests = 1);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start_with_builder(builder, |app| {
            app.map("/done", async move |ctx| {
                ctx.response.write_async("done").await.unwrap();
                ctx.response.complete_async().await.unwrap();
                let (done, finished) = oneshot::channel();
                tx.send((ctx.request_aborted.clone(), finished)).unwrap();
                ctx.request_aborted.cancelled().await;
                tokio::task::yield_now().await;
                done.send(()).unwrap();
            });
            app.map("/ready", async |ctx| ctx.response.status_code = http::StatusCode::OK);
        })
        .await;
        let (mut client, conn) = http2::handshake(TokioExecutor::new(), TokioIo::new(socket)).await.unwrap();
        let driver = tokio::spawn(conn);
        let request = Request::get(format!("http://127.0.0.1:{port}/done")).header("host", "localhost").body(Empty::<Bytes>::new()).unwrap();
        let response = client.send_request(request).await.unwrap();
        assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "done");
        let (token, finished) = rx.recv().await.unwrap();
        assert!(!token.is_cancelled());
        driver.abort();
        token.cancelled().await;
        finished.await.unwrap();
        let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (mut other, conn) = http1::handshake(TokioIo::new(socket)).await.unwrap();
        let other_driver = tokio::spawn(conn);
        wait_for_slot(&mut other).await;
        server.abort();
        other_driver.abort();
    })
    .await
    .unwrap();
}

async fn wait_for_slot(client: &mut http1::SendRequest<Empty<Bytes>>) {
    loop {
        client.ready().await.unwrap();
        let status = client.send_request(Request::get("/ready").header("host", "localhost").body(Empty::new()).unwrap()).await.unwrap().status();
        if status != 503 {
            assert_eq!(status, 200);
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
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
            let req = Request::builder().method(method).uri("/").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap();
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
        let mut builder = ApplicationBuilder::new("stream-reset");
        builder.configuration.update::<HyperLimit>(|cfg| cfg.disconnect_timeout = 1);
        let (server, socket, port) = start_with_builder(builder, |app| {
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
        let request = |path| Request::get(format!("http://127.0.0.1:{port}/{path}")).header("host", "localhost").body(Empty::<Bytes>::new()).unwrap();
        let mut body = client.send_request(request("stream")).await.unwrap().into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "first");
        let (stream, stream_dropped) = rx.recv().await.unwrap();
        let pending = client.send_request(request("pending"));
        let (token, dropped) = rx.recv().await.unwrap();

        token.cancel();
        assert!(timeout(Duration::from_millis(750), dropped).await.unwrap().is_err());
        assert!(pending.await.is_err());
        assert!(!stream.is_cancelled());

        let reset = client.send_request(request("reset"));
        let (reset_token, mut reset_dropped) = rx.recv().await.unwrap();
        // Staying connected longer than the grace period must not consume it.
        sleep(Duration::from_millis(1100)).await;
        assert!(!reset_token.is_cancelled());
        drop(reset);
        reset_token.cancelled().await;
        assert!(timeout(Duration::from_millis(800), &mut reset_dropped).await.is_err());
        assert!(reset_dropped.await.is_err());
        assert!(!stream.is_cancelled());
        stream.cancel();
        assert!(stream_dropped.await.is_err());
        assert!(body.collect().await.is_err());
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
        assert!(client.send_request(Request::get("/").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.is_err());
        assert!(rx.recv().await.unwrap());
        assert!(rx.try_recv().is_err());
        driver.abort();
        server.abort();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn shutdown_and_explicit_abort_interrupt_disconnect_cleanup() {
    use tokio::io::AsyncWriteExt;

    for abort in [false, true] {
        timeout(Duration::from_secs(5), async {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let (server, mut socket, _) = start(|app| {
                app.map("/", async move |ctx| {
                    let (guard, dropped) = oneshot::channel::<()>();
                    tx.send(None).unwrap();
                    ctx.request_aborted.cancelled().await;
                    tx.send(Some(dropped)).unwrap();
                    if abort {
                        ctx.abort();
                    }
                    std::future::pending::<()>().await;
                    drop(guard);
                });
            })
            .await;
            socket.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
            assert!(rx.recv().await.unwrap().is_none());
            drop(socket);
            let dropped = rx.recv().await.unwrap().unwrap();
            if !abort {
                server.abort();
            }
            assert!(dropped.await.is_err());
            server.abort();
        })
        .await
        .unwrap();
    }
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
        let mut body = client.send_request(Request::get("/").header("host", "localhost").body(Empty::<Bytes>::new()).unwrap()).await.unwrap().into_body();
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
async fn websocket_peer_close_replies_and_allows_cleanup_without_receive() {
    use asp_dot_rust::http_context::WebSocketMessage as Message;
    use futures_util::{SinkExt, StreamExt};

    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start(|app| {
            app.use_web_sockets();
            app.map("/ws", async move |ctx| {
                let _ws = ctx.web_sockets().accept_web_socket_async().await.unwrap();
                let (done, finished) = oneshot::channel();
                tx.send((ctx.request_aborted.clone(), finished)).unwrap();
                ctx.request_aborted.cancelled().await;
                tokio::task::yield_now().await;
                done.send(()).unwrap();
            });
        })
        .await;
        let (mut ws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{port}/ws"), socket).await.unwrap();
        let (token, finished) = rx.recv().await.unwrap();
        assert!(!token.is_cancelled());
        // Fill the incoming queue. Close must not wait for the handler to drain it.
        ws.send(Message::text("queued")).await.unwrap();
        ws.close(None).await.unwrap();
        assert_eq!(ws.next().await.unwrap().unwrap(), Message::Close(None));
        token.cancelled().await;
        finished.await.unwrap();
        server.abort();
    })
    .await
    .unwrap();
}

#[cfg(feature = "websocket")]
#[tokio::test]
async fn websocket_server_close_acknowledgement_completes_close_async() {
    use asp_dot_rust::configuration::WebSocketOptions;
    use futures_util::{SinkExt, StreamExt};

    timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (server, socket, port) = start(|app| {
            // A missing acknowledgement must fail the test before close_async can time out.
            app.use_web_sockets_with_options(WebSocketOptions {
                close_timeout: Duration::from_secs(30),
                ..Default::default()
            });
            app.map("/ws", async move |ctx| {
                let mut ws = ctx.web_sockets().accept_web_socket_async().await.unwrap();
                ws.close_async(None).await.unwrap();
                tx.send(ctx.request_aborted.is_cancelled()).unwrap();
            });
        })
        .await;
        let (mut ws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{port}/ws"), socket).await.unwrap();
        assert!(ws.next().await.unwrap().unwrap().is_close());
        ws.flush().await.unwrap();
        assert_eq!(rx.recv().await, Some(false));
        server.abort();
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
