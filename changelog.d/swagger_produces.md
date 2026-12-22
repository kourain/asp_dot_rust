<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## New

- The OpenAPI document describes the request of each controller action from its signature: `FromRoute<T>` path parameters and `FromQuery<T>` query parameters with their schemas and required flags, `Body<T>` as a JSON or XML request body, `Form<T>` as a form body, and `FromBody<T>` or `FromForm<T>` fields as the properties of one object body. `#[bind(name)]` and `#[bind(default)]` are honored. A type without `schemars::JsonSchema` is documented as any value. [Swagger](../docs/swagger.md#parameters-and-request-bodies)
- `#[produces(status, Type)]` and `#[produces(status)]` document the responses of a controller action. Below `#[controller_route]` they apply to every action, and an action replaces a status it declares again. Body types derive `schemars::JsonSchema`, are described in `components.schemas` and referenced with `$ref`. [Swagger](../docs/swagger.md#response-types)
- The OpenAPI document uses the application name as `info.title` and `1.0.0` as `info.version`. It used to show `API` and the version of this framework.

## Breaking Change

| Old | New | Note |
| --- | --- | --- |
| Swagger and the OpenAPI document were always compiled | They need the new `openapi` feature, which also enables `controller` and brings `schemars` | Add `features = ["openapi"]` to keep `add_swagger_gen()`, `use_swagger()` and `services::openapi`. Without the feature, routes record no documentation. `full` includes `openapi`. [Swagger](../docs/swagger.md#enable) |
| `RoutingServiceBuilder::build()` returned `(RoutingService, OpenApiService)` | It returns `RoutingService` | With the `openapi` feature, call `take_open_api_service()` before `build()` for the operations. |
| `OpenApiParameter::schema` was an `OpenApiSchema` with a type name, and every path parameter was a string | `schema` is a JSON schema value, typed from the `FromRoute<T>` binder | A `{name}` segment without a binder is still a string. |

## asp_dot_rust_macros

- `#[produces(status)]` and `#[produces(status, Type)]` document the responses of an action, or of every action when placed below `#[controller_route]`. A literal status outside 100 to 599, or declared twice on one item, is a compile error.
- `#[controller_route]` documents the route, query, body and form binders of each action for the OpenAPI document. The calls record nothing unless `asp_dot_rust` has the `openapi` feature.
- Action parameters are now parsed before the routes are registered. Diagnostics for invalid parameters are unchanged.
