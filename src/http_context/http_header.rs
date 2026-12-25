use std::str::FromStr;

use http::{
    HeaderMap, HeaderValue,
    header::{AUTHORIZATION, AsHeaderName, CONTENT_LENGTH, CONTENT_TYPE, IntoHeaderName, ORIGIN, SET_COOKIE, VARY},
};

/// The media type before any Content-Type parameters, if one was supplied.
#[cfg(feature = "controller")]
pub(crate) fn content_type_media(headers: &HeaderMap) -> Option<&str> {
    let header = headers.get(CONTENT_TYPE)?.to_str().ok()?;
    header.split(';').next().map(str::trim).filter(|media| !media.is_empty())
}

/// The format of a JSON or XML media type, including `application/*+json` and `application/*+xml`.
#[cfg(feature = "controller")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BodyFormat {
    Json,
    Xml,
}

#[cfg(feature = "controller")]
impl BodyFormat {
    pub(crate) fn of(media: &str) -> Option<Self> {
        let media = media.to_ascii_lowercase();
        let (kind, subtype) = media.split_once('/')?;
        let suffix = if kind == "application" { subtype.rsplit_once('+').map(|(_, suffix)| suffix) } else { None };
        match (kind, suffix.unwrap_or(subtype)) {
            ("application" | "text", "json") => Some(Self::Json),
            ("application" | "text", "xml") => Some(Self::Xml),
            _ => None,
        }
    }
}

pub(crate) fn append_vary(headers: &mut HeaderMap, field: &'static str) {
    let present = headers
        .get_all(http::header::VARY)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|v| v == "*" || v.eq_ignore_ascii_case(field));
    if !present {
        headers.append(http::header::VARY, HeaderValue::from_static(field));
    }
}

/// Adds `added` to `headers`. A value replaces the earlier ones of its name, except for `Set-Cookie` and
/// `Vary`: every part of the pipeline can add its own.
pub(crate) fn merge_headers(headers: &mut HeaderMap, mut added: HeaderMap) {
    for name in [SET_COOKIE, VARY] {
        for value in added.get_all(&name) {
            headers.append(&name, value.clone());
        }
        added.remove(&name);
    }
    headers.extend(added);
}

/// Header helpers for `HeaderMap<HeaderValue>`.
pub trait HttpHeaderExt {
    /// get the Authorization header value, if present
    fn authorization(&self) -> Option<String>;
    /// get the Content-Type header value, if present
    fn content_type(&self) -> Option<String>;
    /// get the Content-Length header value as a u64, if present and valid
    fn content_length(&self) -> Option<u64>;
    /// get the Origin header value, if present
    fn origin(&self) -> Option<String>;
    fn get_parse<T>(&self, key: impl AsHeaderName) -> Option<T>
    where
        T: FromStr;
    /// set the Content-Length header, replacing any existing value
    fn set_content_length(&mut self, length: usize);
    /// set the Content-Type header, replacing any existing value
    fn set_content_type(&mut self, content_type: &str);
    fn insert_val(&mut self, key: impl IntoHeaderName, value: impl ToString);
    /// insert a header with a static key and a string value
    fn insert_str(&mut self, key: impl IntoHeaderName, value: impl AsRef<str>);
    /// append a string value to an existing header or create a new one
    fn append_str(&mut self, key: impl IntoHeaderName, value: impl AsRef<str>);
}
impl HttpHeaderExt for HeaderMap<HeaderValue> {
    fn authorization(&self) -> Option<String> {
        self.get_parse::<String>(AUTHORIZATION)
    }
    fn content_type(&self) -> Option<String> {
        self.get_parse::<String>(CONTENT_TYPE)
    }
    fn content_length(&self) -> Option<u64> {
        self.get_parse::<u64>(CONTENT_LENGTH)
    }
    fn origin(&self) -> Option<String> {
        self.get_parse::<String>(ORIGIN)
    }
    fn get_parse<T>(&self, key: impl AsHeaderName) -> Option<T>
    where
        T: FromStr,
    {
        self.get(key).and_then(|value| value.to_str().ok()).and_then(|str| T::from_str(str).ok())
    }
    fn set_content_length(&mut self, length: usize) {
        self.insert_val(CONTENT_LENGTH, length);
    }
    fn set_content_type(&mut self, content_type: &str) {
        self.insert_str(CONTENT_TYPE, content_type);
    }
    fn insert_val(&mut self, key: impl IntoHeaderName, value: impl ToString) {
        self.insert_str(key, value.to_string())
    }
    fn insert_str(&mut self, key: impl IntoHeaderName, value: impl AsRef<str>) {
        self.insert(key, HeaderValue::from_str(value.as_ref()).unwrap());
    }
    fn append_str(&mut self, key: impl IntoHeaderName, value: impl AsRef<str>) {
        self.append(key, HeaderValue::from_str(value.as_ref()).unwrap());
    }
}
