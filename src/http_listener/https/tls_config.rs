use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use std::{
    fs::File,
    io::{Error, ErrorKind},
    path::Path,
    sync::Arc,
};

/// Build a `rustls::ServerConfig` from a PEM-encoded certificate chain file
/// and a PEM-encoded private key file.
///
/// This is called once at application build time (not per-connection), so the
/// (small) cost of reading and parsing the files from disk is paid only once.
pub(crate) fn build_tls_server_config(cert_path: &Path, key_path: &Path) -> Result<Arc<ServerConfig>, Error> {
    let cert_file = File::open(cert_path).map_err(|e| Error::new(e.kind(), format!("Failed to read certificate file '{}': {}", cert_path.display(), e)))?;
    let key_file = File::open(key_path).map_err(|e| Error::new(e.kind(), format!("Failed to read private key file '{}': {}", key_path.display(), e)))?;

    let cert_chain = CertificateDer::pem_reader_iter(cert_file)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| Error::new(ErrorKind::InvalidData, format!("Failed to parse TLS certificate in '{}': {}", cert_path.display(), e)))?;

    if cert_chain.is_empty() {
        return Err(Error::new(ErrorKind::InvalidData, format!("No certificates found in file '{}'", cert_path.display())));
    }

    let key = PrivateKeyDer::pem_reader_iter(key_file)
        .next()
        .transpose()
        .map_err(|e| Error::new(ErrorKind::InvalidData, format!("Failed to parse TLS private key in '{}': {}", key_path.display(), e)))?
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, format!("No private key found in file '{}'", key_path.display())))?;

    let mut config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(Error::other)?
        .with_no_client_auth()
        .with_single_cert(cert_chain, key)
        .map_err(|e| Error::new(ErrorKind::InvalidData, format!("Invalid TLS certificate/key pair: {}", e)))?;
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];

    Ok(Arc::new(config))
}
