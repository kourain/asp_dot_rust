mod controller;
mod dependency_injection;
mod utils;

use proc_macro::TokenStream;

use crate::controller::extra_attribute::{define_attr_alias_macros, for_each_attr_alias};

/// Registers routes and generates constructor injection when the impl contains `fn new`.
///
/// Use `#[controller]` for the root or `#[controller("prefix")]` for a route prefix.
/// Without `fn new`, the controller can derive `DependencyInjectableController`.
#[proc_macro_attribute]
pub fn controller(args: TokenStream, item: TokenStream) -> TokenStream {
    let main_crate = crate::utils::find_crate::asp_dot_rust_crate_path();
    let args = proc_macro2::TokenStream::from(args);
    let item = proc_macro2::TokenStream::from(item);
    quote::quote! {
        #[#main_crate::macros::controller_route(#args)]
        #[#main_crate::macros::controller_inject]
        #item
    }
    .into()
}

/// Registers a controller's actions under an optional route prefix.
///
/// On an `impl` block, place `#[controller_route("home")]` above
/// `#[controller_inject]`. An action marked `#[get("/{id}")]` then handles
/// `GET /home/{id}`. Use `#[controller_route]` for routes at the root.
/// See also [`controller`] and [`controller_inject`].
#[proc_macro_attribute]
pub fn controller_route(args: TokenStream, item: TokenStream) -> TokenStream {
    controller::routing::controller_route(args, item)
}

/// Configures a route, query, form or body field on a routed controller action.
/// `name` selects the request key. `default` supplies a value when the field is absent.
/// Field validation runs on the default unless `validate_default = false` is set.
///
/// Use `#[bind(name = "page_size", default = 20)]` on a `FromQuery<u32>`
/// parameter. Applying it to a standalone function is an error.
///
/// ```compile_fail
/// use asp_dot_rust_macros::bind;
/// #[bind(name = "page_size")]
/// fn list() {}
/// ```
#[proc_macro_attribute]
pub fn bind(_args: TokenStream, item: TokenStream) -> TokenStream {
    crate::utils::compiler_error::create_compiler_error_from_token_stream(&item, "#[bind(...)] belongs on a field binder of a routed controller action")
}

/// Validates a bound action parameter before invoking the controller.
///
/// For example, `#[validate(range(min = 1, max = 100))] page: FromQuery<u32>`
/// accepts page numbers from 1 to 100. `#[validate(length(2))]` requires
/// exactly two Unicode scalar values. `#[validate(length(1, 80))]` accepts
/// an inclusive interval. Custom rules use `ControllerActionFieldValidate`.
/// Missing optional values skip validation. Invalid values produce HTTP 422.
#[proc_macro_attribute]
pub fn validate(_args: TokenStream, item: TokenStream) -> TokenStream {
    crate::utils::compiler_error::create_compiler_error_from_token_stream(&item, "#[validate(...)] belongs on a field binder of a routed controller action")
}

