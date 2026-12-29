//! The application stops in order: listeners, running requests, background services.
mod ports;

use asp_dot_rust::{
    Application, ApplicationBuilder,
    configuration::{HostBuilder, HyperConfig},
    dependency_injection::{DependencyInjectableService, Serv},
    hosted_service::{ApplicationLifetime, BackGroundService, CancellationToken},
    macros::DependencyInjectableService,
};
use http_body_util::{BodyExt, Empty};
use hyper::{Request, body::Bytes, client::conn::http2};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::{
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Semaphore,
    task::JoinHandle,
    time::{sleep, timeout},
};

const LIMIT: Duration = Duration::from_secs(10);

/// What happened, in order.
#[derive(Default, Clone)]
struct Events(Arc<Mutex<Vec<&'static str>>>);

impl Events {
    fn push(&self, event: &'static str) {
        self.0.lock().unwrap().push(event);
    }

    fn all(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().clone()
    }
}

/// Gets the lifetime like a constructor.
#[derive(DependencyInjectableService)]
struct Probe {
    lifetime: Serv<ApplicationLifetime>,
}

struct App {
    port: u16,
    lifetime: Serv<ApplicationLifetime>,
    run: JoinHandle<()>,
}

impl App {
    async fn start(configure: impl FnOnce(&mut ApplicationBuilder), setup: impl FnOnce(&mut Application)) -> (Self, TcpStream) {
        let port = ports::free_port();
        let mut builder = ApplicationBuilder::new("graceful-shutdown");
        builder.with_loopback_ip().with_http_port(port);
        configure(&mut builder);
        let mut app = builder.build();
        setup(&mut app);
        let Probe { lifetime } = Probe::inject(&app.service_provider).await;
        let run = tokio::spawn(app.run());
        let socket = loop {
            match TcpStream::connect(("127.0.0.1", port)).await {
                Ok(socket) => break socket,
                Err(_) => sleep(Duration::from_millis(10)).await,
            }
        };
        (Self { port, lifetime, run }, socket)
    }

    async fn stopped(self) {
        timeout(LIMIT, self.run).await.expect("run() did not return").unwrap();
    }
}

async fn send(socket: &mut TcpStream, path: &str) {
    socket.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes()).await.unwrap();
}

/// Reads until the server closes the connection.
async fn read_to_close(socket: &mut TcpStream) -> String {
    let mut response = String::new();
    timeout(LIMIT, socket.read_to_string(&mut response)).await.expect("the connection stayed open").unwrap();
    response
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requests_finish_before_background_services_stop() {
    static EVENTS: std::sync::LazyLock<Events> = std::sync::LazyLock::new(Events::default);

    #[derive(DependencyInjectableService)]
    struct Worker;

    #[async_trait::async_trait]
    impl BackGroundService for Worker {
        async fn invoke_async(&mut self, stopping: CancellationToken) {
            stopping.cancelled().await;
            EVENTS.push("service told to stop");
            sleep(Duration::from_millis(50)).await;
            EVENTS.push("service finished");
        }
    }

    let (entered, release) = (Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0)));
    let (entered_by_request, released) = (entered.clone(), release.clone());
    let (app, mut idle) = App::start(
        |builder| _ = builder.add_hosted_service::<Worker>(),
        |app| {
            app.map("/quick", async |ctx| ctx.response.write_async("quick").await.unwrap());
            app.map("/slow", async move |ctx| {
                entered_by_request.add_permits(1);
                released.acquire().await.unwrap().forget();
                EVENTS.push("request finished");
                ctx.response.write_async("slow").await.unwrap();
            });
        },
    )
    .await;
    // One connection waits for its next request, one has sent nothing, one is running a request.
    send(&mut idle, "/quick").await;
    let mut quick = [0; 512];
    while !String::from_utf8_lossy(&quick).contains("0\r\n\r\n") {
        let end = quick.iter().position(|byte| *byte == 0).unwrap();
        assert!(idle.read(&mut quick[end..]).await.unwrap() > 0);
    }
    let mut silent = TcpStream::connect(("127.0.0.1", app.port)).await.unwrap();
    let mut busy = TcpStream::connect(("127.0.0.1", app.port)).await.unwrap();
    send(&mut busy, "/slow").await;
    entered.acquire().await.unwrap().forget();

    app.lifetime.stop();
    assert_eq!(read_to_close(&mut idle).await, "");
    assert_eq!(read_to_close(&mut silent).await, "");
    assert!(timeout(LIMIT, TcpStream::connect(("127.0.0.1", app.port))).await.is_ok_and(|socket| socket.is_err()), "the port still accepts connections");
    assert!(!app.run.is_finished());
    assert!(EVENTS.all().is_empty(), "{:?}", EVENTS.all());

    release.add_permits(1);
    let response = read_to_close(&mut busy).await;
    assert!(response.starts_with("HTTP/1.1 200") && response.contains("slow"), "{response}");
    assert!(response.to_ascii_lowercase().contains("connection: close"), "{response}");
    app.stopped().await;
    assert_eq!(EVENTS.all(), ["request finished", "service told to stop", "service finished"]);
}

