<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- The application stops in order on Ctrl+C, SIGTERM, or `ApplicationLifetime::stop()`. The listeners close, running requests finish, and then the background services end. `HostBuilder.shutdown_timeout` limits this to 30 seconds by default. [Stopping the application](../docs/dependency_injection.md#stopping-the-application)
- `ApplicationLifetime::stopping()` returns a `CancellationToken` that is cancelled when the application begins to stop. Inject it with `Serv<ApplicationLifetime>`.

## Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `BackGroundService::invoke_async(&mut self)` | `invoke_async(&mut self, stopping: CancellationToken)` | Return when the token is cancelled. A service that ignores it holds up the shutdown for up to 30 seconds. `stopping.run_until_cancelled(work).await` is enough for work that can end at any time. [Hosted services](../docs/dependency_injection.md#hosted-services) |

## Change

| Old | New | Note |
| --- | --- | --- |
| Ctrl+C ended the process at once, and `Application::run()` never returned | `run()` returns when the application has stopped, and the code after it runs | A second Ctrl+C skips the wait for requests and services. |
| `HttpContext::request_aborted` signalled a disconnect or an abort | It also signals that the application begins to stop | The request can still send its response. A handler that drops its work when the token is cancelled now does so at shutdown too. [Application shutdown](../docs/hyper_server.md#application-shutdown) |
| `HostBuilder` had one field | It also has `shutdown_timeout` | Affects only code that builds the struct with all its fields. |
