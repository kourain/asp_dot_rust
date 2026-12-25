# Command-line arguments

`ApplicationBuilder::new()` registers an empty `StartupArgsConfiguration`. To read the process arguments, call `with_args()` on that configuration before `build()`. It skips the executable name and parses the remaining arguments. You can read custom flags immediately. The builder applies the IP, port and environment flags during `build()`.

```rust
use asp_dot_rust::{ApplicationBuilder, configuration::StartupArgsConfiguration};

let mut builder = ApplicationBuilder::new("MyApp");
builder.configuration.update::<StartupArgsConfiguration>(|cli| cli.with_args());

let cli = builder.configuration.get::<StartupArgsConfiguration>().capture().unwrap();
let worker_threads = cli.get_parsed::<u32>("worker-threads").unwrap_or(4);
let app = builder.build();
```

## Recognized token forms

Parsing is a single left-to-right pass over the token list:

| Form | Example | Result |
| ---- | ------- | ------ |
| `--key=value` | `--http-port=8080` | `"http-port" -> "8080"` |
| `--key value` | `--http-port 8080` | `"http-port" -> "8080"` (consumes the next token, unless it also starts with `--`) |
| `--flag` (no value) | `--verbose` | `"verbose" -> "true"` (boolean flag) |
| anything without a `--` prefix | `serve` | ignored (treated as a positional argument) |

Additional parsing rules, verified against `tests/command_line_configuration.rs`:

- **Last occurrence wins.** `--http-port 8080 --http-port 9090` resolves to `"9090"`.
- **A boolean flag does not consume the next flag.** `--verbose --http-port 8080` yields `verbose = "true"` *and* `http-port = "8080"`, not `verbose = "--http-port"`.
- **Positional tokens (no `--` prefix) are dropped entirely** and do not count toward `len()`.
- A bare `--` with nothing after it (empty key) is ignored.

## Framework-recognized flags

During `build()` the builder reads these keys from the registered configuration.

| Flag | Applied via | Behavior |
| ---- | ----------- | -------- |
| `--ip <addr>` | `with_ip` | Parses one or more `std::net::IpAddr` values separated by `;` or `,`, such as `--ip "0.0.0.0;::"`. An invalid address panics during `build()`. Ignored when code already set an address with `with_ip`, `with_loopback_ip` or `with_any_ip`. Overrides `ASP_RS_IP` and `ASP_DOT_RUST_IP`. |
| `--http-port <port>` | `with_http_port` | Sets one or more ports separated by `;` or `,`, such as `--http-port 8080,8081`. The flag is ignored if any entry does not parse as `u16`. Ignored when code already called `with_http_port`. Overrides `ASP_RS_HTTP_PORT` and `ASP_DOT_RUST_HTTP_PORT`. |
| `--https-port <port>` | `with_https_port` | Enables HTTPS when both TLS file paths are provided. Accepts a list like `--http-port`; all ports share the certificate. Ignored, like the two TLS flags, when code already called `with_https_port`. Overrides `ASP_RS_HTTPS_PORT` and `ASP_DOT_RUST_HTTPS_PORT`. |
| `--tls-cert <path>` | `with_https_port` | Path to the PEM certificate chain, with the leaf certificate first. Overrides `ASP_RS_TLS_CERT` and `ASP_DOT_RUST_TLS_CERT`. |
| `--tls-key <path>` | `with_https_port` | Path to the PEM private key. Overrides `ASP_RS_TLS_KEY` and `ASP_DOT_RUST_TLS_KEY`. |
| `--environment <name>` | `with_environment` | Selects `Development`, `Staging` or `Production`, ignoring case. `--env` is an alias; `--environment` wins when both are given. Overrides `ASP_RS_ENVIRONMENT` and `ASP_DOT_RUST_ENVIRONMENT`; `with_environment` in code overrides the flag. `builder.environment()` reports it before `build()`. An invalid or missing value panics. |

The three TLS flags require the `https` or `full` Cargo feature. For a valid `--https-port`, a missing certificate or key path logs a warning and skips that listener. A malformed or unreadable certificate or key causes a panic during `build()`. See [HTTPS and TLS](./hyper_server.md#https--tls). The port and TLS settings can also come from [environment variables](./appsettings.md#web-application-configuration).

## Arguments for configuration entries

An argument with a dotted key sets one value of an entry that `configure::<T>(key)` binds. It replaces the value of a TOML file, and `update::<T>()` in code replaces the argument. [Configuration sources](./appsettings.md#configuration-sources)

```bash
my_app --mail.smtp.port 587 --mail.smtp.tls --hyper_server.max_concurrent_requests=100
```

The names are case-sensitive, like the keys in the TOML file.

Other flags such as `--verbose` and `--worker-threads 4` are available to your code. See [Environment](./appsettings.md#environment) for how `--environment` combines with the environment variables.

## Reading flags in an injectable service

```rust
use asp_dot_rust::{
    configuration::StartupArgsConfiguration,
    dependency_injection::CfgRequire,
    macros::inject,
};

pub struct WorkerService {
    thread_count: u32,
}

#[inject]
impl WorkerService {
    pub fn new(cli: CfgRequire<StartupArgsConfiguration>) -> Self {
        Self { thread_count: cli.get_parsed("worker-threads").unwrap_or(4) }
    }
}
```

## Parsing an arbitrary argument list directly

`parse()` replaces the values in the existing configuration and returns `&mut Self`. Keep the configuration in a variable to use it after parsing.

```rust
use asp_dot_rust::configuration::StartupArgsConfiguration;

let mut cli = StartupArgsConfiguration::default();
cli.parse(["--http-port", "8080", "--verbose"]);

assert_eq!(cli.get("http-port"), Some("8080"));
assert_eq!(cli.get("verbose"), Some("true"));
```

## Known limitations

- **No short/combined flags.** Only the long `--flag` form is recognized;
  there is no `-v`, and boolean flags cannot be combined (`-abc`).
- **No arrays / repeated values.** A repeated `--key` does not accumulate
  into a list — only the last occurrence is kept.
- **No validation of unknown flags.** Any `--something` not recognized by
  the framework is stored but never flagged as invalid or unused — typos in
  flag names fail silently.
- An invalid `ip` value panics when `build()` applies the configuration.

## API summary

| Method | On | Description |
| ------ | -- | ----------- |
| `with_args()` | `StartupArgsConfiguration` | Replace the current values with parsed process arguments. |
| `parse(args)` | `StartupArgsConfiguration` | Replace the current values with those from an iterator and return a mutable reference to the configuration. |
| `get(key)` | `StartupArgsConfiguration` | Returns the raw `&str` value for `key`, or `None` if not present. |
| `get_parsed::<T>(key)` | `StartupArgsConfiguration` | Returns the value for `key` parsed as `T: FromStr`, or `None` if missing or unparsable. |
| `contains(key)` | `StartupArgsConfiguration` | Returns whether `key` was present on the command line. |
| `len()` | `StartupArgsConfiguration` | Number of distinct keys parsed. |
| `is_empty()` | `StartupArgsConfiguration` | Whether no flags were parsed at all. |
