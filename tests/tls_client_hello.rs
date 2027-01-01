#![cfg(feature = "https")]
mod ports;

use asp_dot_rust::ApplicationBuilder;
use rustls::{
    ClientConfig, RootCertStore,
    crypto::aws_lc_rs::{cipher_suite, default_provider, kx_group},
    pki_types::{CertificateDer, ServerName, pem::PemObject},
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};

const CERTIFICATE: &str = "tests/fixtures/localhost_cert.pem";

async fn connect(port: u16) -> TcpStream {
    loop {
        if let Ok(socket) = TcpStream::connect(("127.0.0.1", port)).await {
            return socket;
        }
        sleep(Duration::from_millis(10)).await;
    }
}

async fn get(mut stream: impl AsyncRead + AsyncWrite + Unpin) -> String {
    stream.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8(response).unwrap()
}

#[tokio::test]
async fn the_request_exposes_the_client_hello_of_its_connection() {
    timeout(Duration::from_secs(10), async {
        let (http, https) = (ports::free_port(), ports::free_port());
        let mut builder = ApplicationBuilder::new("tls-client-hello");
        builder.with_loopback_ip().with_http_port(http).with_https_port(https, CERTIFICATE, "tests/fixtures/localhost_key.pem");
        let mut app = builder.build();
        app.Use(async |ctx, _| {
            let text = match ctx.request.tls_client_hello() {
                Some(hello) => format!("[{:?} {}]", hello.server_name, hello.fingerprint()),
                None => "[none]".to_owned(),
            };
            ctx.response.write_async(text).await.unwrap();
        });
        let server = tokio::spawn(app.run());

        let mut provider = default_provider();
        provider.cipher_suites = vec![cipher_suite::TLS13_AES_256_GCM_SHA384, cipher_suite::TLS13_AES_128_GCM_SHA256];
        provider.kx_groups = vec![kx_group::SECP256R1, kx_group::X25519];
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from_pem_file(CERTIFICATE).unwrap()).unwrap();
        let mut config = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));

        let mut responses = Vec::new();
        // The second connection resumes the session of the first one.
        for _ in 0..2 {
            let stream = connector.connect(ServerName::try_from("localhost").unwrap(), connect(https).await).await.unwrap();
            let response = get(stream).await;
            let start = response.find('[').unwrap();
            responses.push(response[start..=response.rfind(']').unwrap()].to_owned());
        }
        assert_eq!(responses[0], responses[1]);
        assert!(responses[0].starts_with("[Some(\"localhost\") 4866-4865"), "{}", responses[0]);
        assert!(responses[0].contains(",23-29,") && responses[0].ends_with(",http/1.1]"), "{}", responses[0]);

        assert!(get(connect(http).await).await.contains("[none]"));
        server.abort();
    })
    .await
    .unwrap();
}
