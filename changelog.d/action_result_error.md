<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `AspError` can carry an action result. In an action that returns `AspResult`, `Err(results::not_found("item not found"))?` or `AspError::from_result(result)` sends that result with content negotiation instead of a 500. Middleware errors are written the same way by the HTTP listener and are not logged as unhandled. `with_result` attaches a result to an error that keeps its source. [Routing guide](../docs/routing.md)
