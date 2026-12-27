use proc_macro::TokenStream;
use proc_macro2::{Group, Span, TokenStream as TokenStream2, TokenTree};
use quote::{ToTokens, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Attribute, Expr, ExprLit, ImplItem, ItemImpl, Lit, LitStr, Meta, Token, parse::ParseStream, parse_macro_input, punctuated::Punctuated};

use crate::controller::action_params::{generate_bind_code, generate_doc_calls, parse_action_params};
use crate::controller::attribute::{attr_name, attr_named, attr_path_named, is_attr_attr, merged_attribute_calls, parse_attr_entries};
use crate::controller::produces::{is_produces_attr, parse_produces, produces_calls};
use crate::utils::compiler_error::create_compiler_error;
use crate::utils::find_crate::asp_dot_rust_crate_path;
use crate::utils::macros::{ok_or_error, some_or_error};

const HTTP_METHODS: [&str; 8] = ["get", "post", "put", "delete", "patch", "options", "head", "query"];

fn is_route_path(path: &syn::Path) -> bool {
    attr_path_named(path, "route") || HTTP_METHODS.iter().any(|method| attr_path_named(path, method))
}

fn check_conditional_routes(meta: &Meta) -> syn::Result<()> {
    if !meta.path().is_ident("cfg_attr") {
        return Ok(());
    }
    meta.require_list()?.parse_args_with(|input: ParseStream| {
        let _: Expr = input.parse()?;
        input.parse::<Token![,]>()?;
        for nested in Punctuated::<Meta, Token![,]>::parse_terminated(input)? {
            if is_route_path(nested.path()) {
                return Err(syn::Error::new_spanned(
                    nested,
                    "route attributes inside #[cfg_attr(...)] are unsupported. Place #[cfg(...)] and the route attribute directly on the action",
                ));
            }
            check_conditional_routes(&nested)?;
        }
        Ok(())
    })
}

/// A name without a path is always taken as the macro of this crate, so say how to leave a macro of another crate alone.
fn bare_name_hint(attr: &Attribute) -> String {
    let segments = &attr.path().segments;
    if segments.len() != 1 {
        return String::new();
    }
    let name = &segments[0].ident;
    format!(". A name without a path is taken as the macro of this crate. If `{name}` is a macro of another crate, write its full path (for example `#[other_crate::{name}(...)]`) so that #[controller_route] leaves it alone")
}

fn is_http_method(method: impl AsRef<str>) -> bool {
    let method = method.as_ref();
    method.eq_ignore_ascii_case("connect") || HTTP_METHODS.iter().any(|m| m.eq_ignore_ascii_case(method))
}

fn lit_str_from_expr(expr: &Expr) -> Option<LitStr> {
    match expr {
        Expr::Lit(ExprLit { lit: Lit::Str(value), .. }) => Some(value.clone()),
        _ => None,
    }
}
fn list_lit_str_from_expr(expr: &Expr) -> Option<Vec<LitStr>> {
    if let Expr::Array(array) = expr {
        let mut result = Vec::new();
        for elem in &array.elems {
            if let Expr::Lit(ExprLit { lit: Lit::Str(value), .. }) = elem {
                result.push(value.clone());
            } else {
                return None;
            }
        }
        Some(result)
    } else {
        None
    }
}

fn unexpected_route_argument(values: &Punctuated<Expr, Token![,]>) -> Option<String> {
    values.iter().nth(2).map(|_| "#[route(...)] accepts exactly two arguments: HTTP methods and path".to_string())
}

/// Give every token of `tokens` the same `span`.
fn respan(tokens: TokenStream2, span: Span) -> TokenStream2 {
    tokens
        .into_iter()
        .map(|mut tree| {
            if let TokenTree::Group(group) = &tree {
                let mut respanned = Group::new(group.delimiter(), respan(group.stream(), span));
                respanned.set_span(span);
                tree = TokenTree::Group(respanned);
            } else {
                tree.set_span(span);
            }
            tree
        })
        .collect()
}

