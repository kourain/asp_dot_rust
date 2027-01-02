//! `#[derive(Validate)]`: the rules of `#[validate(...)]` on the fields of a DTO.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::{Attribute, Data, DeriveInput, Expr, ExprLit, Field, Fields, Ident, Lit, Meta, Token, ext::IdentExt, punctuated::Punctuated, spanned::Spanned};

use super::validation::FieldRule;
use crate::utils::find_crate::asp_dot_rust_crate_path;

type MetaItems = Punctuated<Meta, Token![,]>;

pub(crate) fn derive_validate(input: &DeriveInput) -> syn::Result<TokenStream> {
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(&input.ident, "#[derive(Validate)] only supports structs"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(&input.ident, "#[derive(Validate)] requires named fields"));
    };
    let main = asp_dot_rust_crate_path();
    let model_state = Ident::new("__asp_model_state", Span::mixed_site());
    let rename_all = serde_name(&input.attrs, "rename_all");

    let mut checks = Vec::new();
    for field in &fields.named {
        check_field(field, rename_all.as_deref(), &model_state, &mut checks)?;
    }
    for meta in validate_items(&input.attrs)? {
        match &meta {
            Meta::NameValue(pair) if pair.path.is_ident("custom") => {
                let (custom, function) = (&pair.path, &pair.value);
                checks.push(quote_spanned! { function.span()=> #model_state.check(#main::controller::validation::#custom((#function)(self))); });
            }
            _ => return Err(syn::Error::new_spanned(meta, "expected `custom = function` on a struct, other rules belong on its fields")),
        }
    }

    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics #main::controller::Validate for #ident #ty_generics #where_clause {
            fn validate(&self) -> ::core::result::Result<(), #main::controller::ValidationError> {
                #[allow(unused_imports)]
                use #main::controller::validation::RequiredFieldValue as _;
                #[allow(unused_mut)]
                let mut #model_state = #main::controller::ModelState::default();
                #(#checks)*
                #model_state.into_result()
            }
        }
    })
}

fn check_field(field: &Field, rename_all: Option<&str>, model_state: &Ident, checks: &mut Vec<TokenStream>) -> syn::Result<()> {
    let main = asp_dot_rust_crate_path();
    let ident = field.ident.as_ref().expect("the fields are named");
    let name = serde_name(&field.attrs, "rename").unwrap_or_else(|| rename(&ident.unraw().to_string(), rename_all));
    for meta in validate_items(&field.attrs)? {
        match &meta {
            Meta::Path(path) if path.is_ident("nested") => {
                // The fields of a flattened model belong to this one.
                let (nested, path) = (path, if is_flattened(&field.attrs) { "" } else { &name });
                checks.push(quote_spanned! { field.ty.span()=>
                    #main::controller::validation::ValidateNested::#nested(&self.#ident, #path, &mut #model_state);
                });
            }
            Meta::List(list) => {
                // A value of the wrong type is reported at its field.
                let value = Ident::new("__asp_value", Span::mixed_site().located_at(field.ty.span()));
                let rule = FieldRule::parse(list)?.call(&value, &name);
                checks.push(quote! {
                    if let ::core::option::Option::Some(#value) = #main::controller::validation::FieldValue(&self.#ident).present() {
                        #model_state.check(#rule);
                    }
                });
            }
            _ => return Err(syn::Error::new_spanned(meta, "expected a rule such as `length(1, 80)`, or `nested`")),
        }
    }
    Ok(())
}

/// The comma separated items of every `#[validate(...)]`.
fn validate_items(attrs: &[Attribute]) -> syn::Result<Vec<Meta>> {
    let mut items = Vec::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("validate")) {
        items.extend(attr.parse_args_with(MetaItems::parse_terminated)?);
    }
    Ok(items)
}

/// The items of every `#[serde(...)]`. serde reports the invalid ones.
fn serde_items(attrs: &[Attribute]) -> impl Iterator<Item = Meta> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
        .filter_map(|attr| attr.parse_args_with(MetaItems::parse_terminated).ok())
        .flatten()
}

fn is_flattened(attrs: &[Attribute]) -> bool {
    serde_items(attrs).any(|meta| meta.path().is_ident("flatten"))
}

/// The value of `#[serde(key = "value")]` or `#[serde(key(deserialize = "value"))]`.
fn serde_name(attrs: &[Attribute], key: &str) -> Option<String> {
    serde_items(attrs).filter(|meta| meta.path().is_ident(key)).find_map(|meta| match meta {
        Meta::NameValue(pair) => string(&pair.value),
        Meta::List(list) => list.parse_args_with(MetaItems::parse_terminated).ok()?.iter().find_map(|meta| match meta {
            Meta::NameValue(pair) if pair.path.is_ident("deserialize") => string(&pair.value),
            _ => None,
        }),
        Meta::Path(_) => None,
    })
}

fn string(value: &Expr) -> Option<String> {
    match value {
        Expr::Lit(ExprLit { lit: Lit::Str(text), .. }) => Some(text.value()),
        _ => None,
    }
}

/// Renames a field as `#[serde(rename_all = "...")]` does.
fn rename(field: &str, rule: Option<&str>) -> String {
    let pascal = || {
        field.split('_').fold(String::new(), |mut name, word| {
            let mut letters = word.chars();
            name.extend(letters.next().map(|first| first.to_ascii_uppercase()));
            name.push_str(letters.as_str());
            name
        })
    };
    match rule {
        Some("UPPERCASE" | "SCREAMING_SNAKE_CASE") => field.to_ascii_uppercase(),
        Some("PascalCase") => pascal(),
        Some("camelCase") => {
            let mut name = pascal();
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_lowercase();
            }
            name
        }
        Some("kebab-case") => field.replace('_', "-"),
        Some("SCREAMING-KEBAB-CASE") => field.to_ascii_uppercase().replace('_', "-"),
        _ => field.to_owned(),
    }
}
