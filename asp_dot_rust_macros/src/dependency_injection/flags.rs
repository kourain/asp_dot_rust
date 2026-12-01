use bitflags::bitflags;
use proc_macro::TokenStream;
use quote::ToTokens;
use syn::{Attribute, LitStr};

bitflags! {
    #[derive(Clone, Copy, PartialEq)]
    pub(super) struct DIOptions: u8 {
        /// marker this field use Default::default() on constructor
        /// #[di(default)]
        const Default                  = 0b0001;
        /// marker this service resolved by dependency inject with this key
        /// #[di(key = "example_key")]
        const Key                      = 0b0010;
        /// ```no_run
        /// #[derive(asp_dot_rust::macros::DependencyInjectableController)]
        /// #[di(ignore_missing_http_context)]
        /// struct HomeController {}
        /// ```
        const IgnoreMissingHttpContext = 0b0100;
    }
}

pub(super) trait DIFlagValue: Default {
    fn read(value: Option<LitStr>) -> Self;
}

impl DIFlagValue for bool {
    fn read(_: Option<LitStr>) -> Self {
        true
    }
}

impl DIFlagValue for Option<String> {
    fn read(value: Option<LitStr>) -> Self {
        value.map(|literal| literal.value())
    }
}

pub(super) fn get_di_flaged<T: DIFlagValue>(di_span: &[Attribute], flag_name: DIOptions, allowed_flag: DIOptions) -> Result<T, TokenStream> {
    let mut result = T::default();
    for attr in di_span.iter().filter(|attr| attr.path().is_ident("di")) {
        attr.parse_nested_meta(|meta| {
            let flag = if meta.path.is_ident("default") {
                DIOptions::Default
            } else if meta.path.is_ident("key") {
                DIOptions::Key
            } else if meta.path.is_ident("ignore_missing_http_context") {
                DIOptions::IgnoreMissingHttpContext
            } else {
                DIOptions::empty()
            };
            if flag.is_empty() || !allowed_flag.contains(flag) {
                return Err(meta.error(format!("di option take unsupported keyword: {}", meta.path.to_token_stream())));
            }
            let value = if flag == DIOptions::Key { Some(meta.value()?.parse()?) } else { None };
            if flag == flag_name {
                result = T::read(value);
            }
            Ok(())
        })
        .map_err(|error| TokenStream::from(error.into_compile_error()))?;
    }
    Ok(result)
}

bitflags! {
    pub(super) struct ConstructorInjectOptions: u8 {
        const OPTIONAL              = 0b0001;
        const ALLOW_ASYNC           = 0b0010;
        const CONTROLLER_DEPENDENCIES   = 0b0100;
        const REGISTER_DEPENDENCIES = 0b1000;
    }
}
