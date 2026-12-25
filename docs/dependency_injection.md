# Dependency Injection

ASP.RS ships a small, `TypeId`-based dependency injection (DI) container
inspired by ASP.NET Core's `IServiceCollection`. Services are registered on
an `ApplicationBuilder` and resolved through a `ServiceProviderScope`, either
directly or as constructor parameters of other injectable services and
controllers.

## Core concepts

| Concept | Type | Purpose |
| ------- | ---- | ------- |
| Container | `ServiceProviderScope` | Holds every registered service and resolves them by type. Exposed as the public `service` field on `ApplicationBuilder`. |
| Injectable service | `#[inject]` on an `impl` block | Marks a type as constructible by the container and records its dependency edges for cycle detection. |
| Injectable controller | `#[controller_inject]` on an `impl` block or `#[derive(DependencyInjectableController)]` on a struct | Injects request dependencies and can provide a `HttpContext`. |
| Lifetime | `ServiceType::{Singleton, Scoped, Transient}` | Controls how long a resolved instance is reused. |

## Registering a service

```rust
use asp_dot_rust::macros::inject;

pub struct ExService {
    prefix: String,
}

#[inject]
impl ExService {
    pub fn new() -> Self {
        Self { prefix: "Hello".into() }
    }

    pub fn greet(&self, name: &str) -> String {
        format!("{}, {}!", self.prefix, name)
    }
}
```

```rust
let mut builder = ApplicationBuilder::new("MyApp");
builder.service.add_singleton::<ExService>();
```

`add_singleton`, `add_scoped`, and `add_transient` only register the type;
construction is lazy and happens the first time the service is resolved via
`get_required_service::<T>()`.

## Looking up a service

Constructor parameters are the usual way to get a service. To look one up at run time, use `ctx.service_provider` in a request, or a scope of your own. The methods have the meaning of their namesakes in ASP.NET Core:

| Method | Missing service |
| --- | --- |
| `get_service::<T>()`, `get_keyed_service::<T>(key)` | `None` |
| `get_required_service::<T>()`, `get_required_keyed_service::<T>(key)` | Panics |
| `get_services::<dyn Trait>()`, `get_keyed_services::<dyn Trait>(key)` | An empty list |

```rust
if let Some(audit) = ctx.service_provider.get_service::<AuditService>().await {
    audit.record("order created");
}
```

## Service lifetimes

- **Singleton** — one instance per registration. The first scope to resolve it
  supplies the constructor's dependencies. Every scope inheriting that registration
  receives the same `Arc`, including the parent when a child initializes it first.
- **Scoped** — one instance per `ServiceProviderScope`. Reused for every
  `get_required_service::<T>()` call within the same scope, but `create_scope()`
  produces a fresh, uninitialized instance for the new scope. This is the
  lifetime typically used for per-request state (a new scope is created for
  each incoming HTTP request).
- **Transient** — a brand-new instance is constructed on every single
  `get_required_service::<T>()` call, even within the same scope. A transient service
  cannot be registered through `add_instance` (attempting to do so panics),
  since `add_instance` is meant for pre-built, shared instances.

```rust
builder.service.add_singleton::<ExService>(); // one for the whole app
builder.service.add_scoped::<RequestIdService>();      // one per request
builder.service.add_transient::<RandomIdGenerator>(); // new value every call
```

`create_scope()` takes a snapshot of the parent's registrations. For a singleton,
the parent and child share the same instance even if the child resolves it first.
For a scoped service, the child inherits the registration and creates its own
instance on first use. A scoped `Arc` supplied with `add_instance` stays local
to the scope that received it.

If a child calls `add_singleton::<T>()`, `add_scoped::<T>()` or `add_transient::<T>()`
for an inherited concrete singleton, ASP.RS logs a warning and accepts the new
registration. Future lookups in that scope and its newly created descendants use
the new registration. The parent, existing children and previously resolved
references keep the original instance. Only override a singleton when your
application can handle separate instances.

`add_instance::<T>()` still panics if the concrete type is already registered
in the receiving scope or inherited from a parent.

## Injecting dependencies into another service

Any parameter of `fn new` typed as `Serv<T>` is resolved as a service
dependency; the container calls `get_required_service::<T>()` for you and hands it
back wrapped as `Serv<T>` (derefs to `Arc<T>`):

