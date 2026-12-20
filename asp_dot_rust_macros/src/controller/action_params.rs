use proc_macro2::TokenStream as TokenStream2;
use quote::{quote, quote_spanned};
use syn::{FnArg, Pat, PatType, Type, ext::IdentExt, spanned::Spanned};

use super::{attribute::attr_named, bind::BindOptions, validation::ControllerActionValidation};
use crate::utils::compiler_error::create_compiler_error;
use crate::utils::extract_type::{extract_wrapper_inner, type_name};
use crate::utils::find_crate::asp_dot_rust_crate_path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BinderKind {
    CancellationToken,
    FromRoute,
    /// `FromQuery<T>`, also `FromOptionQuery<T>` which is `FromQuery<Option<T>>`.
    FromQuery,
    /// One field of the JSON / XML body, also `FromOptionBody<T>`.
    FromBody,
    /// One field of the form body, also `FromOptionForm<T>`.
    FromForm,
    /// The whole body.
    Body,
    /// The whole form body.
    Form,
}

pub struct ActionParam {
    name: syn::Ident,
    kind: BinderKind,
    wrapper: Type,
    bind: BindOptions,
    validation: Option<ControllerActionValidation>,
}

fn binder_kind(ty: &Type) -> Option<BinderKind> {
    match type_name(ty)?.to_string().as_str() {
        "CancellationToken" => Some(BinderKind::CancellationToken),
        "FromRoute" => Some(BinderKind::FromRoute),
        "FromQuery" | "FromOptionQuery" => Some(BinderKind::FromQuery),
        "FromBody" | "FromOptionBody" => Some(BinderKind::FromBody),
        "FromForm" | "FromOptionForm" => Some(BinderKind::FromForm),
        "Body" => Some(BinderKind::Body),
        "Form" => Some(BinderKind::Form),
        _ => None,
    }
}

/// Parse action method parameters after `&self` / `&mut self`.
/// Returns compiler error TokenStream on invalid params, or the list of binders.
pub fn parse_action_params(inputs: &mut syn::punctuated::Punctuated<FnArg, syn::token::Comma>, method_name: &syn::Ident) -> Result<Vec<ActionParam>, proc_macro::TokenStream> {
    let mut params = Vec::new();
    let mut has_form_binder = false;
    let mut has_body_binder = false;

    for arg in inputs {
        match arg {
            FnArg::Receiver(_) => continue,
            FnArg::Typed(PatType { pat, ty, attrs, .. }) => {
                let name = match pat.as_ref() {
                    Pat::Ident(pat_ident) => pat_ident.ident.clone(),
                    other => {
                        return Err(create_compiler_error(other, format!("action parameter on `{}` must be a plain identifier", method_name)));
                    }
                };

                let Some(kind) = binder_kind(ty) else {
                    return Err(create_compiler_error(
                        ty,
                        format!(
                            "action parameter `{}` on `{}` must be CancellationToken, FromRoute<T>, FromQuery<T>, FromOptionQuery<T>, FromBody<T>, FromOptionBody<T>, FromForm<T>, FromOptionForm<T>, Body<T> or Form<T>",
                            name, method_name
                        ),
                    ));
                };

                // A request has one body, so its binders must read the same kind of body.
                match kind {
                    BinderKind::FromForm | BinderKind::Form => has_form_binder = true,
                    BinderKind::FromBody | BinderKind::Body => has_body_binder = true,
                    _ => {}
                }
                if has_form_binder && has_body_binder {
                    return Err(create_compiler_error(
                        ty,
                        format!("action `{}` cannot mix form binders (FromForm, Form) with body binders (FromBody, Body)", method_name),
                    ));
                }
                let mut validation = None;
                for attr in attrs.iter().filter(|attr| attr_named(attr, "validate")) {
                    if matches!(kind, BinderKind::Body | BinderKind::Form | BinderKind::CancellationToken) {
                        return Err(create_compiler_error(attr, "#[validate(...)] requires a route, query, form or body field binder"));
                    }
                    if validation.is_some() {
                        return Err(create_compiler_error(attr, "duplicate #[validate(...)] on this action parameter"));
                    }
                    validation = Some(ControllerActionValidation::parse(attr).map_err(|e| proc_macro::TokenStream::from(e.into_compile_error()))?);
                }
                let mut bind = None;
                for attr in attrs.iter().filter(|attr| attr_named(attr, "bind")) {
                    if matches!(kind, BinderKind::Body | BinderKind::Form | BinderKind::CancellationToken) {
                        return Err(create_compiler_error(attr, "#[bind(...)] requires a route, query, form or body field binder"));
                    }
                    if bind.is_some() {
                        return Err(create_compiler_error(attr, "duplicate #[bind(...)] on this action parameter"));
                    }
                    bind = Some(BindOptions::parse(attr).map_err(|e| proc_macro::TokenStream::from(e.into_compile_error()))?);
                }
                attrs.retain(|attr| !attr_named(attr, "validate") && !attr_named(attr, "bind"));
                params.push(ActionParam { name, kind, wrapper: (**ty).clone(), bind: bind.unwrap_or_default(), validation });
            }
        }
    }

    Ok(params)
}

