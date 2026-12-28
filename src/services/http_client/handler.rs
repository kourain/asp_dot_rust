use super::{HttpClientOptions, HttpRequestError};
use http_body_util::Full;
use hyper::body::Bytes;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::{TokioExecutor, TokioTimer},
};
use rustls::{
    ClientConfig,
    pki_types::{CertificateDer, pem::PemObject},
};
use rustls_platform_verifier::Verifier;
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) type Connections = Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

/// The connections of the clients with one name.
#[derive(Default)]
pub(super) struct Handler(Mutex<State>);

#[derive(Default)]
struct State {
    tls: Option<ClientConfig>,
    current: Option<(Connections, Instant)>,
}

impl Handler {
    /// Returns the current connections, or new ones when the current ones are too old. Requests that still use
    /// the old ones finish on them.
    pub(super) fn connections(&self, options: &HttpClientOptions) -> Result<Connections, HttpRequestError> {
        let mut state = self.0.lock().unwrap();
        if let Some((connections, created)) = &state.current
            && (options.handler_lifetime == 0 || created.elapsed() < Duration::from_secs(options.handler_lifetime))
        {
            return Ok(connections.clone());
        }
        let tls = match &state.tls {
            Some(tls) => tls.clone(),
            None => state.tls.insert(tls_config(options.root_certificates.as_deref())?).clone(),
        };
        let mut tcp = HttpConnector::new();
        tcp.enforce_http(false);
        tcp.set_nodelay(true);
        let connector = HttpsConnectorBuilder::new().with_tls_config(tls).https_or_http().enable_all_versions().wrap_connector(tcp);
        let connections = Client::builder(TokioExecutor::new()).pool_timer(TokioTimer::new()).build(connector);
        state.current = Some((connections.clone(), Instant::now()));
        Ok(connections)
    }
}

/// Lets the operating system verify certificates.
fn tls_config(root_certificates: Option<&Path>) -> Result<ClientConfig, HttpRequestError> {
    let failed = |error: rustls::Error| HttpRequestError::InvalidOptions(format!("TLS is not available: {error}"));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = match root_certificates {
        None => Verifier::new(provider.clone()),
        Some(path) => {
            let unreadable = |reason: String| HttpRequestError::InvalidOptions(format!("cannot read root_certificates {}: {reason}", path.display()));
            let roots = CertificateDer::pem_file_iter(path).and_then(Iterator::collect::<Result<Vec<_>, _>>).map_err(|error| unreadable(error.to_string()))?;
            if roots.is_empty() {
                return Err(unreadable("it contains no certificate".to_owned()));
            }
            Verifier::new_with_extra_roots(roots, provider.clone())
        }
    };
    Ok(ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(failed)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier.map_err(failed)?))
        .with_no_client_auth())
}
