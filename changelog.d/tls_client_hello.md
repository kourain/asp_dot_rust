<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `ctx.request.tls_client_hello()` returns what the client offered in the TLS handshake: server name, cipher suites, named groups, signature schemes and ALPN. Its `fingerprint()` combines them into one text to recognize a kind of client, for example in a rate limit. It is not JA3 or JA4. [TLS fingerprint](../docs/hyper_server.md#tls-fingerprint)