struct RouteRegistration {
    self_ty: syn::Type,
    root_route: LitStr,
    registrations: Vec<proc_macro2::TokenStream>,
    match_route: Vec<proc_macro2::TokenStream>,
}
impl RouteRegistration {
    fn push_route_registration(
        &mut self,
        method_name_lit: &LitStr,
        http_method: Vec<LitStr>,
        path_lit: &LitStr,
        attributes: &[proc_macro2::TokenStream],
        other_attrs: &[&Attribute],
        route_attr: &Attribute,
    ) {
        let main_crate_path = asp_dot_rust_crate_path();
        let span = route_attr.span();
        let mut self_ty = self.self_ty.to_token_stream();
        let mut root_route = self.root_route.to_token_stream();
        let mut attributes = attributes.to_vec();
        if !other_attrs.is_empty() {
            // This block is under `#[cfg]`. An IDE reports it as inactive code over the range
            // of all its tokens, so none of them may come from outside the disabled action:
            // the controller type and the impl level `#[attr]`s sit in the impl header.
            self_ty = respan(self_ty, span);
            root_route = respan(root_route, span);
            attributes = attributes.into_iter().map(|attribute| respan(attribute, span)).collect();
        }
        let action_route = quote! {
            #main_crate_path::controller::ActionRoute::new(
                #method_name_lit,
                vec![#(#http_method),*],
                #path_lit,
            ) #(#attributes)*
        };
        self.registrations.push(quote_spanned! {span=>
            #(#other_attrs)*
            {
                let action_route = #action_route;
                routing_registry.add_controller_route::<#self_ty>(
                    #root_route,
                    action_route,
                );
            }
        });
    }

    fn push_match_route(
        &mut self,
        method_name_lit: &LitStr,
        method_name: &syn::Ident,
        sig: &syn::Signature,
        bind_lets: proc_macro2::TokenStream,
        bind_args: &[proc_macro2::TokenStream],
        cfg_attrs: &[&Attribute],
    ) {
        let main_crate_path = asp_dot_rust_crate_path();
        let await_call = sig.asyncness.map(|_| quote!(.await));
        let returns_unit = match &sig.output {
            syn::ReturnType::Default => true,
            syn::ReturnType::Type(_, ty) => matches!(ty.as_ref(), syn::Type::Tuple(tuple) if tuple.elems.is_empty()),
        };
        // A result explicitly borrowing a shared receiver must finish writing
        // while the controller is still alive.
        let borrowed = sig.receiver().is_some_and(|r| r.mutability.is_none())
            && matches!(&sig.output, syn::ReturnType::Type(_, ty) if borrows_receiver(ty));
        let invoke = if returns_unit {
            quote! {
                self.#method_name(#(#bind_args),*) #await_call;
                ::core::result::Result::Ok(::core::option::Option::None)
            }
        } else if borrowed {
            quote! {
                #main_crate_path::controller::write_borrowed_result(
                    self, |controller| &mut controller.http_context,
                    move |controller| ::std::boxed::Box::pin(async move {
                        #main_crate_path::controller::IntoActionResult::into_action_result(
                            controller.#method_name(#(#bind_args),*) #await_call
                        )
                    })
                ).await?;
                ::core::result::Result::Ok(::core::option::Option::None)
            }
        } else {
            quote! {
                #main_crate_path::controller::IntoActionResult::into_action_result(
                    self.#method_name(#(#bind_args),*) #await_call
                ).map(::core::option::Option::Some)
            }
        };

        self.match_route.push(quote! {
            #(#cfg_attrs)*
            #method_name_lit => {
                #bind_lets
                #invoke
            }
        });
    }
}

// Rust 2024 opaque returns capture the receiver by default, including inside AspResult.
fn set_action_lifetime(ty: &mut syn::Type) {
    match ty {
        syn::Type::ImplTrait(opaque) if !opaque.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Lifetime(_))) => {
            opaque.bounds.push(syn::parse_quote!('static));
        }
        syn::Type::Path(path) => {
            if let Some(segment) = path.path.segments.last_mut()
                && (segment.ident == "AspResult" || segment.ident == "Result")
                && let syn::PathArguments::AngleBracketed(args) = &mut segment.arguments
                && let Some(syn::GenericArgument::Type(ok)) = args.args.first_mut()
            {
                set_action_lifetime(ok);
            }
        }
        _ => {}
    }
}