/// Implements `Validate` for a DTO with named fields, so that `Body<T>` and `Form<T>` check it. It reports every broken rule.
///
/// - `#[validate(length(1, 80))]` on a field takes the rules of an action parameter. Separate several with a comma.
///   `None` skips them.
/// - `#[validate(nested)]` checks a field whose type implements `Validate`, also in an `Option`, `Vec` or `Box`.
///   Its errors have names such as `address.zip` and `items[1].price`.
/// - `#[validate(custom = function)]` on the struct calls `fn(&Self) -> Result<(), ValidationError>`.
///
/// The errors name a field as the client does, with `#[serde(rename)]` and `#[serde(rename_all)]`.
///
/// ```compile_fail
/// #[derive(asp_dot_rust_macros::Validate)]
/// enum Role { Member }
/// ```
#[proc_macro_derive(Validate, attributes(validate))]
pub fn derive_validate(item: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(item as syn::DeriveInput);
    controller::derive_validate::derive_validate(&input).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Marks a controller action for one or more HTTP methods on a path.
///
/// Place `#[route(["GET", "post"], "/health")]` on an action inside an
/// `impl` annotated with [`controller`] or [`controller_route`]. Both GET and
/// POST reach the same action. Method names are case-insensitive.
#[proc_macro_attribute]
pub fn route(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Attaches typed metadata to a controller or action.
///
/// Place `#[attr(rate_limit = 100, zone = "files")]` below [`controller_route`]
/// to set defaults for every action. Use `#[attr(rate_limit = 5u8)]` on an
/// action to override that key for all its routes.
///
/// Values must be `Send + Sync + 'static`. Reading a value also requires
/// `Clone` and the exact stored type. For the override above, use
/// `http_context.get_endpoint()?.metadata.get::<u8>("rate_limit")`.
/// The controller default uses `i32` because the literal `100` has no suffix.
#[proc_macro_attribute]
pub fn attr(_args: TokenStream, item: TokenStream) -> TokenStream {
    controller::attribute::attr(&_args, item, "attr(...)")
}

for_each_attr_alias!(define_attr_alias_macros);

/// Marks a controller action for GET requests. For example,
/// `#[get("/health")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn get(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks a controller action for POST requests. For example,
/// `#[post("/health")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn post(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks a controller action for PUT requests. For example,
/// `#[put("/health")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn put(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks a controller action for DELETE requests. For example,
/// `#[delete("/health")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn delete(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks a controller action for PATCH requests. For example,
/// `#[patch("/health")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn patch(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks a controller action for OPTIONS requests. For example,
/// `#[options("/health")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn options(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks a controller action for HEAD requests. For example,
/// `#[head("/health")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn head(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks a controller action for QUERY requests. For example,
/// `#[query("/search")]` sets the path relative to the [`controller_route`] prefix.
#[proc_macro_attribute]
pub fn query(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Generates service injection from an inherent `fn new` or `async fn new`.
///
/// Place `#[inject]` on the `impl` block. The constructor can request
/// services through `Serv<T>` or `Servs<dyn Trait>` and configuration through
/// `CfgOption<T>`, `CfgRequire<T>` or `CfgReload<T>`. Use
/// `#[di(key = "sms")]` on a trait parameter to select a keyed binding.
#[proc_macro_attribute]
pub fn inject(_args: TokenStream, item: TokenStream) -> TokenStream {
    dependency_injection::inject_service::expand(item)
}

/// Implements `Middleware` for a type with an async `invoke_async` method.
///
/// Include `fn new(next: MiddlewareNext, ...) -> Self` to generate constructor
/// injection, or derive [`DependencyInjectableMiddleware`] on the struct.
/// Constructor dependencies are resolved once when building the pipeline.
/// Parameters after `&mut HttpContext` in `invoke_async` use the request scope.
/// `invoke_async` can return `()`, `AspResult`, or `Result<(), E>` when `E` converts into `AspError`.
/// Use `self.next.next_async(http_context).await?` to propagate errors.
#[proc_macro_attribute]
pub fn middleware(args: TokenStream, item: TokenStream) -> TokenStream {
    dependency_injection::inject_middleware::expand(args, item)
}

/// Implements `DependencyInjectableMiddleware` for a struct with one `MiddlewareNext` field.
///
/// Resolves `Serv<T>` and configuration fields when the pipeline is built.
/// Use `#[di(default)]` to initialize other fields with `Default::default()`.
#[proc_macro_derive(DependencyInjectableMiddleware, attributes(di))]
pub fn derive_dependency_injectable_middleware(item: TokenStream) -> TokenStream {
    dependency_injection::derive_middleware::derive_injectable_middleware(item)
}

/// Generates controller injection from a synchronous `fn new`.
///
/// Place `#[controller_inject]` below [`controller_route`]. The constructor
/// takes one owned `HttpContext` and can request service and configuration
/// wrappers. `HttpContextRef` remains a deprecated alias. If the impl has no
/// constructor, derive [`DependencyInjectableController`] or implement it manually.
#[proc_macro_attribute]
pub fn controller_inject(_args: TokenStream, item: TokenStream) -> TokenStream {
    dependency_injection::inject_controller::expand(item)
}

/// Injects a controller's service, configuration, and `HttpContext` fields from the request.
///
/// Use `#[di(default)]` on fields initialized with `Default::default()`.
/// Use `#[di(ignore_missing_http_context)]` on the struct to silence the warning
/// when it has no `HttpContext` field.
#[proc_macro_derive(DependencyInjectableController, attributes(di))]
pub fn derive_dependency_injectable_controller(item: TokenStream) -> TokenStream {
    dependency_injection::derive_controller::derive_injectable_controller(item)
}

/// Injects a service's fields without a constructor.
///
/// Use `Serv<T>` or `Servs<dyn Trait>` for services and `CfgOption<T>`,
/// `CfgRequire<T>` or `CfgReload<T>` for configuration. Mark other fields
/// with `#[di(default)]` to initialize them with `Default::default()`.
/// For custom initialization, use [`inject`] on an impl with `fn new`.
#[proc_macro_derive(DependencyInjectableService, attributes(di))]
pub fn derive_dependency_injectable_service(item: TokenStream) -> TokenStream {
    dependency_injection::derive_service::derive_injectable_service(item)
}

/// Selects a keyed dependency for an injected parameter or field, e.g. `#[di(key = "email")]`.
/// Use `#[di(default)]` on a field to initialize it with `Default::default()`.
/// Use `#[di(ignore_missing_http_context)]` on a derived controller to suppress the missing `HttpContext` warning.
#[proc_macro_attribute]
pub fn di(_: TokenStream, item: TokenStream) -> TokenStream {
    item
}
