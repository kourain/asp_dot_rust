<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `get_service::<T>()` returned `Serv<T>` and panicked when `T` was not registered | It returns `Option<Serv<T>>` | Rename the call to `get_required_service::<T>()` to keep the old behavior. The names now match ASP.NET Core. [Looking up a service](../docs/dependency_injection.md#looking-up-a-service) |
| `get_keyed_service::<T>(key)` returned `Serv<T>` | It returns `Option<Serv<T>>` | Rename the call to `get_required_keyed_service::<T>(key)`. |

## asp_dot_rust_macros

- Injected services are resolved with `get_required_service` and `get_required_keyed_service`.
