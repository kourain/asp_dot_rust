<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- The application stops in order on Ctrl+C, SIGTERM, or `ApplicationLifetime::stop()`. The listeners close, running requests finish, and then the background services end. `HostBuilder.shutdown_timeout` limits this to 30 seconds by default. [Stopping the application](../docs/dependency_injection.md#stopping-the-application)
- `ApplicationLifetime::stopping()` returns a `CancellationToken` that tells event streams and WebSockets to end. Inject it with `Serv<ApplicationLifetime>`.
- A `BackGroundService` can implement `invoke_with_token_async(&mut self, stopping: CancellationToken)` to finish its work when the application stops. One that implements `invoke_async(&mut self)` needs no change and ends at its next `.await`. [Hosted services](../docs/dependency_injection.md#hosted-services)

## Change

| Old | New | Note |
| --- | --- | --- |
| Ctrl+C ended the process at once, and `Application::run()` never returned | `run()` returns when the application has stopped, and the code after it runs | A second Ctrl+C skips the wait for requests and services. |
| `HostBuilder` had one field | It also has `shutdown_timeout` | Affects only code that builds the struct with all its fields. |
