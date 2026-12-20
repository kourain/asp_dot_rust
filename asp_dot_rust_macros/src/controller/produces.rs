//! `#[produces(status)]` and `#[produces(status, Type)]`: the responses of an action in the OpenAPI document.

use proc_macro::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{Attribute, Expr, ExprLit, ItemImpl, Lit, Token, Type};

use crate::controller::attribute::attr_named;
use crate::utils::compiler_error::{create_compiler_error, create_compiler_error_from_token_stream};
use crate::utils::find_crate::asp_dot_rust_crate_path;

pub(crate) struct Produces {
    status: Expr,
    body: Option<Type>,
}

impl Parse for Produces {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let status: Expr = input.parse()?;
        let body = if input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() { Some(input.parse()?) } else { None };
        input.parse::<Option<Token![,]>>()?;
        Ok(Self { status, body })
    }
}

impl Produces {
    /// The status when it is an integer literal, checked at compile time. Other expressions are checked at startup.
    fn literal_status(&self) -> Option<u16> {
        match &self.status {
            Expr::Lit(ExprLit { lit: Lit::Int(int), .. }) => int.base10_parse().ok(),
            _ => None,
        }
    }
}

pub(crate) fn is_produces_attr(attr: &Attribute) -> bool {
    attr_named(attr, "produces")
}

/// The `#[produces]` of a controller impl or an action, in order. A literal status can be declared once.
pub(crate) fn parse_produces(attrs: &[Attribute], owner: &str) -> Result<Vec<Produces>, TokenStream> {
    let mut list: Vec<Produces> = Vec::new();
    for attr in attrs.iter().filter(|attr| is_produces_attr(attr)) {
        let produces: Produces = attr
            .parse_args()
            .map_err(|_| create_compiler_error(attr, format!("Invalid #[produces(...)] on {owner}, expected #[produces(status)] or #[produces(status, Type)]")))?;
        if let Some(status) = produces.literal_status() {
            if !(100..=599).contains(&status) {
                return Err(create_compiler_error(&produces.status, format!("#[produces] status {status} on {owner} is not an HTTP status code between 100 and 599")));
            }
            if list.iter().any(|existing| existing.literal_status() == Some(status)) {
                return Err(create_compiler_error(attr, format!("Status {status} is declared twice with #[produces] on {owner}")));
            }
        }
        list.push(produces);
    }
    Ok(list)
}

/// `.with_produces(...)` calls for an action: the controller ones first, so the action replaces a status it declares again.
pub(crate) fn produces_calls(impl_produces: &[Produces], method_produces: &[Produces]) -> Vec<proc_macro2::TokenStream> {
    let main_crate_path = asp_dot_rust_crate_path();
    impl_produces
        .iter()
        .chain(method_produces)
        .map(|produces| {
            let status = &produces.status;
            let status = quote! { { let status: u16 = #status; status } };
            let response = match &produces.body {
                Some(body) => quote! { #main_crate_path::controller::openapi::ProducesResponse::of::<#body>(#status) },
                None => quote! { #main_crate_path::controller::openapi::ProducesResponse::empty(#status) },
            };
            quote! { .with_produces(#response) }
        })
        .collect()
}

/// Body of the `#[produces]` macro: `#[controller_route]` reads and removes it. On an action it is left as is.
/// On an impl it was written above `#[controller_route]`, which would have dropped it, so it is an error.
pub(crate) fn produces(args: TokenStream, item: TokenStream) -> TokenStream {
    if let Err(error) = syn::parse::<Produces>(args.clone()) {
        return error.into_compile_error().into();
    }
    if syn::parse::<ItemImpl>(item.clone()).is_ok() {
        return create_compiler_error_from_token_stream(&args, "#[produces(...)] on a controller impl must be written below #[controller_route], not above it");
    }
    item
}
