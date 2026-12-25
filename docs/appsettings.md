# App Settings (TOML Configuration)

`ApplicationBuilder::configuration` is a `ConfigurationServiceBuilder`. Use it to register TOML files, bind sections and insert typed values. Building the application transfers those entries to the `ConfigurationService` singleton, where services can read them and observe reloads.

## Web application configuration

`ApplicationBuilder::new()` registers `WebHostConfig` in `builder.configuration`. It holds the application name, run UUID, bind addresses and HTTP/HTTPS ports. The IP and port methods update this entry through `builder.configuration.update::<WebHostConfig>(...)`. After `build()`, inject `CfgRequire<WebHostConfig>` to read the effective settings, including the default bind address and port.

With no explicit addresses or ports, the server listens on `127.0.0.1:8080`. Call `builder.with_ip(...)` or `builder.with_http_port(...)` before `build()` to change the listener. An HTTPS-only configuration does not add a default HTTP port. See [server limits and TLS](./hyper_server.md) and [command-line arguments](./command_line_args.md).

`build()` also reads the listener settings from the command line and from environment variables. Each setting has the same priority as the [environment](#environment), highest first: code, the command-line flag, `ASP_RS_*`, then `ASP_DOT_RUST_*`. An address or port set in code replaces the command-line flag and the variables rather than adding to them.

| Setting | Code | Flag | Variables |
| ------- | ---- | ---- | --------- |
| Bind address | `with_ip`, `with_loopback_ip`, `with_any_ip` | `--ip` | `ASP_RS_IP`, `ASP_DOT_RUST_IP` |
| HTTP port | `with_http_port` | `--http-port` | `ASP_RS_HTTP_PORT`, `ASP_DOT_RUST_HTTP_PORT` |
| HTTPS port | `with_https_port` | `--https-port` | `ASP_RS_HTTPS_PORT`, `ASP_DOT_RUST_HTTPS_PORT` |
| TLS certificate | `with_https_port` | `--tls-cert` | `ASP_RS_TLS_CERT`, `ASP_DOT_RUST_TLS_CERT` |
| TLS private key | `with_https_port` | `--tls-key` | `ASP_RS_TLS_KEY`, `ASP_DOT_RUST_TLS_KEY` |

Without a call to `with_https_port`, the HTTPS port, certificate and key are resolved one by one. For example, `ASP_RS_TLS_CERT` and `ASP_RS_TLS_KEY` can supply the files while `--https-port 8443` supplies the port. The HTTPS settings require the `https` or `full` feature. An invalid address or port in a variable panics during `build()`. An HTTPS port without a certificate or key logs a warning and skips that listener.

The address and port flags and variables accept several values separated by `;` or `,`. Spaces and empty entries are ignored. The server listens on every combination of address and port, and all HTTPS ports share one certificate.

```bash
ASP_RS_IP="0.0.0.0;::" ASP_RS_HTTP_PORT="8080,8081" my_app
my_app --ip "127.0.0.1;::1" --http-port 8080
```

In a variable, an invalid entry or a list with no entries panics during `build()`. An invalid `--http-port` or `--https-port` list is ignored as a whole, as a single invalid port was before, so the variables apply. An invalid `--ip` entry panics.

## Environment

`ApplicationBuilder::new()` reads the `ASP_RS_ENVIRONMENT` and `ASP_DOT_RUST_ENVIRONMENT` variables once. When both are set, `ASP_RS_ENVIRONMENT` wins. As in ASP.NET Core, the default is `Production` when neither is set, so a server that forgets the variable never runs in Development mode. Valid values are `Development`, `Staging` and `Production`. Parsing ignores case and surrounding whitespace. An empty, unknown or non-Unicode value causes a panic during builder creation.

For local development, set the variable before starting the process. For example, in a POSIX shell, run `ASP_RS_ENVIRONMENT=Development cargo run`. In PowerShell, set `$env:ASP_RS_ENVIRONMENT = "Development"` before running `cargo run`.

Five sources select the environment, highest priority first:

1. `builder.with_environment(name)` in code. It parses the name the same way and panics on an invalid one. When it is set, the command-line flags are not read.
2. The `--environment <name>` command-line flag, once the process arguments are loaded with [`with_args()`](./command_line_args.md).
3. The `--env <name>` command-line flag.
4. `ASP_RS_ENVIRONMENT`.
5. `ASP_DOT_RUST_ENVIRONMENT`.

With none of them set, the environment is `Production`. For example, `cargo run -- --environment Development` overrides the variables, and `with_environment("Staging")` in code overrides both.

Use `builder.environment().is_development()` before building and `app.environment().is_development()` afterward. Both support `is_staging()` and `is_production()` too. The host enables [DI scope and build validation](./dependency_injection.md#scoped-dependencies-in-long-lived-services) by default in every environment.

`builder.environment()` already includes the command-line flag. Read it there rather than from `builder.configuration.get::<Environment>()`, which gets the flag only during `build()`. After `build()`, inject `CfgRequire<Environment>` into a service. To load a separate file for a specific environment, register it explicitly.

```rust
use asp_dot_rust::{ApplicationBuilder, configuration::Environment};

let mut builder = ApplicationBuilder::new("MyApp");
if builder.environment() == Environment::Production {
    builder.configuration.add_toml_file("appsettings.Production.toml", true);
}
```

### Reading your own variables

`Environment::get::<T>(suffix)` reads `ASP_RS_{suffix}`, falling back to `ASP_DOT_RUST_{suffix}`, trims it and parses it as `T`. It returns `None` when neither is set. `Environment::gets::<T>(suffix)` parses a list separated by `;` or `,` and returns an empty `Vec` when neither is set. Both panic on a value that does not parse, and `gets` also panics on a variable that is set but has no entries. The framework reads its own settings the same way.

```rust
use asp_dot_rust::configuration::Environment;

// ASP_RS_WORKER_COUNT=8
let workers: usize = Environment::get("WORKER_COUNT").unwrap_or(4);
// ASP_RS_ALLOWED_HOSTS="example.com; api.example.com"
let hosts: Vec<String> = Environment::gets("ALLOWED_HOSTS");
```

`Environment` is a static configuration entry. TOML reloads leave it unchanged. The built-in `hyper_server` binding reads only the default `appsettings.toml` unless you [change its file policy](./hyper_server.md#configure-the-listener).

## Configuration sources

An entry bound with `configure::<T>(key)` is made of four sources. Each one replaces the values of the sources above it, key by key:

| Order | Source | `port` in the entry `mail.smtp` |
| --- | --- | --- |
| 1 | Environment variables | `ASP_RS_MAIL__SMTP__PORT=25`, or `ASP_DOT_RUST_MAIL__SMTP__PORT=25` with a lower priority |
| 2 | TOML files | `port = 25` below `[mail.smtp]` |
| 3 | [Startup arguments](./command_line_args.md#arguments-for-configuration-entries) | `--mail.smtp.port 25` |
| 4 | Code | `builder.configuration.update::<SmtpConfiguration>(\|smtp\| smtp.port = 25)` |

> This differs from ASP.NET Core, where an environment variable replaces a value in `appsettings.json`. Here a TOML file replaces the variable. Leave a key out of the files when a variable supplies it, for example a password.

A dot in a key separates the levels of nested tables, as in a TOML header. `configure::<SmtpConfiguration>("mail.smtp")` binds the table `[mail.smtp]`, and another entry can bind the whole table `mail`.

```toml
[mail.smtp]
host = "smtp.example.com"
port = 587
```

```rust
#[derive(Clone, Default, serde::Deserialize)]
struct SmtpConfiguration {
    host: String,
    port: u16,
    // ASP_RS_MAIL__SMTP__PASSWORD
    password: String,
}

builder.configuration.configure::<SmtpConfiguration>("mail.smtp");
```

The names of variables follow these rules:

- Two underscores separate the levels. A single underscore belongs to a name, so `ASP_RS_HYPER_SERVER__MAX_HTTP2_REQUESTS_PER_SOCKET` sets `max_http2_requests_per_socket` in the entry `hyper_server`.
- A part in upper case means the same name in lower case. Write any other name exactly, such as `ASP_RS_CACHE__maxSize`.

The text of a variable or an argument becomes the type of its field. A `String` keeps the text, a number or `bool` is parsed, and a list is separated by `;` or `,`. Tables and lists of tables need a TOML file.

Variables and arguments are read once, by `build()`. A reload of a file combines the new content with the same variables, arguments and code. Entries made by `insert::<T>()` read none of these sources.

## Core concepts

| Concept | API | Purpose |
| ------- | --- | ------- |
| File | `add_toml_file(path, watch_file_change)` | Adds a TOML file. Nothing is read yet. `watch_file_change` tells if a change of the file reloads the configuration. |
| Entry | `configure::<T>(key)` | Binds the value at `key`, such as `mail` or `mail.smtp`, to `T`. The entry has no value until one of its [sources](#configuration-sources) supplies it. |
| Entry with a policy | `configure_entry::<T>(key, allow_file)` | Same as `configure`, `allow_file` tells which files may update the entry. |
| Static entry | `insert::<T>(\|cfg\| ...)` | Builds `T` from `T::default()` and the closure, no file changes it. |
| Load | `build()` | `ApplicationBuilder::build()` loads files synchronously in registration order. `Application::run()` later builds the middleware pipeline and starts the listeners. |
| Get | `get::<T>() -> CfgReload<T>` | Returns a handle to the registered entry. |

## Loading a TOML file and binding a section

```toml
# appsettings.toml
[rate_limit]
max_requests = 100
limit_seconds = 60
block_duration_seconds = 300

[jwt]
secret_key = "test-secret"
token_expiration_seconds = 7200
token_issuer = "asp_dot_rust_tests"
token_audience = "asp_dot_rust_tests_clients"
```

```rust
use asp_dot_rust::{ApplicationBuilder, configuration::{RateLimitConfiguration, JwtAuthConfiguration}};

let mut builder = ApplicationBuilder::new("MyApp");

builder
    .configuration
    .add_toml_file("appsettings.toml", true)
    .configure::<RateLimitConfiguration>("rate_limit")
    .configure::<JwtAuthConfiguration>("jwt");

let app = builder.build();
let configuration = app.service_provider.get_required_service::<asp_dot_rust::services::configuration::ConfigurationService>().await;

let rate_limit = configuration.get::<RateLimitConfiguration>().capture().unwrap();
assert_eq!(rate_limit.max_requests, 100);
```

`ApplicationBuilder::new()` registers `appsettings.toml` in the working directory for watching, on every platform. Adding the same resolved path again updates its watch flag. File and entry registration can happen in either order before `build()`.

Any type that implements `serde::de::DeserializeOwned + Send + Sync + 'static` can be bound.

## Get a configuration

`ConfigurationService::get::<T>()` returns a `CfgReload<T>` handle that follows every reload. All wrappers require a registered configuration type. Use `insert::<T>()` for a static value or `configure::<T>()` to bind a TOML section.

| Type | Made by | Registered entry without a value |
| ---- | ------- | -------- |
| `CfgReload<T>` | `get::<T>()` | the handle stays, its value is empty |
| `CfgOption<T>` (`Cfg<T>`, deprecated) | `get::<T>().capture()` | `has_value()` is `false` |
| `CfgRequire<T>` | `get::<T>().capture().unwrap()` | `unwrap()` panics |

- `CfgOption<T>` is the value at the moment of `capture()`, it does not change when the file is reloaded. It has `has_value()`, `unwrap()` (panics when there is no value) and `unwrap_or_default()`, and it derefs to `Option<Arc<T>>`.
- `CfgRequire<T>` derefs to `Arc<T>`, so the fields of `T` are used directly.
- `Cfg<T>` is a deprecated type alias for `CfgOption<T>`.
- A configured entry can be empty while waiting for its section to load.

The injection macros (`#[inject]`, `#[derive(DependencyInjectableService)]` and `#[middleware]`) generate this code for parameters and fields of the three types, see [`dependency_injection.md`](./dependency_injection.md).

```rust
use asp_dot_rust::{
    configuration::RateLimitConfiguration,
    dependency_injection::{CfgOption, CfgReload},
    macros::inject,
};

struct RateLimiterService {
    snapshot: CfgOption<RateLimitConfiguration>,
    live: CfgReload<RateLimitConfiguration>,
}

#[inject]
impl RateLimiterService {
    pub fn new(snapshot: CfgOption<RateLimitConfiguration>, live: CfgReload<RateLimitConfiguration>) -> Self {
        Self { snapshot, live }
    }
}
// later, on every request: the value of the file right now
// let max = self.live.capture().unwrap().max_requests;
```

`ApplicationBuilder::build()` loads the configuration files before returning the application. `CfgOption<T>` captures the entry's current value when injected. If the section loads later, `CfgReload<T>` picks up the value on the next capture.

## Hot reload

`ConfigurationWatcherBackgroundService` watches files registered with `add_toml_file(path, true)`. It reads only the changed files in each batch, in registration order.

**The last registered file that successfully supplied a section takes priority.** This applies at startup and on reload. For example, if you register `base.toml` followed by `local.toml` and both supply `[mail]`, changing `base.toml` alone leaves the local mail settings in place. If `local.toml` later loses that section or contains an invalid value, the service keeps the last valid local settings and their priority.

- The folder of each file is watched, so a file replaced by an editor (write a temp file, then rename) or created later is still seen. Events are collected for 2 seconds before the reload.
- A file added with `watch_file_change = false` is read by `build()` only.
- `configure_entry::<T>(key, policy)` controls which files can supply the value. `AllowedAll` accepts every registered file, `AllowedFileNames(vec!["appsettings.toml"])` matches a path suffix, `AllowedFullPaths(Vec<PathBuf>)` matches exact paths, and `AllowedRegexPattern(regex)` tests the full path.
- `NotAllowed` permits matching keys from files when the builder is consumed. Watcher updates skip that entry.
- An entry made by `insert::<T>()` is never changed by a file.

## Missing files and sections

- A missing or invalid file is logged as an error and skipped. The default `appsettings.toml` is optional, so its absence is only logged as information. If the parent directory is watched, creating or fixing the file can trigger a reload.
- A missing or invalid section preserves the current value. An entry created with `configure()` starts empty. One created with `configure_default_entry()` starts with `T::default()`.
- A deserialization failure logs the source, the type, the key and what the type expects, such as `mail.port: expected u16`. A syntax error logs the line and column. The log never contains the configured value, because it can be a secret.
- Use `capture().has_value()` to check an entry that may be empty.

## Known limitations

- A TOML key that contains a dot, such as `"a.b" = 1`, cannot be bound.
- When several files supply the same entry, the [last one](#hot-reload) supplies all of it. Files are not merged key by key.

## API summary

| Method | On | Description |
| ------ | -- | ----------- |
| `add_toml_file(path, watch_file_change)` | `ConfigurationServiceBuilder` | Add a TOML file, nothing is read. |
| `configure::<T>(key)` | `ConfigurationServiceBuilder` | Bind `key` to `T`, updated from variables, any file and startup arguments. |
| `configure_entry::<T>(key, allow_file)` | `ConfigurationServiceBuilder` | Same as `configure`, with a `CfgEntryAllowReloadFile` policy. |
| `configure_default_entry::<T>(key, policy)` | `ConfigurationServiceBuilder` | Bind a key with an initial `T::default()` and a file policy. |
| `insert::<T>(custom)` | `ConfigurationServiceBuilder` | Replace the entry with a static value made from `T::default()` and `custom`. |
| `update::<T>(custom)` | `ConfigurationServiceBuilder` | Modify a clone of the current value or its default. If the type is absent, insert a static entry. Callbacks must be `Send + Sync + 'static`. File-backed entries reapply them in registration order after each successful load or reload. |
| `contains::<T>()` | Builder and service | Check whether `T` is registered. It may still have no value. |
| `get::<T>()` | Builder and service | Returns the `CfgReload<T>` handle. Panics if `T` is unregistered. |
| `build()` | `ConfigurationServiceBuilder` | Load eligible values from registered files in order. |
| `capture()` | `CfgReload<T>` | The `CfgOption<T>` value now. |
| `has_value()` / `unwrap()` / `unwrap_or_default()` | `CfgOption<T>` | Check / get the `CfgRequire<T>`, panics without a value / get it or `T::default()`. |