fn borrows_receiver(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(_) => true,
        syn::Type::ImplTrait(t) => t.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Lifetime(l) if l.ident != "static")),
        syn::Type::TraitObject(t) => t.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Lifetime(l) if l.ident != "static")),
        syn::Type::Path(t) => t.path.segments.iter().any(|segment| {
            matches!(&segment.arguments, syn::PathArguments::AngleBracketed(args) if args.args.iter().any(|arg| match arg {
                syn::GenericArgument::Lifetime(l) => l.ident != "static",
                syn::GenericArgument::Type(ty) => borrows_receiver(ty),
                _ => false,
            }))
        }),
        _ => false,
    }
}

pub(crate) fn controller_route(args: TokenStream, item: TokenStream) -> TokenStream {
    let main_crate_path = asp_dot_rust_crate_path();
    let root_route = parse_macro_input!(args as Option<LitStr>).unwrap_or_else(|| LitStr::new("", proc_macro2::Span::call_site()));
    let mut input_impl = parse_macro_input!(item as ItemImpl);
    let self_ty = input_impl.self_ty.as_ref();
    let impl_entries = match parse_attr_entries(&input_impl.attrs, "the controller impl") {
        Ok(entries) => entries,
        Err(error) => return error,
    };
    let impl_produces = match parse_produces(&input_impl.attrs, "the controller impl") {
        Ok(produces) => produces,
        Err(error) => return error,
    };
    let mut route_registration = RouteRegistration {
        match_route: Vec::new(),
        registrations: Vec::new(),
        root_route: root_route,
        self_ty: self_ty.clone(),
    };
    // Attribute macros disappear after expansion. Keep their source identifiers on
    // macro references so IDEs can resolve hover independently of registration spans.
    let mut attribute_names: Vec<_> = input_impl.attrs.iter()
        .filter(|attr| is_attr_attr(attr) || is_produces_attr(attr) || attr_named(attr, "controller_inject"))
        .filter_map(|attr| attr_name(attr).cloned())
        .collect();
    for impl_item in &mut input_impl.items {
        let ImplItem::Fn(impl_method) = impl_item else {
            continue;
        };

        let method_name = &impl_method.sig.ident;
        for attr in &impl_method.attrs {
            if let Err(error) = check_conditional_routes(&attr.meta) {
                return error.into_compile_error().into();
            }
        }
        attribute_names.extend(impl_method.attrs.iter()
            .filter(|attr| is_route_path(attr.path()) || is_attr_attr(attr) || is_produces_attr(attr))
            .filter_map(|attr| attr_name(attr).cloned()));
        let method_name_lit = LitStr::new(&method_name.to_string(), method_name.span());
        let cfg_attrs: Vec<_> = impl_method.attrs.iter().filter(|attr| attr.path().is_ident("cfg")).collect();
        // TODO: change to all attrs
        let method_entries = match parse_attr_entries(&impl_method.attrs, &format!("`{}`", method_name)) {
            Ok(entries) => entries,
            Err(error) => return error,
        };
        let method_produces = match parse_produces(&impl_method.attrs, &format!("`{}`", method_name)) {
            Ok(produces) => produces,
            Err(error) => return error,
        };
        let mut attribute_calls = merged_attribute_calls(&impl_entries, &method_entries);
        attribute_calls.extend(produces_calls(&impl_produces, &method_produces));
        // The parameters are documented on each route, so they are read before the routes are registered.
        let params = if impl_method.attrs.iter().any(|attr| is_route_path(attr.path())) {
            if &method_name.to_string() == "new" {
                return create_compiler_error(method_name, "fn `new` is DependencyInjectFn, cann't use as a route");
            }
            match parse_action_params(&mut impl_method.sig.inputs, method_name) {
                Ok(params) => params,
                Err(error) => return error,
            }
        } else {
            Vec::new()
        };
        attribute_calls.extend(generate_doc_calls(&params));
        let mut is_route = false;

        for attr in impl_method.attrs.iter().filter(|attr| is_route_path(attr.path())) {
            let route_ident = attr.path().segments.last().unwrap().ident.to_string();
            is_route = true;
            if route_ident == "route" {
                let values = ok_or_error!(
                    attr.parse_args_with(Punctuated::<Expr, Token![,]>::parse_terminated),
                    attr,
                    format!("Invalid #[route(...)] on `{}`{}", method_name, bare_name_hint(attr))
                );

                if let Some(error) = unexpected_route_argument(&values) {
                    return create_compiler_error(attr, error);
                }

                let mut route_iter = values.iter();
                let method_expr = some_or_error!(route_iter.next(), attr, "Missing HTTP method or path in #[route]");
                let path_expr = some_or_error!(route_iter.next(), attr, "Missing route method or path in #[route]");

                let method_lit = some_or_error!(
                    list_lit_str_from_expr(method_expr),
                    attr,
                    format!("HTTP method in #[route] must be a string literal on `{}`", method_name)
                );
                for method in method_lit.iter() {
                    let method_str = method.token().to_string();
                    if is_http_method(method_str.trim_matches('"')) == false {
                        return create_compiler_error(attr, format!("Invalid HTTP method `{}` in #[route] on `{}`", method_str, method_name));
                    }
                }

                let path_lit = some_or_error!(lit_str_from_expr(path_expr), attr, format!("Route path in #[route] must be a string literal on `{}`", method_name));
                route_registration.push_route_registration(&method_name_lit, method_lit, &path_lit, &attribute_calls, &cfg_attrs, attr);
            } else {
                let path_lit: LitStr = ok_or_error!(attr.parse_args(), attr, format!("Invalid #[{}(...)] on `{}`{}", route_ident, method_name, bare_name_hint(attr)));
                let http_method_string = route_ident.to_uppercase();
                let http_method = LitStr::new(&http_method_string, attr.span());
                route_registration.push_route_registration(&method_name_lit, vec![http_method], &path_lit, &attribute_calls, &cfg_attrs, attr);
            };
        }
        if is_route {
            let (bind_lets, bind_args) = generate_bind_code(&params);
            route_registration.push_match_route(&method_name_lit, method_name, &impl_method.sig, bind_lets, &bind_args, &cfg_attrs);
            if let syn::ReturnType::Type(_, ty) = &mut impl_method.sig.output {
                set_action_lifetime(ty);
            }
        }
    }

    // the #[attr] and #[produces] of the impl are consumed here, left in the output they would expand on the impl and fail
    input_impl.attrs.retain(|attr| !is_attr_attr(attr) && !is_produces_attr(attr));

    let match_routes = route_registration.match_route;
    let action_route_registrations = route_registration.registrations;
    let expanded = quote! {
        #input_impl
        #[#main_crate_path::third_party::async_trait::async_trait]
        impl #main_crate_path::controller::Controller for #self_ty {
            async fn routing(&mut self, method_name: &'static str) -> ::core::result::Result<
                ::core::option::Option<::std::boxed::Box<dyn #main_crate_path::controller::ActionResult>>,
                #main_crate_path::controller::RoutingError,
            > {
                match method_name {
                    #(#match_routes)*
                    _ => ::core::result::Result::Err(#main_crate_path::controller::RoutingError::ActionNotFound),
                }
            }
        }

        const _: () = {
            // One import per controller or action attribute (e.g. #[controller_inject], #[get], #[attr]).
            #(#[allow(unused_imports)] use #main_crate_path::macros::#attribute_names as _;)*
            fn register_routes(routing_registry: &mut #main_crate_path::services::routing::RoutingServiceBuilder) {
                routing_registry.register_controller_type::<#self_ty>();
                #(#action_route_registrations)*
            }
            #main_crate_path::third_party::inventory::submit! {
                #main_crate_path::services::routing::ControllerBootstrapRegistration {
                    bootstrap: register_routes,
                }
            }
        };
    };

    expanded.into()
}
