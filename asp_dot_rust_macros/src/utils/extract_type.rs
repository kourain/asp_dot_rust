use syn::{Ident, Type};

pub fn type_name(ty: &Type) -> Option<&Ident> {
    match ty {
        Type::Path(path) => path.path.segments.last().map(|segment| &segment.ident),
        Type::Group(group) => type_name(&group.elem),
        _ => None,
    }
}

/// Returns the exact type, unwrapping references if necessary.
pub fn get_exact_type(ty: &Type) -> &Type {
    match ty {
        Type::Path(_) => {
            return ty;
        }
        Type::Reference(r) => {
            return get_exact_type(&r.elem);
        }
        _ => return ty,
    }
}

/// Extract inner type T from a single-generic-arg wrapper like `Serv<T>`,
/// `CfgOption<T>`, `CfgRequire<T>`, `CfgReload<T>` — matched by ident name only,
/// so it works regardless of which crate path the wrapper was imported from.
/// Used for dependency injection and action parameter binding.
pub fn extract_wrapper_inner(ty: &Type, wrapper_name: &str) -> Option<Type> {
    // A type forwarded by a macro_rules! `:ty` fragment can be wrapped in an invisible group.
    if let Type::Group(group) = ty {
        return extract_wrapper_inner(&group.elem, wrapper_name);
    }
    if let Type::Path(p) = ty {
        let seg = p.path.segments.last()?;
        if seg.ident == wrapper_name {
            if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                    return Some(inner.clone());
                }
            }
        }
    }
    None
}

pub fn is_trait_object(ty: &Type) -> bool {
    match ty {
        Type::Group(group) => is_trait_object(&group.elem),
        Type::Paren(paren) => is_trait_object(&paren.elem),
        Type::TraitObject(_) => true,
        _ => false,
    }
}