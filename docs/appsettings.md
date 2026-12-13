# App Settings (TOML Configuration)

`ApplicationBuilder::configuration` is a `ConfigurationServiceBuilder`. Use it to register TOML files, bind sections and insert typed values. Building the application transfers those entries to the `ConfigurationService` singleton, where services can read them and observe reloads.

## Web application configuration

`ApplicationBuilder::new()` registers `WebHostConfig` in `builder.configuration`. It holds the application name, run UUID, bind addresses and HTTP/HTTPS ports. The IP and port methods update this entry through `builder.configuration.update::<WebHostConfig>(...)`. After `build()`, inject `CfgRequire<WebHostConfig>` to read the effective settings, including the default bind address and port.

With no explicit addresses or ports, the server listens on `127.0.0.1:8080`. Call `builder.with_ip(...)` or `builder.with_http_port(...)` before `build()` to change the listener. An HTTPS-only configuration does not add a default HTTP port. See [server limits and TLS](./hyper_server.md) and [command-line arguments](./command_line_args.md).

## Environment

`ApplicationBuilder::new()` reads `ASP_DOT_RUST_ENVIRONMENT` once. The default is `Development` when the variable is unset. Valid values are `Development`, `Staging` and `Production`. Parsing ignores case and surrounding whitespace. An empty, unknown or non-Unicode value causes a panic during builder creation.

Set the variable before starting the process. For example, in a POSIX shell, run `ASP_DOT_RUST_ENVIRONMENT=Production cargo run`. In PowerShell, set `$env:ASP_DOT_RUST_ENVIRONMENT = "Production"` before running `cargo run`.

Inject `CfgRequire<Environment>` into a service or read the value directly from the builder. To load a separate file for a specific environment, register it explicitly.

```rust
use asp_dot_rust::{ApplicationBuilder, configuration::Environment};

let mut builder = ApplicationBuilder::new("MyApp");
let mode = builder.configuration.get::<Environment>().capture().unwrap();
if **mode == Environment::Production {
    builder.configuration.add_toml_file("appsettings.Production.toml", true);
}
```

`Environment` is a static configuration entry. TOML reloads leave it unchanged. The built-in `hyper_server` binding reads only the default `appsettings.toml` unless you [change its file policy](./hyper_server.md#configure-the-listener).

## Core concepts

| Concept | API | Purpose |
| ------- | --- | ------- |
| File | `add_toml_file(path, watch_file_change)` | Adds a TOML file. Nothing is read yet. `watch_file_change` tells if a change of the file reloads the configuration. |
| Entry | `configure::<T>(key)` | Binds the top-level value at `key` to `T`. The entry has no value until a file loads it. |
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
let configuration = app.service_provider.get_service::<asp_dot_rust::services::configuration::ConfigurationService>().await;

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

Every `add_toml_file(path, true)` file is watched by `ConfigurationWatcherBackgroundService`, which `ApplicationBuilder::build()` adds to the application. When a file changes it is read again and every entry that is allowed to follow it is updated.

- The folder of each file is watched, so a file replaced by an editor (write a temp file, then rename) or created later is still seen. Events are collected for 2 seconds before the reload.
- A file added with `watch_file_change = false` is read by `build()` only.
- `configure_entry::<T>(key, policy)` controls which files can supply the value. `AllowedAll` accepts every registered file, `AllowedFileNames(vec!["appsettings.toml"])` matches a path suffix, `AllowedFullPaths(Vec<PathBuf>)` matches exact paths, and `AllowedRegexPattern(regex)` tests the full path.
- `NotAllowed` permits matching keys from files when the builder is consumed. Watcher updates skip that entry.
- A section that is not in the file keeps the current value. A file that cannot be read or parsed, or a section that does not match `T`, is logged and the current values are kept.
- `build()` applies files in registration order. The last successfully applied value wins. The watcher processes only changed files. If several change in the same batch, their processing order is unspecified.
- An entry made by `insert::<T>()` is never changed by a file.

## Missing files and sections

- A missing or invalid file is logged and skipped. If the parent directory is watched, creating or fixing the file can trigger a reload.
- A missing or invalid section preserves the current value. An entry created with `configure()` starts empty. One created with `configure_default_entry()` starts with `T::default()`.
- A deserialization failure logs `Failed to parse [<key>] as <type name>`. Use `capture().has_value()` to check an entry that may be empty.

## Known limitations

- Lookup uses one literal top-level key. Its value can be a scalar, array or table that deserializes into `T`. A key such as `"Section:SubSection"` is looked up literally. Environment variables do not override TOML keys.

## API summary

| Method | On | Description |
| ------ | -- | ----------- |
| `add_toml_file(path, watch_file_change)` | `ConfigurationServiceBuilder` | Add a TOML file, nothing is read. |
| `configure::<T>(key)` | `ConfigurationServiceBuilder` | Bind `key` to `T`, updated from any file. |
| `configure_entry::<T>(key, allow_file)` | `ConfigurationServiceBuilder` | Same as `configure`, with a `CfgEntryAllowReloadFile` policy. |
| `configure_default_entry::<T>(key, policy)` | `ConfigurationServiceBuilder` | Bind a key with an initial `T::default()` and a file policy. |
| `insert::<T>(custom)` | `ConfigurationServiceBuilder` | Replace the entry with a static value made from `T::default()` and `custom`. |
| `update::<T>(custom)` | `ConfigurationServiceBuilder` | Modify a clone of the current value or its default. If the type is absent, insert a static entry. Callbacks must be `Send + Sync + 'static`. File-backed entries reapply them in registration order after each successful load or reload. |
| `contains::<T>()` | Builder and service | Check whether `T` is registered. It may still have no value. |
| `get::<T>()` | Builder and service | Returns the `CfgReload<T>` handle. Panics if `T` is unregistered. |
| `build()` | `ConfigurationServiceBuilder` | Load eligible values from registered files in order. |
| `capture()` | `CfgReload<T>` | The `CfgOption<T>` value now. |
| `has_value()` / `unwrap()` / `unwrap_or_default()` | `CfgOption<T>` | Check / get the `CfgRequire<T>`, panics without a value / get it or `T::default()`. |
