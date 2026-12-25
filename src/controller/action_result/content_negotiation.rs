use std::io;

use http::{
    HeaderMap, HeaderValue, StatusCode,
    header::{ACCEPT, CONTENT_TYPE, LOCATION},
};
use serde::Serialize;

pub(super) use crate::http_context::BodyFormat as Format;
use crate::http_context::{HttpResponse, append_vary, content_type_media};

fn media_type(format: Format) -> &'static str {
    match format {
        Format::Json => "application/json",
        Format::Xml => "application/xml",
    }
}

// Commas inside a quoted media parameter belong to that parameter.
fn media_ranges(value: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let mut escaped = false;
    value.split(move |ch| {
        if escaped {
            escaped = false;
        } else if quoted && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        }
        ch == ',' && !quoted
    })
}

// HTTP weights have up to three decimal places.
fn quality(value: &str) -> Option<u16> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if fraction.len() > 3 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let decimal = fraction.bytes().zip([100, 10, 1]).map(|(b, place)| u16::from(b - b'0') * place).sum::<u16>();
    match whole {
        "0" => Some(decimal),
        "1" if decimal == 0 => Some(1000),
        _ => None,
    }
}

fn parse_range(item: &str) -> Option<(&str, u16)> {
    let mut parts = item.split(';');
    let media = parts.next()?.trim();
    let mut weight = None;
    // RFC 9110 allows empty parameters, as in `application/json;`.
    for param in parts.map(str::trim).filter(|param| !param.is_empty()) {
        let (name, value) = param.split_once('=')?;
        // Like ASP.NET Core, ignore charset. Both representations are always UTF-8.
        if name.trim().eq_ignore_ascii_case("charset") {
            continue;
        }
        // The offered representations have no other media parameters.
        if !name.trim().eq_ignore_ascii_case("q") || weight.is_some() {
            return None;
        }
        weight = Some(quality(value.trim())?);
    }
    Some((media, weight.unwrap_or(1000)))
}

fn select(headers: &HeaderMap) -> Option<Format> {
    let mut ranges = headers.get_all(ACCEPT).iter().filter_map(|value| value.to_str().ok()).flat_map(media_ranges).filter(|range| !range.trim().is_empty()).peekable();
    // Like ASP.NET Core, an absent or empty Accept header accepts any representation.
    if ranges.peek().is_none() {
        return Some(Format::Json);
    }
    let formats = [Format::Json, Format::Xml];
    let mut matches = [None; 2];
    let mut accepts_anything = false;
    for (range, weight) in ranges.filter_map(parse_range) {
        accepts_anything |= range == "*/*" && weight > 0;
        for (format, best) in formats.iter().zip(&mut matches) {
            let specificity = if range.eq_ignore_ascii_case(media_type(*format)) {
                2
            } else if range.eq_ignore_ascii_case("application/*") {
                1
            } else if range == "*/*" {
                0
            } else {
                continue;
            };
            *best = (*best).max(Some((specificity, weight)));
        }
    }
    // The most specific range determines each format's weight, including exclusions.
    // Prefer JSON when both representations match equally well, or when the client accepts anything:
    // like ASP.NET Core, because browsers rank XML above `*/*` without wanting it from an API.
    formats
        .into_iter()
        .zip(matches)
        .rev()
        .filter_map(|(format, best)| {
            let (specificity, weight) = best?;
            let rank = if accepts_anything { (0, 0) } else { (weight, specificity) };
            (weight > 0).then_some((rank, format))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, format)| format)
}

pub(super) fn write<T: Serialize>(body: &T, headers: &HeaderMap, response: &mut HttpResponse) -> io::Result<()> {
    if response.has_started() {
        return Err(io::Error::other("content negotiation requires uncommitted response headers"));
    }
    // The action has chosen the format when it set a JSON or XML type, such as `application/problem+json`.
    if let Some(format) = content_type_media(&response.headers).and_then(Format::of) {
        return write_format(format, body, response);
    }
    // Any other type would describe the serialized model wrongly.
    response.headers.remove(CONTENT_TYPE);
    append_vary(&mut response.headers, "Accept");
    let Some(format) = select(headers) else {
        response.status_code = StatusCode::NOT_ACCEPTABLE;
        response.headers.remove(LOCATION);
        return Ok(());
    };
    write_format(format, body, response)
}

pub(super) fn write_format<T: Serialize>(format: Format, body: &T, response: &mut HttpResponse) -> io::Result<()> {
    if response.has_started() {
        return Err(io::Error::other("setting a serialized content type requires uncommitted response headers"));
    }
    #[derive(Serialize)]
    #[serde(rename = "response")]
    struct XmlDocument<'a, T> {
        value: &'a T,
    }
    let bytes = match format {
        Format::Json => serde_json::to_vec(body).map_err(io::Error::other),
        Format::Xml => quick_xml::se::to_string(&XmlDocument { value: body }).map(String::into_bytes).map_err(io::Error::other),
    };
    match bytes {
        Ok(bytes) => {
            response.body = bytes;
            response.headers.entry(CONTENT_TYPE).or_insert(HeaderValue::from_static(media_type(format)));
            Ok(())
        }
        Err(error) => {
            response.headers.remove(LOCATION);
            response.headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/plain"));
            Err(error)
        }
    }
}
