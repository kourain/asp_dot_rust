<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- Controller actions can return `Result<T, E>` where `E` is an action result, such as `Result<impl ActionResult, impl ActionResult>`. The router writes the `Err` side as the response with content negotiation, so `?` with `From<YourError> for RouteResult<Body>` maps domain errors to responses. `Result<(), E>` sends 204 on success. [Routing guide](../docs/routing.md)
