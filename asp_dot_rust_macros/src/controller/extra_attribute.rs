//! Built-in aliases for `#[attr(key = value)]`.

use super::attribute::{AliasValue, AttrAlias};

/// Defines the built-in attribute macros of `controller::extra_attribute`, where the list is. They are defined here because a
/// `#[proc_macro_attribute]` has to be at the root of the crate.
macro_rules! define_attr_alias_macros {
    ($( $(#[$meta:meta])* $name:ident $(: $ty:ty)? $(=> $key:ident = $value:literal)? ),* $(,)?) => {
        $(
            $(#[$meta])*
            #[proc_macro_attribute]
            pub fn $name(args: TokenStream, item: TokenStream) -> TokenStream {
                controller::attribute::create_attr(args, item, stringify!($name))
            }
        )*
    };
}

macro_rules! define_attr_alias_table {
    ($( $(#[$meta:meta])* $name:ident $(: $ty:ty)? $(=> $key:ident = $value:literal)? ),* $(,)?) => {
        pub(crate) const ATTR_ALIASES: &[AttrAlias] = &[
            $(
                $( AttrAlias { name: stringify!($name), key: stringify!($name), value: AliasValue::Argument(stringify!($ty)) } )?
                $( AttrAlias { name: stringify!($name), key: stringify!($key), value: AliasValue::Fixed(stringify!($value)) } )?
            ),*
        ];
    };
}
for_each_attr_alias!(define_attr_alias_table);

/// `name: type` declares `#[name(value)]` for `#[attr(name = value)]`.
/// `name => key = value` declares `#[name]` for `#[attr(key = value)]`.
macro_rules! for_each_attr_alias {
    ($callback:ident) => {
        $callback! {
            /// Sets the request body limit in bytes as a `usize`.
            ///
            /// Place `#[max_body_size(10 * 1024 * 1024)]` on an upload action to allow
            /// 10 MiB. A controller-wide limit goes below `#[controller_route]`.
            /// Action limits take precedence over the controller limit, which
            /// takes precedence over `HyperConfig::max_request_body_size`.
            max_body_size: usize,

            /// Sets the action deadline in seconds as a `u64`, measured from dispatch.
            /// Place below `#[controller]` or `#[controller_route]` to set a controller default.
            /// An action can override that default or `HyperConfig::action_timeout`.
            /// Use `#[action_timeout(0)]` to disable the action deadline.
            action_timeout: u64,

            /// Lets requests without valid credentials pass `use_authorize_basic()` and `use_authorize_bearer()`.
            /// It is short for `#[attr(anonymous = true)]`.
            ///
            /// Place `#[allow_anonymous]` on an action such as a login, or below `#[controller_route]` to open every
            /// action of the controller. `#[attr(anonymous = false)]` makes a single action private again.
            /// A mapped endpoint uses `app.map_get(..).with_metadata("anonymous", true)` instead.
            allow_anonymous => anonymous = true,
        }
    };
}

pub(crate) use define_attr_alias_macros;
pub(crate) use for_each_attr_alias;
