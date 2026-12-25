<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- `#[derive(Validate)]` implements `Validate` from `#[validate(...)]` on the fields of a DTO, with `nested` for models inside it and `custom` for rules that compare fields. The errors use the names of `#[serde(rename)]`. [DTO validation](../docs/model_binding.md#dto-validation)
- `ModelState::check_nested(path, result)` puts the path of a nested model in front of its errors.

## asp_dot_rust_macros

- `#[derive(Validate)]` reads `#[validate(...)]` on the fields of a struct.
