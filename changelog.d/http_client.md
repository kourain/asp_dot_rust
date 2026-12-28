<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `HttpClientFactory` creates clients for requests to other servers, like `IHttpClientFactory` in ASP.NET Core. Register a client with `builder.add_named_http_client("github", ..)` or in the TOML section `[http_clients.github]`, and get it with `create_client("github")`. It needs the new `http_client` feature. [HTTP client](../docs/http_client.md)
