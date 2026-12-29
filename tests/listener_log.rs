//! The startup log names the addresses that the server listens on.
use asp_dot_rust::{
    ApplicationBuilder,
    logging::{LOGGER, LogCommand},
};
use std::{net::SocketAddr, time::Duration};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_startup_log_names_the_bound_address() {
    let mut logs = LOGGER::spawn_log_receiver();
    for ip in ["127.0.0.1", "::1", "0.0.0.0"] {
        if std::net::TcpListener::bind((ip, 0)).is_err() {
            eprintln!("skipped: this system has no {ip}");
            continue;
        }
        let mut builder = ApplicationBuilder::new("listener-log");
        builder.with_ip(ip).with_http_port(0);
        let server = tokio::spawn(builder.build().run());
        let address = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let LogCommand::Log(log) = logs.recv().await.unwrap()
                    && let Some(address) = log.message.strip_prefix("HTTP server listening on ")
                {
                    return address.parse::<SocketAddr>().unwrap_or_else(|_| panic!("{}", log.message));
                }
            }
        })
        .await
        .expect("no startup log");
        // Port 0 lets the system choose one.
        assert!(address.ip().to_string() == ip && address.port() != 0, "{address}");
        server.abort();
    }
}
