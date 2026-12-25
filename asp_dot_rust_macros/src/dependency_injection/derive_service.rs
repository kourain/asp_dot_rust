use super::{dependencies::Dependencies, flags::{DIOptions, get_di_flaged}};
use crate::utils::compiler_error::create_compiler_error;
use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, parse_macro_input};

pub(crate) fn derive_injectable_service(item: TokenStream) -> TokenStream {
    let main_crate_path = crate::utils::find_crate::asp_dot_rust_crate_path();
    let input = parse_macro_input!(item as DeriveInput);
    if let Err(error) = get_di_flaged::<bool>(&input.attrs, DIOptions::empty(), DIOptions::empty()) {
        return error;
    }
    let ident = &input.ident;
    let ident_str = ident.to_string();
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let mut dependencies = Dependencies::default();

    let data = match &input.data {
        Data::Struct(s) => s,
        _ => return create_compiler_error(&input, "#[derive(DependencyInjectableService)] only supports structs"),
    };

    let named = match &data.fields {
        Fields::Named(f) => &f.named,
        Fields::Unit => {
            let registration = dependencies.constructor_metadata(&main_crate_path);
            return quote! {
                #[#main_crate_path::third_party::async_trait::async_trait]
                impl #impl_generics #main_crate_path::dependency_injection::DependencyInjectableService for #ident #ty_generics #where_clause {
                #registration
                    async fn inject(_service_scope: &#main_crate_path::services::service_provider::ServiceProviderScope) -> Self {
                        Self
                    }
                }

            }
            .into();
        }
        Fields::Unnamed(_) => {
            return create_compiler_error(
                &data.fields,
                "#[derive(DependencyInjectableService)] does not support tuple structs; use #[inject] on a hand-written `fn new` instead",
            );
        }
    };

    let mut field_inits = Vec::new();
    let mut field_warnings = Vec::new();

    for (field_index, field) in named.iter().enumerate() {
        let field_ident = field.ident.as_ref().unwrap();
        let (resolved, is_default_field) = match dependencies.resolve_field(field) {
            Ok(resolved) => resolved,
            Err(error) => return error,
        };
        if let Some(expression) = resolved {
            field_inits.push(quote! { #field_ident: #expression });
        } else {
            field_inits.push(quote! { #field_ident: Default::default() });
            if !is_default_field {
                // A deprecated marker emits a warning without rejecting the derive.
                let marker_name = syn::Ident::new(&format!("__di_default_field_marker_{}_{}", ident_str, field_index), field_ident.span());
                let warning_msg = format!(
                    "field `{}` on `{}` is not Serv<T>, CfgOption<T>, CfgRequire<T>, or CfgReload<T>; #[derive(DependencyInjectableService)] defaulted it via `Default::default()`. \
                    Mark it `#[di(default)]` if that is intended, or use #[inject] on a hand-written `fn new` if this field needs real construction.",
                    field_ident, ident_str
                );
                field_warnings.push(quote! {
                    #[deprecated(note = #warning_msg)]
                    #[allow(dead_code, non_snake_case)]
                    fn #marker_name() {}
                    #marker_name();
                });
            }
        }
    }

    let configuration = dependencies.configuration_binding(&main_crate_path);
    let registration = dependencies.constructor_metadata(&main_crate_path);
    quote! {
        #[#main_crate_path::third_party::async_trait::async_trait]
        impl #impl_generics #main_crate_path::dependency_injection::DependencyInjectableService for #ident #ty_generics #where_clause {
            #registration
            async fn inject(service_scope: &#main_crate_path::services::service_provider::ServiceProviderScope) -> Self {
                #configuration
                #(#field_warnings)*
                Self { #(#field_inits),* }
            }
        }

    }
    .into()
}
