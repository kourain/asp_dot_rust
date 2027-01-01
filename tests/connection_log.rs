//! Clients that connect without sending a request, like health checks, do not fill the log with errors.
mod ports;

use asp_dot_rust::{
    ApplicationBuilder,
    configuration::HyperConfig,
    logging::{LOGGER, LogCommand, LogInfo, LogLevel, LogReceiver},
};
use std::time::Duration;
use tokio::{io::AsyncWriteExt, net::TcpStream, time::timeout};

async fn connect(port: u16) -> TcpStream {
    loop {
        if let Ok(socket) = TcpStream::connect(("127.0.0.1", port)).await {
            return socket;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The next log about the connection of `client`.
async fn log_of(logs: &mut LogReceiver, client: std::net::SocketAddr) -> LogInfo {
    timeout(Duration::from_secs(5), async {
        loop {
            if let LogCommand::Log(log) = logs.recv().await.unwrap()
                && log.message.contains(&client.to_string())
            {
                return log;
            }
        }
    })
    .await
    .expect("no log about the connection")
}

#[tokio::test]
async fn silent_and_closed_connections_are_logged_at_debug() {
    let mut logs = LOGGER::spawn_log_receiver();
    let port = ports::free_port();
    let mut builder = ApplicationBuilder::new("connection-log");
    builder.with_loopback_ip().with_http_port(port);
    builder.configuration.insert::<HyperConfig>(|cfg| cfg.header_read_timeout = 1);
    let server = tokio::spawn(builder.build().run());

    let silent = connect(port).await;
    let log = log_of(&mut logs, silent.local_addr().unwrap()).await;
    assert!(log.level == LogLevel::Debug && log.message.contains("read header from client timeout"), "{}", log.message);

    let mut partial = connect(port).await;
    let client = partial.local_addr().unwrap();
    partial.write_all(b"GET / HTTP/1.1\r\n").await.unwrap();
    drop(partial);
    let log = log_of(&mut logs, client).await;
    assert_eq!(log.level, LogLevel::Debug, "{}", log.message);
    server.abort();
}

#[cfg(feature = "https")]
#[tokio::test]
async fn only_a_disconnect_during_the_tls_handshake_is_logged_at_debug() {
    let mut logs = LOGGER::spawn_log_receiver();
    let port = ports::free_port();
    let mut builder = ApplicationBuilder::new("tls-connection-log");
    builder
        .with_loopback_ip()
        .with_https_port(port, "tests/fixtures/localhost_cert.pem", "tests/fixtures/localhost_key.pem");
    let server = tokio::spawn(builder.build().run());

    let closed = connect(port).await;
    let client = closed.local_addr().unwrap();
    drop(closed);
    let log = log_of(&mut logs, client).await;
    assert_eq!(log.level, LogLevel::Debug, "{}", log.message);

    let mut plain = connect(port).await;
    plain.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    let log = log_of(&mut logs, plain.local_addr().unwrap()).await;
    assert_eq!(log.level, LogLevel::Warn, "{}", log.message);
    server.abort();
}
