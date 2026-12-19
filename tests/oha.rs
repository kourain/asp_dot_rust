//! Run with cargo test --release --test oha -- --ignored --nocapture
mod controllers;

use asp_dot_rust::{ApplicationBuilder, logging::LOGGER};
use http::Version;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::Command,
    time::{sleep, timeout},
};

const REQUESTS: usize = 1_000_000;
static HTTP1: AtomicUsize = AtomicUsize::new(0);
static HTTP2: AtomicUsize = AtomicUsize::new(0);

#[tokio::test(flavor = "multi_thread", worker_threads = 20)]
#[ignore = "requires oha and exclusive use of 127.0.0.1:8080"]
async fn home_controller_under_load() {
    LOGGER::disable();
    let mut builder = ApplicationBuilder::new("Oha");
    builder.with_loopback_ip().with_http_port(8080).add_controllers();
    let mut app = builder.build();
    app.Use(async |ctx, next| {
        let id = *ctx.request.request_id;
        next(ctx).await.unwrap();
        assert_eq!(*ctx.request.request_id, id);
        assert_eq!(ctx.response.status_code, http::StatusCode::OK);
        assert_eq!(ctx.response.body, b"<html><body><h1>Hello, World!</h1></body></html>");
        let version = ctx.request.http_version;
        let counter = match version {
            Version::HTTP_11 => &HTTP1,
            Version::HTTP_2 => &HTTP2,
            _ => panic!("unexpected HTTP version {version:?}"),
        };
        let completed = counter.fetch_add(1, Ordering::Relaxed) + 1;
        if completed.is_multiple_of(1_000_000) {
            println!("{version:?} {completed}/{REQUESTS}");
        }
    });
    let server = tokio::spawn(app.run());

    // Verify the listener belongs to this test before starting the load generator.
    timeout(Duration::from_secs(10), async {
        loop {
            assert!(!server.is_finished(), "server stopped before the load test");
            if let Ok(mut probe) = TcpStream::connect(("127.0.0.1", 8080)).await {
                probe.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nConnection: close\r\n\r\n").await.unwrap();
                let mut response = Vec::new();
                probe.read_to_end(&mut response).await.unwrap();
                assert!(response.starts_with(b"HTTP/1.1 200 "));
                assert_eq!(HTTP1.swap(0, Ordering::Relaxed), 1, "port 8080 belongs to another server");
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("test server did not become ready");

    run_oha("1.1").await;
    assert_eq!(HTTP1.load(Ordering::Relaxed), REQUESTS);
    assert_eq!(HTTP2.load(Ordering::Relaxed), 0);
    run_oha("2").await;
    assert_eq!(HTTP1.load(Ordering::Relaxed), REQUESTS);
    assert_eq!(HTTP2.load(Ordering::Relaxed), REQUESTS);
    server.abort();
    let _ = server.await;
}

async fn run_oha(version: &str) {
    // Keep the same 500 connections and one outstanding request per connection.
    println!("Running HTTP/{version} with 500 connections");
    let output = timeout(
        Duration::from_secs(1800),
        Command::new("oha")
            .args(["-n", &REQUESTS.to_string(), "-c", "500", "--http-version", version, "http://127.0.0.1:8080"])
            .env("NO_COLOR", "true")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .expect("oha timed out")
    .expect("failed to run oha from PATH");
    let report = String::from_utf8_lossy(&output.stdout);
    println!("HTTP/{version}\n{report}");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(report.contains(&format!("[200] {REQUESTS} responses")), "expected all {REQUESTS} HTTP 200 responses");
}