#[tokio::test]
async fn a_service_can_stop_the_application() {
    #[derive(DependencyInjectableService)]
    struct Stopper {
        lifetime: Serv<ApplicationLifetime>,
    }

    #[async_trait::async_trait]
    impl BackGroundService for Stopper {
        async fn invoke_async(&mut self, stopping: CancellationToken) {
            // A clone of the token cannot stop the application.
            self.lifetime.stopping().cancel();
            assert!(!self.lifetime.stopping().is_cancelled());
            self.lifetime.stop();
            stopping.cancelled().await;
        }
    }

    let mut builder = ApplicationBuilder::new("graceful-shutdown");
    builder.with_loopback_ip().with_http_port(ports::free_port());
    // These run the services of the framework, which must not wait for the shutdown timeout.
    let file = std::env::temp_dir().join("asp-shutdown.toml");
    builder.configuration.add_toml_file(file, true);
    builder.add_memory_cache().add_hosted_service::<Stopper>();
    timeout(LIMIT, builder.build().run()).await.expect("run() did not return");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_shutdown_timeout_ends_requests_and_services_that_go_on() {
    #[derive(DependencyInjectableService)]
    struct Stubborn;

    #[async_trait::async_trait]
    impl BackGroundService for Stubborn {
        async fn invoke_async(&mut self, _: CancellationToken) {
            std::future::pending().await
        }
    }

    let (requests, mut running) = tokio::sync::mpsc::unbounded_channel();
    let (app, mut socket) = App::start(
        |builder| {
            builder.configuration.update::<HostBuilder>(|host| host.shutdown_timeout = Duration::from_millis(300));
            builder.add_hosted_service::<Stubborn>();
        },
        |app| {
            app.map("/endless", async move |ctx| {
                ctx.response.write_async("first").await.unwrap();
                let (_dropped_with_the_request, dropped) = tokio::sync::oneshot::channel::<()>();
                requests.send((ctx.request_aborted.clone(), dropped)).unwrap();
                std::future::pending::<()>().await;
            });
        },
    )
    .await;
    send(&mut socket, "/endless").await;
    let (token, mut dropped) = running.recv().await.unwrap();
    app.lifetime.stop();
    timeout(LIMIT, token.cancelled()).await.expect("the request was not told");
    sleep(Duration::from_millis(100)).await;
    assert!(dropped.try_recv() == Err(tokio::sync::oneshot::error::TryRecvError::Empty) && !app.run.is_finished());
    app.stopped().await;
    assert!(timeout(LIMIT, dropped).await.expect("the request was not dropped").is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_can_answer_after_its_token_is_cancelled() {
    let entered = Arc::new(Semaphore::new(0));
    let (streaming, buffered, aborting) = (entered.clone(), entered.clone(), entered.clone());
    let (app, mut stream) = App::start(
        |_| {},
        |app| {
            app.map("/stream", async move |ctx| {
                ctx.response.write_async("first,").await.unwrap();
                streaming.add_permits(1);
                ctx.request_aborted.cancelled().await;
                // The listener runs in between and must leave the request alone.
                sleep(Duration::from_millis(50)).await;
                ctx.response.write_async("last").await.unwrap();
            });
            app.map("/buffered", async move |ctx| {
                buffered.add_permits(1);
                ctx.request_aborted.cancelled().await;
                sleep(Duration::from_millis(50)).await;
                ctx.response.write_async("saved").await.unwrap();
            });
            app.map("/abort", async move |ctx| {
                aborting.add_permits(1);
                ctx.request_aborted.cancelled().await;
                ctx.abort();
                std::future::pending::<()>().await;
            });
        },
    )
    .await;
    let mut whole = TcpStream::connect(("127.0.0.1", app.port)).await.unwrap();
    let mut aborted = TcpStream::connect(("127.0.0.1", app.port)).await.unwrap();
    send(&mut stream, "/stream").await;
    send(&mut whole, "/buffered").await;
    send(&mut aborted, "/abort").await;
    entered.acquire_many(3).await.unwrap().forget();
    app.lifetime.stop();

    let response = read_to_close(&mut stream).await;
    assert!(response.contains("first,") && response.contains("last") && response.ends_with("0\r\n\r\n"), "{response}");
    let response = read_to_close(&mut whole).await;
    assert!(response.starts_with("HTTP/1.1 200") && response.contains("saved"), "{response}");
    assert_eq!(read_to_close(&mut aborted).await, "");
    app.stopped().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_that_leaves_during_the_shutdown_ends_its_request() {
    let (tokens, mut running) = tokio::sync::mpsc::unbounded_channel();
    let (app, mut socket) = App::start(
        |builder| _ = builder.configuration.update::<HyperConfig>(|config| config.disconnect_timeout = 0),
        |app| {
            app.map("/", async move |ctx| {
                tokens.send(ctx.request_aborted.clone()).unwrap();
                std::future::pending::<()>().await;
            });
        },
    )
    .await;
    send(&mut socket, "/").await;
    let token = running.recv().await.unwrap();
    app.lifetime.stop();
    timeout(LIMIT, token.cancelled()).await.unwrap();
    assert!(!app.run.is_finished());
    drop(socket);
    app.stopped().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn http2_streams_finish_and_new_ones_are_refused() {
    let release = Arc::new(Semaphore::new(0));
    let released = release.clone();
    let (app, socket) = App::start(
        |_| {},
        |app| {
            app.map("/", async move |ctx| {
                ctx.response.write_async("first").await.unwrap();
                released.acquire().await.unwrap().forget();
                ctx.response.write_async("last").await.unwrap();
            });
        },
    )
    .await;
    let (mut client, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(socket)).await.unwrap();
    let connection = tokio::spawn(connection);
    let request = || Request::get(format!("http://127.0.0.1:{}/", app.port)).body(Empty::<Bytes>::new()).unwrap();
    let response = client.send_request(request()).await.unwrap();
    app.lifetime.stop();
    // A GOAWAY frame tells the client to open no more streams.
    sleep(Duration::from_millis(200)).await;
    let refused = timeout(LIMIT, client.send_request(request())).await.expect("the second stream was accepted");
    assert!(refused.is_err());
    release.add_permits(1);
    assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "firstlast");
    app.stopped().await;
    timeout(LIMIT, connection).await.expect("the connection stayed open").unwrap().unwrap();
}

#[cfg(feature = "websocket")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_web_socket_can_say_goodbye() {
    use asp_dot_rust::http_context::WebSocketMessage as Message;
    use futures_util::StreamExt;

    let (app, socket) = App::start(
        |_| {},
        |app| {
            app.use_web_sockets();
            app.map("/ws", async |ctx| {
                let stopping = ctx.request_aborted.clone();
                let mut ws = ctx.web_sockets().accept_web_socket_async().await.unwrap();
                ws.send_async(Message::text("ready")).await.unwrap();
                stopping.cancelled().await;
                sleep(Duration::from_millis(100)).await;
                ws.send_async(Message::text("goodbye")).await.unwrap();
                ws.close_async(None).await.unwrap();
            });
        },
    )
    .await;
    let (mut ws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{}/ws", app.port), socket).await.unwrap();
    assert_eq!(ws.next().await.unwrap().unwrap(), Message::text("ready"));
    app.lifetime.stop();
    assert_eq!(timeout(LIMIT, ws.next()).await.unwrap().unwrap().unwrap(), Message::text("goodbye"));
    assert!(timeout(LIMIT, ws.next()).await.unwrap().unwrap().unwrap().is_close());
    app.stopped().await;
}

const CHILD: &str = "ASP_SHUTDOWN_CHILD";

/// The process that the tests below send signals to.
#[tokio::test]
async fn signalled_process() {
    let Ok(port) = std::env::var(CHILD) else { return };
    let mut builder = ApplicationBuilder::new("graceful-shutdown");
    builder.with_loopback_ip().with_http_port(port.parse().unwrap());
    let mut app = builder.build();
    app.map("/endless", async |ctx| {
        ctx.response.write_async("first").await.unwrap();
        std::future::pending::<()>().await;
    });
    app.run().await;
    println!("<run returned>");
}

fn start_signalled_process() -> (Child, u16) {
    let port = ports::free_port();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "signalled_process", "--nocapture"]).env(CHILD, port.to_string()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x200); // CREATE_NEW_PROCESS_GROUP
    let mut child = command.spawn().unwrap();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(child.try_wait().unwrap().is_none(), "the application did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    (child, port)
}

fn assert_stopped_in_order(child: Child) {
    let output = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{:?}: {text}{}", output.status, String::from_utf8_lossy(&output.stderr));
    // Without a handler, the signal ends the process before `run` returns.
    assert!(text.contains("<run returned>"), "{text}");
}

/// Returns `false` when this system cannot send a signal to a process.
#[cfg(unix)]
fn signal(child: &mut Child) -> bool {
    assert!(Command::new("kill").args(["-TERM", &child.id().to_string()]).status().unwrap().success());
    true
}

/// Sends Ctrl+Break, which can be sent to one process group, but only from a console.
#[cfg(windows)]
fn signal(child: &mut Child) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GenerateConsoleCtrlEvent(event: u32, process_group: u32) -> i32;
    }
    if unsafe { GenerateConsoleCtrlEvent(1, child.id()) } != 0 {
        return true;
    }
    child.kill().unwrap();
    child.wait().unwrap();
    eprintln!("skipped: there is no console to send Ctrl+Break");
    false
}

#[cfg(any(unix, windows))]
#[test]
fn a_signal_stops_the_process_in_order() {
    let (mut child, _) = start_signalled_process();
    if signal(&mut child) {
        assert_stopped_in_order(child);
    }
}

#[cfg(any(unix, windows))]
#[test]
fn a_second_signal_does_not_wait_for_running_requests() {
    use std::io::{Read, Write};

    let (mut child, port) = start_signalled_process();
    let mut socket = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    socket.write_all(b"GET /endless HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    assert!(socket.read(&mut [0; 16]).unwrap() > 0);
    if !signal(&mut child) {
        return;
    }
    std::thread::sleep(Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none(), "the running request was dropped");
    let second = std::time::Instant::now();
    assert!(signal(&mut child));
    assert_stopped_in_order(child);
    assert!(second.elapsed() < LIMIT, "{:?}", second.elapsed());
}

#[cfg(feature = "https")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unfinished_handshake_does_not_hold_up_the_shutdown() {
    const CERTIFICATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/localhost_cert.pem");
    const KEY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/localhost_key.pem");
    let https = ports::free_port();
    let (app, _) = App::start(|builder| _ = builder.with_https_port(https, CERTIFICATE, KEY), |_| {}).await;
    let mut silent = loop {
        match TcpStream::connect(("127.0.0.1", https)).await {
            Ok(socket) => break socket,
            Err(_) => sleep(Duration::from_millis(10)).await,
        }
    };
    sleep(Duration::from_millis(100)).await;
    app.lifetime.stop();
    app.stopped().await;
    // The connection is closed or reset.
    assert_eq!(silent.read(&mut [0]).await.unwrap_or(0), 0);
}