/// Generate let-bindings and argument list for the action invoke.
/// `ModelState::accept` returns the first error to the routing middleware at once. When the application has an
/// `InvalidModelStateResponseFactory`, it keeps the errors instead, and they return together at the end.
pub fn generate_bind_code(params: &[ActionParam]) -> (TokenStream2, Vec<TokenStream2>) {
    let main = asp_dot_rust_crate_path();
    let model_state = syn::Ident::new("__asp_model_state", proc_macro2::Span::mixed_site());
    let mut lets = Vec::new();
    let mut args = Vec::new();
    // The parameters whose value is an `Option` until all of them are bound.
    let mut bound = Vec::new();

    for param in params {
        let name = &param.name;
        args.push(quote! { #name });
        let name_lit = param.bind.name.as_ref().map_or_else(|| name.unraw().to_string(), syn::LitStr::value);
        let wrapper = &param.wrapper;
        // Put the generated binder call on the parameter type, so a rejected type is reported there and not on `#[controller_route]`.
        let span = wrapper.span();
        let (call, default_arg) = match param.bind.default_value() {
            Some(default) => (quote_spanned!(span=> bind_with_default), quote!(, ::core::option::Option::Some(|| #default))),
            None => (quote_spanned!(span=> bind), TokenStream2::new()),
        };
        let bind_expr = match param.kind {
            BinderKind::CancellationToken => {
                lets.push(quote_spanned! { span=> let #name = self.http_context.request_aborted.clone(); });
                continue;
            }
            BinderKind::FromRoute | BinderKind::FromQuery => {
                quote_spanned! { span=> <#wrapper>::#call(#name_lit, &self.http_context #default_arg) }
            }
            BinderKind::FromBody | BinderKind::FromForm => {
                quote_spanned! { span=> <#wrapper>::#call(#name_lit, &mut self.http_context #default_arg).await }
            }
            BinderKind::Body | BinderKind::Form => {
                quote_spanned! { span=> <#wrapper>::bind(&mut self.http_context).await }
            }
        };
        bound.push(name);

        if matches!(param.kind, BinderKind::Body | BinderKind::Form) {
            lets.push(quote_spanned! { span=>
                let #name = {
                    #[allow(unused_imports)]
                    use #main::controller::{action_params::BindSerdeBody as _, validation::SkipValidation as _};
                    let bound = #bind_expr;
                    let bound = #model_state.accept(bound, &self.http_context)?;
                    if let ::core::option::Option::Some(bound) = &bound {
                        let checked = #main::controller::validation::ValidationCheck(&bound.0).check();
                        #model_state.accept(checked.map_err(#main::controller::BindError::Validation), &self.http_context)?;
                    }
                    bound
                };
            });
            continue;
        }

        lets.push(quote! {
            let #name = #bind_expr;
            let #name = #model_state.accept(#name, &self.http_context)?;
        });
        let check = param.validation.as_ref().map(|rule| rule.check(name, &name_lit, &model_state));
        if param.bind.default.is_some() {
            // The binder also tells if it used the default.
            let defaulted = syn::Ident::new("__asp_used_default", proc_macro2::Span::mixed_site());
            let skips_default = param.bind.validate_default.as_ref().is_some_and(|flag| !flag.value);
            if let Some(check) = check {
                let check = if skips_default { quote! { if !*#defaulted { #check } } } else { check };
                lets.push(quote! {
                    #[allow(unused_variables)]
                    if let ::core::option::Option::Some((#name, #defaulted)) = &#name { #check }
                });
            }
            lets.push(quote! { let #name = #name.map(|(value, _)| value); });
        } else if let Some(check) = check {
            lets.push(quote! { if let ::core::option::Option::Some(#name) = &#name { #check } });
        }
    }

    if bound.is_empty() {
        return (quote! { #(#lets)* }, args);
    }
    let lets = quote! {
        let mut #model_state = #main::controller::ModelState::default();
        #(#lets)*
        let (true, #(::core::option::Option::Some(#bound)),*) = (#model_state.is_valid(), #(#bound),*) else {
            return ::core::result::Result::Err(#main::controller::RoutingError::InvalidModel(#model_state));
        };
    };
    (lets, args)
}

/// `ActionRoute` calls that document the parameters in the OpenAPI document: route and query
/// parameters, the body or form fields, or the whole body. A type without `JsonSchema` gets an empty schema.
pub fn generate_doc_calls(params: &[ActionParam]) -> Vec<TokenStream2> {
    let main = asp_dot_rust_crate_path();
    let doc = quote!(#main::controller::openapi);
    params
        .iter()
        .filter(|param| param.kind != BinderKind::CancellationToken)
        .filter_map(|param| {
            let wrapper_name = type_name(&param.wrapper)?.to_string();
            let inner = extract_wrapper_inner(&param.wrapper, &wrapper_name)?;
            // FromOptionQuery<T> and FromQuery<Option<T>> are optional, the schema is the one of T.
            let (inner, optional) = match extract_wrapper_inner(&inner, "Option") {
                Some(value) => (value, true),
                None => (inner, wrapper_name.starts_with("FromOption")),
            };
            let required = !optional && param.bind.default.is_none();
            let name = param.bind.name.as_ref().map_or_else(|| param.name.unraw().to_string(), syn::LitStr::value);
            let schema = quote! {{
                #[allow(unused_imports)]
                use #doc::{SchemaFallback as _, SchemaFromJsonSchema as _};
                (&&#doc::SchemaOf::<#inner>::new()).schema()
            }};
            Some(match param.kind {
                BinderKind::FromRoute => quote! { .with_parameter(#doc::ParameterDoc::new(#name, #doc::ParameterLocation::Path, true, #schema)) },
                BinderKind::FromQuery => quote! { .with_parameter(#doc::ParameterDoc::new(#name, #doc::ParameterLocation::Query, #required, #schema)) },
                BinderKind::FromBody => quote! { .with_body_field(#doc::BodyEncoding::Serialized, #name, #required, #schema) },
                BinderKind::FromForm => quote! { .with_body_field(#doc::BodyEncoding::Form, #name, #required, #schema) },
                BinderKind::Body => quote! { .with_request_body(#doc::BodyEncoding::Serialized, #required, #schema) },
                BinderKind::Form => quote! { .with_request_body(#doc::BodyEncoding::Form, #required, #schema) },
                BinderKind::CancellationToken => return None,
            })
        })
        .collect()
}
