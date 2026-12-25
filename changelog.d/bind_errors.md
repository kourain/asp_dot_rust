<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- An application can create the response to invalid parameters itself, with all invalid fields at once, for example `{"code":"INVALID","errors":{"age":["is not plausible"]}}`. Register an `InvalidModelStateResponseFactory`, as in ASP.NET Core. Without one, the response is the text of the first error as before. [Your own error response](../docs/model_binding.md#your-own-error-response)
- `BindError` names the field of a JSON, XML or form body that does not fit its type, such as `address.zip` or `items[1].price`.
- `Validate::validate` can report several errors with `ModelState`. [DTO validation](../docs/model_binding.md#dto-validation)

## Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `BindError::Deserialize(message)` | `BindError::Deserialize { name, field, message }` | Affects only code that builds or matches this variant. |
| `ValidationError { field, message }` could be written as a literal | Use `ValidationError::new(field, message)` | The error can now contain further errors. |
| `RoutingError` had three variants | It also has `InvalidModel(ModelState)` | Add an arm where you match all variants. |

## asp_dot_rust_macros

- `#[controller_route]` binds and checks all parameters of an action before it returns, when the application has an `InvalidModelStateResponseFactory`.
