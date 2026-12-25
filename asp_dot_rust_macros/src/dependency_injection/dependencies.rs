use proc_macro2::TokenStream;
use quote::quote;
use syn::{Field, Type};

use super::flags::{DIOptions, get_di_flaged};
use crate::utils::{
    compiler_error::create_compiler_error, extract_type::{extract_wrapper_inner, is_trait_object, type_name},
};

/// `Serv<dyn Trait>` or `Servs<dyn Trait>`, optionally keyed.
struct TraitDependency {
    inner: Type,
    key: Option<String>,
    /// `Servs<dyn Trait>` takes every binding, `Serv<dyn Trait>` the last one
    all: bool,
}

impl TraitDependency {
    fn key_tokens(&self) -> TokenStream {
        match &self.key {
            Some(key) => quote! { Some(#key) },
            None => quote! { None },
        }
    }
}

#[derive(Default)]
pub(super) struct Dependencies {
    struct_services: Vec<Type>,
    traits_service: Vec<TraitDependency>,
    configurations: Vec<(Type, bool)>,
}

impl Dependencies {
    pub(super) fn resolve_field(&mut self, field: &Field) -> Result<(Option<TokenStream>, bool), proc_macro::TokenStream> {
        let allowed = DIOptions::Default | DIOptions::Key;
        let key = get_di_flaged(&field.attrs, DIOptions::Key, allowed)?;
        let expression = self.resolve(&field.ty, key)?;
        let is_default = expression.is_none() && get_di_flaged::<bool>(&field.attrs, DIOptions::Default, allowed)?;
        Ok((expression, is_default))
    }

    pub(super) fn resolve(&mut self, ty: &Type, key: Option<String>) -> Result<Option<TokenStream>, proc_macro::TokenStream> {
        let wrapper = type_name(ty).map(ToString::to_string).unwrap_or_default();
        let inner = extract_wrapper_inner(ty, &wrapper);
        let is_trait_wrapper = matches!(wrapper.as_str(), "Serv" | "Servs") && inner.as_ref().is_some_and(is_trait_object);
        if key.is_some() && !is_trait_wrapper {
            return Err(create_compiler_error(ty, "#[di(key = \"..\")] only supports Serv<dyn Trait> and Servs<dyn Trait>"));
        }
        let Some(inner) = inner else { return Ok(None) };
        if !is_trait_wrapper {
            if wrapper == "Servs" {
                return Err(create_compiler_error(ty, "Servs<T> only supports trait objects, use Servs<dyn Trait>"));
            }
        } else {
            let all = wrapper == "Servs";
            let expression = match (all, key.as_deref()) {
                (false, None) => quote! { service_scope.get_required_service::<#inner>().await },
                (false, Some(key)) => quote! { service_scope.get_required_keyed_service::<#inner>(#key).await },
                (true, None) => quote! { service_scope.get_services::<#inner>().await },
                (true, Some(key)) => quote! { service_scope.get_keyed_services::<#inner>(#key).await },
            };
            self.traits_service.push(TraitDependency { inner, key, all });
            return Ok(Some(expression));
        }
        let expression = match wrapper.as_str() {
            "Serv" => quote! { service_scope.get_required_service::<#inner>().await },
            "Cfg" | "CfgOption" => quote! { configuration_service.get::<#inner>().capture() },
            "CfgRequire" => quote! { configuration_service.get::<#inner>().capture().unwrap() },
            "CfgReload" => quote! { configuration_service.get::<#inner>() },
            _ => return Ok(None),
        };
        if wrapper == "Serv" {
            self.struct_services.push(inner);
        } else {
            self.configurations.push((inner, wrapper == "CfgRequire"));
        }
        Ok(Some(expression))
    }

    pub(super) fn configuration_binding(&self, main_crate: &TokenStream) -> TokenStream {
        if !self.configurations.is_empty() {
            quote! {
                let configuration_service = service_scope.get_required_service::<#main_crate::services::configuration::ConfigurationService>().await;
            }
        } else {
            TokenStream::new()
        }
    }

    pub(super) fn dependency_edges(&self, main_crate: &TokenStream) -> TokenStream {
        let struct_services = &self.struct_services;
        let configurations = self.configurations.iter().map(|(ty, require_value)| {
            quote! { #main_crate::dependency_injection::DependencyEdge::configuration::<#ty, #require_value>() }
        });
        let trait_services = self.traits_service.iter().map(|dependency| {
            let (inner, key, all) = (&dependency.inner, dependency.key_tokens(), dependency.all);
            quote! { #main_crate::dependency_injection::DependencyEdge::trait_service::<#inner>(#key, #all) }
        });
        quote! {
            vec![
                #(#main_crate::dependency_injection::DependencyEdge::service::<#struct_services>(),)* #(#trait_services,)*
                #(#configurations,)*
            ]
        }
    }

    pub(super) fn constructor_metadata(&self, main_crate: &TokenStream) -> TokenStream {
        let item = self.dependency_edges(main_crate);
        quote! {
            fn dependencies() -> #main_crate::dependency_injection::Dependency {
                #main_crate::dependency_injection::Dependency { constructor: #item, ..Default::default() }
            }
        }
    }
}
