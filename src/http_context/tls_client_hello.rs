/// What the client offered at the start of the TLS handshake.
///
/// The numbers are the IANA code points, in the order the client sent them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TlsClientHello {
    /// The host name the client asked for (SNI).
    pub server_name: Option<String>,
    pub cipher_suites: Vec<u16>,
    pub named_groups: Vec<u16>,
    pub signature_schemes: Vec<u16>,
    /// The application protocols (ALPN), such as `h2`.
    pub alpn_protocols: Vec<Vec<u8>>,
}

impl TlsClientHello {
    #[cfg(feature = "https")]
    pub(crate) fn new(hello: &rustls::server::ClientHello<'_>) -> Self {
        Self {
            server_name: hello.server_name().map(str::to_owned),
            cipher_suites: hello.cipher_suites().iter().map(|suite| u16::from(*suite)).collect(),
            named_groups: hello.named_groups().unwrap_or_default().iter().map(|group| u16::from(*group)).collect(),
            signature_schemes: hello.signature_schemes().iter().map(|scheme| u16::from(*scheme)).collect(),
            alpn_protocols: hello.alpn().into_iter().flatten().map(<[u8]>::to_vec).collect(),
        }
    }

    /// A text that is the same for every connection of the same TLS client:
    /// `cipher_suites,named_groups,signature_schemes,alpn_protocols`, with `-` between the values of a list.
    ///
    /// It leaves out the server name and the random GREASE values that browsers add.
    /// It is not a JA3 or JA4 fingerprint: those also need the list of extensions, which rustls does not provide.
    /// A client can imitate another one, so do not use it to authenticate.
    pub fn fingerprint(&self) -> String {
        let join = |values: &[u16]| values.iter().filter(|value| !is_grease(**value)).map(u16::to_string).collect::<Vec<_>>().join("-");
        let alpn = self.alpn_protocols.iter().map(|protocol| protocol.escape_ascii().to_string()).collect::<Vec<_>>().join("-");
        format!("{},{},{},{alpn}", join(&self.cipher_suites), join(&self.named_groups), join(&self.signature_schemes))
    }
}

/// RFC 8701: 0x0A0A, 0x1A1A, .. 0xFAFA.
fn is_grease(value: u16) -> bool {
    let [high, low] = value.to_be_bytes();
    high == low && low & 0x0f == 0x0a
}
