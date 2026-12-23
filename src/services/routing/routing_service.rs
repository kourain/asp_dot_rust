use crate::http_context::resolve_dot_segments;
use crate::services::routing::{DecodableValue, RouteType, RoutingResult, query_string::parse_query_string, routing_result::ResolvedRoute};
use crate::macros::DependencyInjectableService;
use matchit::Router;
use std::{borrow::Cow, collections::HashSet};

/// Percent-encodes non-ASCII characters in uppercase hex, so the route `/café` and the request
/// `/caf%c3%a9` both become `/caf%C3%A9`. ASCII escapes such as `%2F` stay as written.
/// In a route pattern, parameter names inside braces are left alone.
pub(super) fn encode_non_ascii(path: &str, is_pattern: bool) -> Cow<'_, str> {
    let bytes = path.as_bytes();
    // `%80` to `%FF` are the escapes of non-ASCII bytes.
    let is_escape = |i: usize| matches!(&bytes[i..], [b'%', b'8' | b'9' | b'a'..=b'f' | b'A'..=b'F', low, ..] if low.is_ascii_hexdigit());
    let is_encoded = |i: usize| bytes[i].is_ascii() && !(is_escape(i) && bytes[i + 1..i + 3].iter().any(u8::is_ascii_lowercase));
    if (0..bytes.len()).all(is_encoded) {
        return path.into();
    }
    let mut encoded = String::with_capacity(path.len() * 2);
    let mut in_parameter = false;
    let mut chars = path.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        match ch {
            // `{{` is an escaped brace, not the start of a parameter.
            '{' if is_pattern && !in_parameter && chars.next_if(|(_, next)| *next == '{').is_some() => encoded.push_str("{{"),
            '{' | '}' => {
                in_parameter = is_pattern && ch == '{';
                encoded.push(ch);
            }
            '%' if !in_parameter && is_escape(i) => {
                encoded.push('%');
                encoded.extend(chars.by_ref().take(2).map(|(_, hex)| hex.to_ascii_uppercase()));
            }
            _ if !in_parameter && !ch.is_ascii() => {
                for byte in ch.encode_utf8(&mut [0; 4]).bytes() {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }
            _ => encoded.push(ch),
        }
    }
    encoded.into()
}

#[derive(DependencyInjectableService)]
pub struct RoutingService {
    #[di(default)]
    pub(crate) _router: Router<RouteType>,
}

impl RoutingService {
    pub fn resolve(&self, uri: &http::Uri, _method: &http::Method) -> ResolvedRoute {
        let query_params = uri.query().map(parse_query_string).unwrap_or_default();
        let mut resolved = ResolvedRoute { query_values: query_params, ..Default::default() };
        let path = Self::normalize_path(uri.path());
        let Ok(matched) = self._router.at(&path) else {
            return resolved;
        };
        let route = match matched.value {
            RouteType::MappedEnpoint(route) => route,
            #[cfg(feature = "controller")]
            RouteType::ControllerEndpoint(methods) => {
                let route = match *_method {
                    http::Method::HEAD => methods.get(_method).or_else(|| methods.get(&http::Method::GET)),
                    _ => methods.get(_method),
                };
                let Some(route) = route else {
                    resolved.route_info = RoutingResult::MethodNotAllowed(methods.keys().cloned().collect());
                    return resolved;
                };
                route
            }
        };

        resolved.route_info = RoutingResult::Found(route.clone());
        // Decode after matching so an encoded slash stays inside its path segment.
        for (name, raw) in matched.params.iter() {
            let decoded = urlencoding::decode(raw).ok().map(std::borrow::Cow::into_owned);
            resolved.route_values.insert(name.to_owned(), DecodableValue::from_decoded(raw, decoded));
        }
        resolved
    }
    fn normalize_path(path: &str) -> Cow<'_, str> {
        match resolve_dot_segments(path) {
            Cow::Borrowed(path) => Self::trim_and_encode(path),
            Cow::Owned(path) => Self::trim_and_encode(&path).into_owned().into(),
        }
    }
    fn trim_and_encode(path: &str) -> Cow<'_, str> {
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() && path.starts_with('/') { "/".into() } else { encode_non_ascii(trimmed, false) }
    }
    /// Returns `None` if no route matches the path. An empty set inside `Some`
    /// means the endpoint accepts any HTTP method. A nonempty set contains the
    /// explicitly registered methods and omits implicit HEAD-to-GET fallback.
    pub fn get_allowed_methods(&self, path: &str) -> Option<HashSet<http::Method>> {
        match self._router.at(&Self::normalize_path(path)).map(|matched| matched.value) {
            #[cfg(feature = "controller")]
            Ok(RouteType::ControllerEndpoint(methods)) => Some(methods.keys().cloned().collect()),
            Ok(RouteType::MappedEnpoint(_)) => Some(HashSet::new()),
            Err(_) => None,
        }
    }
}
