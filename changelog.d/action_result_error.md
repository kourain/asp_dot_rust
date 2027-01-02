<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `AspError` can carry an action result for errors that should pass through middleware. `Err(results::not_found("item not found"))?` in an action or middleware that returns `AspResult`, or `AspError::from_result(result)`, propagates like any error, and `error.action_result()` lets middleware inspect it. If no middleware handles it, the HTTP listener writes the result with content negotiation instead of a 500 and does not log it as unhandled. `with_result` attaches a result to an error that keeps its source. [Routing guide](../docs/routing.md#error-results)
