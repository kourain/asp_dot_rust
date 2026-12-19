<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `results::ok(body)` and the other status helpers returned `RouteResult<T>` | They return `AspResult<RouteResult<T>>`, always `Ok`. Redirects and `with_location` return an `AspError` for an invalid location instead of `InvalidHeaderValue` | Declare `-> AspResult<impl ActionResult>` and return the helper directly. Use `?` to take the result out, for example to call `headers_mut`. Replace `.into()` to a box with `.boxed()` from `BoxedActionResult` and declare `AspResult<Box<dyn ActionResult>>`. `results::created(item).with_location(path)` still chains through `RouteResultExt`. [Routing guide](../docs/routing.md#action-results) |
