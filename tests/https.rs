//! The HTTPS listener. The certificate and its key are only for these tests.
#![cfg(feature = "https")]
mod ports;

use asp_dot_rust::{ApplicationBuilder, dependency_injection::Serv, hosted_service::ApplicationLifetime};
use http::uri::Scheme;
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, ServerName, pem::PemObject},
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    task::JoinHandle,
    time::timeout,
};
use tokio_rustls::TlsConnector;

const CERTIFICATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/localhost_cert.pem");
const KEY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/localhost_key.pem");

struct Server {
    http: u16,
    https: u16,
    lifetime: Serv<ApplicationLifetime>,
    run: JoinHandle<()>,
}

/// Answers with the scheme of the request. A forwarded scheme is trusted.
async fn start() -> Server {
    let (http, https) = (ports::free_port(), ports::free_port());
    let mut builder = ApplicationBuilder::new("https");
    builder.with_loopback_ip().with_http_port(http).with_https_port(https, CERTIFICATE, KEY);
    let mut app = builder.build();
    app.Use(async |ctx, next| {
        if let Some(scheme) = ctx.request.headers.get("X-Forwarded-Proto").and_then(|value| Scheme::try_from(value.as_bytes()).ok()) {
            ctx.request.scheme = scheme;
        }
        next(ctx).await
    });
    app.map("/", async |ctx| {
        let scheme = ctx.request.scheme.to_string();
        ctx.response.write_async(scheme).await.unwrap();
    });
    let lifetime = app.service_provider.get_required_service::<ApplicationLifetime>().await;
    let run = tokio::spawn(app.run());
    for port in [http, https] {
        while TcpStream::connect(("127.0.0.1", port)).await.is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    Server { http, https, lifetime, run }
}

async fn get(mut socket: impl AsyncRead + AsyncWrite + Unpin, target: &str, headers: &str) -> String {
    let request = format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{headers}\r\n");
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    timeout(Duration::from_secs(10), socket.read_to_string(&mut response)).await.unwrap().unwrap();
    response.split_once("\r\n\r\n").unwrap().1.lines().nth(1).unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_has_the_scheme_of_its_listener() {
    let server = start().await;
    let plain = async || TcpStream::connect(("127.0.0.1", server.http)).await.unwrap();
    assert_eq!(get(plain().await, "/", "").await, "http");
    // A client cannot claim another scheme, unless middleware trusts it.
    assert_eq!(get(plain().await, "https://localhost/", "").await, "http");
    assert_eq!(get(plain().await, "/", "X-Forwarded-Proto: https\r\n").await, "https");

    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_file(CERTIFICATE).unwrap()).unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let socket = TcpStream::connect(("127.0.0.1", server.https)).await.unwrap();
    let encrypted = TlsConnector::from(Arc::new(config)).connect(ServerName::try_from("localhost").unwrap(), socket).await.unwrap();
    assert_eq!(get(encrypted, "/", "").await, "https");
    server.run.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unfinished_handshake_does_not_hold_up_the_shutdown() {
    let server = start().await;
    let mut silent = TcpStream::connect(("127.0.0.1", server.https)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    server.lifetime.stop();
    timeout(Duration::from_secs(5), server.run).await.expect("run() did not return").unwrap();
    // The connection is closed or reset.
    assert_eq!(silent.read(&mut [0]).await.unwrap_or(0), 0);
}
