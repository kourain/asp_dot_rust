use syn::{ImplItem, ImplItemFn, ItemImpl};

pub(crate) fn find_fn<'a>(input: &'a ItemImpl, name: &str) -> Option<&'a ImplItemFn> {
    input.items.iter().find_map(|item| match item {
        ImplItem::Fn(function) if function.sig.ident == name => Some(function),
        _ => None,
    })
}
