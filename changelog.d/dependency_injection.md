<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `try_get_service::<T>()` and `try_get_keyed_service::<T>(key)` return `Option<Serv<T>>`, `None` when the service is not registered. `get_service` and `get_keyed_service` still return `Serv<T>` and panic in that case. [Looking up a service](../docs/dependency_injection.md#looking-up-a-service)