```rust
use asp_dot_rust::dependency_injection::Serv;
use asp_dot_rust::macros::inject;

pub struct Ex2Service {
    ex_service: Serv<ExService>,
}

#[inject]
impl Ex2Service {
    pub fn new(ex_service: Serv<ExService>) -> Self {
        Ex2Service { ex_service }
    }
}
```

Both `ExService` and `Ex2Service` must be registered
(`add_singleton`/`add_scoped`/`add_transient`) before `Ex2Service` is
resolved, or `get_required_service` panics with `Service <name> not found in scope`.

### Shortcut: `#[derive(DependencyInjectableService)]`

When every dependency a service needs is already a plain struct field typed
`Serv<T>`, `CfgOption<T>`, `CfgRequire<T>`, or `CfgReload<T>`, `fn new` can be
skipped entirely:

```rust
use asp_dot_rust::dependency_injection::Serv;
use asp_dot_rust::macros::DependencyInjectableService;

#[derive(DependencyInjectableService)]
pub struct Ex2Service {
    ex_service: Serv<ExService>,
}
```

This expands to the same `impl DependencyInjectableService` (and dependency
edge registration) that `#[inject]` would generate for a `fn new`
that just does `Self { ex_service }`. It only supports named-field structs
(or unit structs). A field needing custom construction (a computed value, a
non-DI default, a dependency the constructor needs but doesn't store) is not
one of the four wrapper types, so it is built with `Default::default()`
instead — a compile error if the field's type doesn't implement `Default`.

This fallback is never silent: every unmarked field defaulted this way emits
a compiler **warning** (via the `deprecated` lint) pointing at the field:

```text
warning: use of deprecated function `Ex2Service::__di_default_field_marker_Ex2Service_1`: field `note` on `Ex2Service` is not Serv<T>, CfgOption<T>, CfgRequire<T>, or CfgReload<T>; #[derive(DependencyInjectableService)] defaulted it via `Default::default()`. Mark it `#[di(default)]` if that is intended, or use #[inject] on a hand-written `fn new` if this field needs real construction.
```

Treat that warning as a prompt to double-check the field is intentionally
non-DI (and not, say, a typo'd `Serve<T>`).

### Opting in with `#[di(default)]`

When a field is *meant* to be built with `Default::default()`, mark it
`#[di(default)]`. The field is still defaulted, but the warning is silenced
for that field only — unlike `#[allow(deprecated)]`, which would have to be
applied at module or crate level and would also hide genuine deprecation
warnings:

```rust
#[derive(DependencyInjectableService)]
pub struct Ex3Service {
    ex_service: Serv<ExService>,
    #[di(default)]
    call_count: u32,     // intentionally not injected, no warning
}
```

The service derive recognizes `default` on ordinary fields. An unknown option, such as the misspelling `#[di(defualt)]`, is a compile error. An empty `#[di()]` has no effect.

On a recognized DI wrapper, injection takes precedence even if the field carries `#[di(default)]`. The macro resolves the wrapper and records its dependency. Ordinary defaulted fields contribute no dependency edge.

If the field needs real construction logic rather than just a default, use
`#[inject]` on a hand-written `fn new` instead.

### Generic services

A service can have type parameters. Each one needs the bounds `Send + Sync + 'static`, and each concrete type is a service of its own that you register separately.

```rust
use asp_dot_rust::{dependency_injection::Serv, macros::DependencyInjectableService};
use std::marker::PhantomData;

#[derive(DependencyInjectableService)]
pub struct Repository<T: Send + Sync + 'static> {
    database: Serv<Database>,
    #[di(default)]
    entity: PhantomData<T>,
}

builder.service.add_scoped::<Repository<User>>();
builder.service.add_scoped::<Repository<Order>>();
```

There is no registration for every `T` at once, like `AddScoped(typeof(Repository<>))` in ASP.NET Core. The container finds a service by its `TypeId`, which only a concrete type has.

## Injecting configuration

Register `T` on `builder.configuration` with `insert::<T>()` or `configure::<T>()` before `build()`. The three wrappers read the resulting `ConfigurationService` singleton. The builder already registers [`Environment` and `WebHostConfig`](./appsettings.md).

| Wrapper | Resolves via | Registered entry without a value |
| ------- | ------------- | -------------------- |
| `CfgOption<T>` (`Cfg<T>`, deprecated) | `ConfigurationService::get::<T>().capture()` | no value (`has_value()` is `false`) |
| `CfgRequire<T>` | `ConfigurationService::get::<T>().capture().unwrap()` | panics |
| `CfgReload<T>` | `ConfigurationService::get::<T>()` | a handle without a value |

```rust
use asp_dot_rust::{dependency_injection::CfgRequire, macros::inject};

#[inject]
impl AuditService {
    pub fn new(config: CfgRequire<AuditConfiguration>) -> Self {
        Self { enabled: config.enabled }
    }
}
```

`CfgReload<T>` is a handle that follows the configuration while the
application is running, `capture()` gives the value now. `CfgOption<T>` and
`CfgRequire<T>` are values captured when the service is built (see
[`appsettings.md`](./appsettings.md) for `configure::<T>()` and
`ConfigurationServiceBuilder::build()`).

## Injecting into a controller

Controllers use `#[controller_inject]` instead of `#[inject]`
and must take a `HttpContext` as one of their parameters, in addition to
any `Serv<T>` service or `CfgOption<T>`/`CfgRequire<T>`/`CfgReload<T>` configuration
parameters:

```rust
use asp_dot_rust::prelude::*;

#[controller_route("home")]
#[controller_inject]
impl HomeController {
    fn new(http_context: HttpContext, ex_service: Serv<ExService>) -> Self {
        HomeController { http_context, ex_service }
    }

    #[get("/")]
    pub async fn index(&mut self) -> impl ActionResult {
        results::ok(self.ex_service.greet("world"))
    }
}
```

`#[controller("home")]` combines `#[controller_route("home")]` and
`#[controller_inject]`. Use `#[controller]` to omit the route prefix.
Without `fn new`, `#[controller_inject]` leaves construction to a derive
or a manual `DependencyInjectableController` implementation.

The router transfers the request guard to the controller's owned `HttpContext`. The controller needs no lifetime parameter or explicit lock. Dropping that context returns the guard directly to the router, even during cancellation or panic unwinding. Keep the active handle in the controller. Moving it into a background task delays its return and prevents the pipeline from accessing the request.

`HttpContext::clone()` creates an inactive handle. Calling `try_acquire()` on it returns `false` while the router or controller holds the guard. Reading or writing through an inactive handle panics. Pass references to helpers and copy the specific values a background task needs. To observe [request cancellation](./middleware.md#request-cancellation), clone `ctx.request_aborted` while the handle is active.

Use the derive to inject fields directly from the request scope:

```rust
use asp_dot_rust::{
    api_controller,
    dependency_injection::Serv,
    macros::DependencyInjectableController,
};

api_controller!(
    #[derive(DependencyInjectableController)]
    HomeController {
        ex_service: Serv<ExService>,
    }
);
```

`api_controller!` supplies the `http_context: HttpContext` field used by
`#[controller_route]`. When deriving on a struct that intentionally omits an
`HttpContext` field, add `#[di(ignore_missing_http_context)]` below the
derive to suppress the warning. Use `#[di(default)]` on fields initialized
with `Default::default()`.

## Injecting a trait object (`Serv<dyn Trait>`)

Register an implementation for a trait, then inject it with
`Serv<dyn Trait>`. The trait must have `Send + Sync` as supertraits.

```rs
pub trait Greeter: Send + Sync {
    fn greet(&self) -> String;
}

builder.service.add_singleton_as::<dyn Greeter, EnglishGreeter>(|service| service);

#[derive(DependencyInjectableService)]
pub struct GreeterConsumer {
    pub greeter: Serv<dyn Greeter>,
}
```

Each registration owns its lifetime and cache, including registrations of the same implementation under different keys.
`Serv<dyn Trait + Send + Sync>` is a different type from `Serv<dyn Trait>` and
is not bound; use the plain `dyn Trait`.

### Multiple implementations

A trait can be bound more than once, like in .NET. `Serv<dyn Trait>` resolves
the last binding and `Servs<dyn Trait>` resolves all bindings in registration
order (empty when nothing is bound).

```rs
builder.service.add_singleton_as::<dyn Notifier, EmailNotifier>(|service| service);
builder.service.add_singleton_as::<dyn Notifier, SmsNotifier>(|service| service);

#[derive(DependencyInjectableService)]
pub struct Dispatcher {
    pub last: Serv<dyn Notifier>,   // SmsNotifier
    pub all: Servs<dyn Notifier>,   // [EmailNotifier, SmsNotifier]
}
```

### Keyed services

Bind with a key and request it with `#[di(key = "...")]`, on a field with
`#[derive(DependencyInjectableService)]` or on a parameter with `#[inject]`,
`#[controller_inject]` and `#[middleware]`.
Keyed and non-keyed bindings are separate: `Serv<dyn Trait>` never returns a
keyed binding. The key works with both `Serv` and `Servs`, and only with
`dyn Trait`.

```rs
builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("sms", |service| service);

#[derive(DependencyInjectableService)]
pub struct AlertService {
    #[di(key = "sms")]
    pub sms: Serv<dyn Notifier>,
}
```

Alternatively, use constructor injection with the same keyed registration. Choose one implementation of `DependencyInjectableService` per type.

```rs
pub struct AlertService {
    pub sms: Serv<dyn Notifier>,
}

#[inject]
impl AlertService {
    pub fn new(#[di(key = "sms")] sms: Serv<dyn Notifier>) -> Self { Self { sms } }
}
```

Not supported: `KeyedService.AnyKey`, keys that are not strings, and keys on
concrete services (a concrete type is already unique).

Startup validation follows the bindings. `Serv<dyn Trait>` depends on the last
binding, `Servs<dyn Trait>` on every binding, so a cycle through a trait is
reported like a concrete cycle and a decorator that depends on the trait it
implements is valid while another implementation is bound last. A `Serv<dyn Trait>`
without a binding is reported as `... -> trait <name> is not bound`.

## Scoped dependencies in long-lived services

**Both `validate_scopes` and `validate_on_build` are always enabled by default in Development, Staging and Production.** The environment does not change the defaults. Only updating `HostBuilder.service_provider` or calling `validate_scopes(false)` turns a check off.

> This differs from ASP.NET Core. There, `new ServiceProviderOptions()` disables both checks and the default host enables them only in Development. In ASP.RS a fresh `ServiceProviderOptions` enables both. Setting one flag through `HostBuilder` never disables the other. Production also pays for the build-time graph check unless you turn it off.

`ApplicationBuilder::new()` registers the `asp_dot_rust::configuration::HostBuilder` configuration. Update its `service_provider` field to change these defaults. For example, enforce scope checks in all environments and check service registrations at build time only in Development.

```rust
let mut builder = asp_dot_rust::ApplicationBuilder::new("MyApp");
let development = builder.environment().is_development();
builder.configuration.update::<asp_dot_rust::configuration::HostBuilder>(move |host| {
    host.service_provider.validate_scopes = true;
    host.service_provider.validate_on_build = development;
});
let app = builder.build();
assert!(app.service_provider.scope_validation_enabled());
```

`HostBuilder.service_provider` is an `asp_dot_rust::dependency_injection::ServiceProviderOptions` with both flags set to `true`. Each `update` call changes only the fields it sets. `build()` applies the options to the application provider and replaces options set directly on `builder.service`. After `build()`, inject `CfgRequire<HostBuilder>` to read them. To override scope validation alone while keeping the existing build policy, call `builder.validate_scopes(true)` or `builder.validate_scopes(false)`.

With `validate_scopes` enabled, resolving any scoped service from the root provider panics, including instances registered with `add_instance(value, ServiceType::Scoped)`. Register a prebuilt scoped instance on the child scope that will use it. The same rule applies to root lookups through transient and hosted-service constructors. Startup checks middleware constructors.

With `validate_scopes` enabled, a singleton that depends on a scoped service panics with `Captive dependency: ...` and the full path. The check follows indirect paths through transients, keyed bindings and collections, and runs at two points:

- At `build()`, when `validate_on_build` is also enabled, for every registered singleton.
- When a singleton is first created, from any scope. This check does not depend on `validate_on_build`, so it also covers singletons registered after `build()` or on a child scope. It runs once per singleton, before its constructor. Singletons registered with `add_instance` are already created and are not checked.

With `builder.validate_scopes(false)`, the root can create and cache a scoped instance for its entire lifetime. Each child still gets its own scoped instance. A singleton can retain a scoped dependency from the scope that first initialized it. Checks for cycles, missing registrations and required configuration still run.

Inject request-scoped dependencies into middleware `invoke_async` or controller constructors. Background work should call `create_scope()` per operation. When using `ServiceProviderScope` directly, configure `validate_scopes(bool)` and call `check_dependency_cycles()` before resolving services. Child scopes inherit the setting when created. Prebuilt objects and values captured by user-supplied factories are opaque to the container.

## DependencyInjectable traits

Import these traits from `asp_dot_rust::dependency_injection`. Each trait defines an async `inject` method that constructs `Self`. The framework supplies different arguments depending on when it constructs the object.

| Trait | Constructor | Dependency metadata |
| --- | --- | --- |
| `DependencyInjectableService` | `inject(&ServiceProviderScope)` constructs a service according to its registered lifetime. Generated by `#[inject]` or `#[derive(DependencyInjectableService)]`. | `fn dependencies() -> Dependency` is required. Cycle and lifetime validation follow the registered implementation’s `constructor` dependencies. A service with no dependencies returns `Dependency::default()`. |
| `DependencyInjectableController` | `inject(HttpContext)` constructs a controller for a request. Generated by `#[controller_inject]` or `#[derive(DependencyInjectableController)]`. | `fn dependencies() -> Dependency` defaults to empty. A handwritten controller declares the services and configuration its constructor needs in `constructor` so startup can validate them before the first request. |
| `DependencyInjectableMiddleware` | `inject(&ServiceProviderScope, MiddlewareNext)` constructs a middleware when building the pipeline. Generated by `#[middleware]` on an impl with a constructor, or by `#[derive(DependencyInjectableMiddleware)]` on the struct. | `fn constructor_dependencies() -> Vec<DependencyEdge>` defaults to empty. The companion `Middleware` trait exposes `dependencies() -> Dependency`. The `#[middleware]` macro combines the constructor metadata with the `invoke_async` dependencies in `inject_call`. |

A handwritten middleware that resolves dependencies per request should declare those in `Middleware::dependencies().inject_call`. Startup checks this list even when `use_factory` supplies the instance. Middleware constructor dependencies resolve when the pipeline is built.

### Declaring dependencies by hand

`Dependency::constructor` and `Dependency::inject_call` are both `Vec<DependencyEdge>`. DI macros emit all service edges (including trait bindings) before configuration edges, even when fields or parameters are interleaved. For example, a handwritten service whose constructor resolves `Serv<Clock>` and `CfgRequire<Settings>` declares:

```rust
use asp_dot_rust::dependency_injection::{
    Dependency, DependencyEdge,
};

// Inside impl DependencyInjectableService for the consuming service
fn dependencies() -> Dependency {
    Dependency {
        constructor: vec![
            DependencyEdge::service::<Clock>(),
            DependencyEdge::configuration::<Settings, true>(),
        ],
        ..Default::default()
    }
}
```

For a trait dependency, use `DependencyEdge::trait_service::<dyn Mailer>(Some("email"), false)` for a single keyed binding. Use `None` for an unkeyed binding and `true` for a collection. In a configuration declaration, the boolean specifies whether a value is required. Startup can validate only the lookups declared in metadata. A service can also override `forgot_register_message() -> String` to explain how to register it when a declared concrete dependency is missing.

## Startup dependency validation

`ApplicationBuilder::build()` loads registered TOML files and registers the configuration service. When `validate_on_build` is enabled, it checks the registered service graph at this point, before returning the application. This check uses declared dependency metadata without constructing the services.

ASP.RS allows registrations and middleware to change after `build()`. `app.run().await` checks registrations, configuration and cycles before serving requests. It skips the singleton lifetime check.

1. **Install routing.** The app installs the routes collected from controllers and mapped handlers in the routing service.
2. **Validate registered services.** For each registered service, the validator reads constructor dependencies from `DependencyInjectableService::dependencies()`. A handwritten implementation or an injection macro supplies this metadata. It checks service and configuration registrations and reports the dependency path for missing registrations or cycles such as `A -> B -> A`. All configuration wrappers require a registration. `CfgRequire<T>` also requires a value.
3. **Validate controller and middleware dependencies.** The validator checks dependencies declared by the constructors of registered controllers and by `invoke_async` on middleware in this app's pipeline. This includes middleware added through a factory. A missing dependency stops startup before the first middleware factory runs. For middleware added with `use_middleware`, the validator also checks its declared constructor dependencies. When scope validation is enabled it reports the path to any scoped service the constructor would capture. `use_factory` supplies its own instance, so only invocation dependencies apply to that registration. Controller metadata comes from `T::dependencies().constructor` and middleware request metadata comes from `T::dependencies().inject_call`.
4. **Construct middleware and hosted services.** The app builds the middleware pipeline, constructs all hosted services and starts them as concurrent tasks. The web host opens the listeners. Middleware and hosted-service constructors follow the [root provider lifetime rules](#scoped-dependencies-in-long-lived-services). Hosted-service construction and lookups omitted from metadata can still fail at this stage.

When the validator finds a missing service registered by struct type in step 2 or 3, the error includes the dependency path and the message returned by that service's `DependencyInjectableService::forgot_register_message()`. Override this method to tell callers how to register the service.

Calling `ServiceProviderScope::check_dependency_cycles()` explicitly checks the registered graph, including singleton lifetimes if scope validation is enabled. The full startup path also validates loaded configuration and the controller and middleware dependencies in step 3.

## Hosted services

Implement `BackGroundService` and register it with `builder.add_hosted_service::<T>()` before `build()`. The root provider supplies constructor dependencies. Create a child scope for each operation that needs scoped services.

Implement one of its two methods:

| Method | When the application stops |
| --- | --- |
| `invoke_async(&mut self)` | The service is dropped at its next `.await`. Use it for work that can end at any time. |
| `invoke_with_token_async(&mut self, stopping: CancellationToken)` | The token is cancelled, and the service can finish its work and return. |

A service that implements neither panics at startup.

```rust
use asp_dot_rust::{
    ApplicationBuilder, hosted_service::BackGroundService,
    macros::DependencyInjectableService, third_party::async_trait,
};

#[derive(DependencyInjectableService)]
struct StartupMessage;

#[async_trait::async_trait]
impl BackGroundService for StartupMessage {
    async fn invoke_async(&mut self) {
        println!("Starting background work");
    }
}

fn register(builder: &mut ApplicationBuilder) {
    builder.add_hosted_service::<StartupMessage>();
}
```

A service that writes its data before it ends takes the token.

```rust
use asp_dot_rust::hosted_service::{BackGroundService, CancellationToken};

#[async_trait::async_trait]
impl BackGroundService for MailQueue {
    async fn invoke_with_token_async(&mut self, stopping: CancellationToken) {
        loop {
            tokio::select! {
                mail = self.receiver.recv() => self.send(mail).await,
                () = stopping.cancelled() => break,
            }
        }
        self.save_unsent_mail().await;
    }
}
```

The web host and configuration watcher run alongside user services. Their tasks can start in any order. A service that returns normally leaves the others running. With `panic = "unwind"`, a panic in a hosted task cancels the other services, closes the listeners and aborts their tracked connections before the application resumes the panic. [Request panics](./logging.md#built-in-request-logging) are handled separately.

## Stopping the application

Ctrl+C, SIGTERM on Unix, and Ctrl+Break, a closed console or a system shutdown on Windows stop the application in this order:

1. `ApplicationLifetime::stopping()` is cancelled. The listeners close, and so do connections without a running request.
2. Running requests finish, including event streams and WebSockets.
3. The tokens of the background services are cancelled, and the services finish.
4. `Application::run()` returns.

All steps share `HostBuilder.shutdown_timeout`, 30 seconds by default. When it is over, or on a second signal, the server aborts the remaining requests, drops the remaining services and logs their names.

After `run()` has started, Ctrl+C no longer ends the process by itself. Code after `run()` has to end on its own.

```rust
use asp_dot_rust::configuration::HostBuilder;
use std::time::Duration;

builder.configuration.update::<HostBuilder>(|host| host.shutdown_timeout = Duration::from_secs(10));
```

`build()` registers `ApplicationLifetime` as a singleton. Its `stop()` method stops the application from code. A request that would not end by itself has to watch `stopping()`, otherwise it holds up the shutdown until the timeout.

```rust
use asp_dot_rust::hosted_service::ApplicationLifetime;

app.map("/ticks", async |ctx| {
    let stopping = ctx.service_provider.get_required_service::<ApplicationLifetime>().await.stopping();
    while !stopping.is_cancelled() {
        if ctx.response.write_async("tick\n").await.is_err() {
            break;
        }
        tokio::select! {
            () = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
            () = stopping.cancelled() => {}
        }
    }
});
```

## Known limitations

- Services using `#[inject]` may define `async fn new`. Resolution awaits the constructor. The `#[controller_inject]` and `#[middleware]` constructor macros require a synchronous `fn new`.
- `fn new` parameters must be one of `Serv<T>`, `Servs<dyn Trait>`, `CfgOption<T>`, `CfgRequire<T>`,
  `CfgReload<T>` (or `HttpContext` for controllers). Bare `Arc<T>` /
  `Option<Arc<T>>` parameters are **no longer recognized** as of 0.2.1 —
  use `Serv<T>` / `CfgOption<T>` instead.

## API summary

| Method | On | Description |
| ------ | -- | ----------- |
| `add_singleton::<T>()` | `ServiceProviderScope` | Register `T` with `Singleton` lifetime. |
| `add_scoped::<T>()` | `ServiceProviderScope` | Register `T` with `Scoped` lifetime. |
| `add_transient::<T>()` | `ServiceProviderScope` | Register `T` with `Transient` lifetime. |
| `add_instance::<T>(Arc<T>, ServiceType)` | `ServiceProviderScope` | Supply a local scoped instance or a singleton shared with future descendants. Panics for transient lifetimes and duplicate concrete types, including inherited registrations. |
| `get_required_service::<T>()` | `ServiceProviderScope` | Resolve the last registration of the type or trait `T` as `Serv<T>`. Panics if there is none. |
| `get_service::<T>()` | `ServiceProviderScope` | The same, but returns `Option<Serv<T>>`, `None` if there is none. |
| `contains_service::<T>()` | `ServiceProviderScope` | Check whether `T` is registered. |
| `create_scope()` | `ServiceProviderScope` | Create a new scope that shares Singletons but gets fresh Scoped/Transient instances. |
| `update::<HostBuilder>(configure)` | `builder.configuration` | Configure `service_provider.validate_scopes` and `service_provider.validate_on_build` for the application provider. Both default to `true` in every environment. |
| `validate_scopes(bool)` | `ApplicationBuilder`, `ServiceProviderScope` | Enable or disable scope validation (default `true`). When enabled, it rejects root resolution of scoped services and singletons that capture a scoped service. |
| `scope_validation_enabled()` | `ServiceProviderScope` | Read the effective scope validation setting. |
| `add_singleton_as::<dyn Trait, T>(cast)` | `ServiceProviderScope` | Register an independent singleton for the trait. Use `add_scoped_as` or `add_transient_as` for other lifetimes. |
| `add_keyed_singleton_as::<dyn Trait, T>(key, cast)` | `ServiceProviderScope` | Same as `add_singleton_as`, under a key. |
| `add_keyed_scoped_as::<dyn Trait, T>(key, cast)` | `ServiceProviderScope` | Register a keyed trait binding with one instance per child scope. |
| `get_required_keyed_service::<dyn Trait>(key)` | `ServiceProviderScope` | Resolve the last binding under `key`. Panics if there is none. |
| `get_keyed_service::<dyn Trait>(key)` | `ServiceProviderScope` | The same, but returns `Option<Serv<dyn Trait>>`. |
| `get_services::<dyn Trait>()` | `ServiceProviderScope` | Resolve all non-keyed bindings in registration order as `Servs<dyn Trait>`. |
| `get_keyed_services::<dyn Trait>(key)` | `ServiceProviderScope` | Resolve all bindings under `key` in registration order. |
| `contains_trait::<dyn Trait>()` / `contains_keyed_trait::<dyn Trait>(key)` | `ServiceProviderScope` | Check whether a binding exists. |
| `check_dependency_cycles()` | `ServiceProviderScope` | Check registered service cycles and service registrations. Startup validation runs in `Application::run()`. |
