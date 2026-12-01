use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::{FnArg, ImplItem, ItemImpl, Signature};

use super::{
    dependencies::Dependencies,
    flags::{ConstructorInjectOptions, DIOptions, get_di_flaged},
};
use crate::utils::{
    compiler_error::{create_compiler_error, token_type_to_string},
    extract_type::{get_exact_type, type_name},
    r#fn::find_fn,
};

pub(super) struct Constructor {
    pub(super) trait_name: syn::Ident,
    pub(super) parameters: TokenStream2,
    pub(super) scope_binding: TokenStream2,
    pub(super) extra_argument: Option<ExtraArgument>,
    pub(super) options: ConstructorInjectOptions,
}

pub(super) struct ExtraArgument {
    pub(super) name: &'static str,
    pub(super) value: TokenStream2,
    pub(super) rejected_type: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct InjectedArguments {
    pub(super) dependencies: Dependencies,
    pub(super) bindings: Vec<TokenStream2>,
    pub(super) values: Vec<TokenStream2>,
}

impl InjectedArguments {
    pub(super) fn resolve<'a>(signature: &Signature, inputs: impl Iterator<Item = &'a FnArg>, extra: Option<ExtraArgument>) -> Result<Self, TokenStream> {
        let mut arguments = Self::default();
        let mut has_extra = false;
        for (index, input) in inputs.enumerate() {
            let FnArg::Typed(parameter) = input else {
                return Err(create_compiler_error(input, "fn `new` must be an associated function"));
            };
            let ty = &parameter.ty;
            let key = get_di_flaged(&parameter.attrs, DIOptions::Key, DIOptions::Key)?;
            let expression = arguments.dependencies.resolve(ty, key)?;
            if let Some(ExtraArgument { name, value, .. }) = &extra
                && type_name(ty).is_some_and(|ident| ident == *name)
            {
                if has_extra {
                    return Err(create_compiler_error(ty, format!("`{name}` can only be injected once")));
                }
                has_extra = true;
                arguments.values.push(value.clone());
            } else if let Some(expression) = expression {
                let name = format_ident!("__di_arg{index}", span = Span::mixed_site());
                arguments.bindings.push(quote! { let #name = #expression; });
                arguments.values.push(quote! { #name });
            } else {
                if let Some(ExtraArgument {
                    name, rejected_type: Some(rejected), ..
                }) = &extra
                    && type_name(get_exact_type(ty)).is_some_and(|ident| ident == *rejected)
                {
                    return Err(create_compiler_error(ty, format!("Can't inject {rejected}, use {name} instead")));
                }
                let allowed_extra = extra.as_ref().map_or(String::new(), |argument| format!("{}, ", argument.name));
                let found = token_type_to_string(ty);
                return Err(create_compiler_error(
                    ty,
                    format!(
                        "Parameter of `{}` must be {allowed_extra}Serv<T>, Servs<dyn Trait>, CfgOption<T>, CfgRequire<T> or CfgReload<T>, found: {found}",
                        signature.ident
                    ),
                ));
            }
        }
        if let Some(ExtraArgument { name, .. }) = extra
            && !has_extra
        {
            return Err(create_compiler_error(signature, format!("fn `{}` must take `{name}`", signature.ident)));
        }
        Ok(arguments)
    }
}

/// The impl block to emit: `#[di(..)]` on parameters is consumed by the macro and must not reach the compiler.
pub(super) fn without_di_attributes(input: &ItemImpl, middleware: bool, main_crate: &TokenStream2) -> TokenStream2 {
    let mut output = input.clone();
    let mut doc_imports = TokenStream2::new();
    for item in &mut output.items {
        if let ImplItem::Fn(function) = item {
            let skip = if function.sig.ident == "new" {
                0
            } else if middleware && function.sig.ident == "invoke_async" {
                2
            } else {
                continue;
            };
            for argument in function.sig.inputs.iter_mut().skip(skip) {
                if let FnArg::Typed(parameter) = argument {
                    parameter.attrs.retain(|attribute| {
                        if attribute.path().is_ident("di") {
                            // Preserve the source span on a macro reference for rust-analyzer hover.
                            let di = attribute.path();
                            doc_imports.extend(quote! {
                                #[allow(unused_imports)]
                                use #main_crate::macros::#di as _;
                            });
                            return false;
                        }
                        true
                    });
                }
            }
        }
    }
    quote! { #output #doc_imports }
}

pub(super) fn expand_constructor(input: &ItemImpl, constructor: Constructor, main_crate: &TokenStream2) -> Result<TokenStream2, TokenStream> {
    let Constructor {
        trait_name,
        parameters,
        scope_binding,
        extra_argument,
        options,
    } = constructor;
    let self_ty = &input.self_ty;
    let Some(new) = find_fn(input, "new") else {
        if options.contains(ConstructorInjectOptions::OPTIONAL) {
            return Ok(TokenStream2::new());
        }
        return Err(create_compiler_error(self_ty, "impl block must have fn `new`"));
    };

    let await_call = if new.sig.asyncness.is_some() {
        if !options.contains(ConstructorInjectOptions::ALLOW_ASYNC) {
            return Err(create_compiler_error(&new.sig, "fn `new` cannot be async"));
        }
        quote! { .await }
    } else {
        TokenStream2::new()
    };
    let InjectedArguments { dependencies, bindings, values } = InjectedArguments::resolve(&new.sig, new.sig.inputs.iter(), extra_argument)?;
    let configuration = dependencies.configuration_binding(main_crate);
    let metadata = if options.contains(ConstructorInjectOptions::CONTROLLER_DEPENDENCIES) {
        dependencies.request_metadata(main_crate, &format_ident!("constructor_dependencies"))
    } else {
        TokenStream2::new()
    };
    let registration = if options.contains(ConstructorInjectOptions::REGISTER_DEPENDENCIES) {
        dependencies.register(main_crate, self_ty)
    } else {
        TokenStream2::new()
    };
    let (impl_generics, _, where_clause) = input.generics.split_for_impl();
    // Finish borrowing the scope before moving any constructor arguments.
    Ok(quote! {
        #[#main_crate::third_party::async_trait::async_trait]
        impl #impl_generics #main_crate::dependency_injection::#trait_name for #self_ty #where_clause {
            #metadata
            async fn inject(#parameters) -> Self {
                #scope_binding
                #configuration
                #(#bindings)*
                Self::new(#(#values),*) #await_call
            }
        }
        #registration
    })
}
