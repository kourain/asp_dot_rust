<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- Controller actions can return `Result<T, E>` where `E` is an action result, such as `Result<impl ActionResult, impl ActionResult>`, as with `Results<Ok<T>, NotFound>` in ASP.NET Core. The router writes the `Err` side with content negotiation, so `?` with `From<YourError> for RouteResult<Body>` maps domain errors to responses without involving middleware. `Result<(), E>` sends 204 on success. [Routing guide](../docs/routing.md#error-results)
