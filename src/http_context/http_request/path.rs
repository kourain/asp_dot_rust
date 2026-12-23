use std::borrow::Cow;

fn escaped_byte(input: &[u8]) -> Option<u8> {
    let [b'%', hi, lo, ..] = input else { return None };
    Some(((char::from(*hi).to_digit(16)? << 4) | char::from(*lo).to_digit(16)?) as u8)
}

/// Read one percent-encoded UTF-8 scalar, keeping escaped slashes as segment data.
fn escaped_char(input: &[u8]) -> Option<(char, usize)> {
    let first = escaped_byte(input)?;
    let width = match first {
        b'/' => return None,
        0..=0x7f => 1,
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return None,
    };
    let encoded = input.get(..3 * width)?;
    let mut bytes = [first; 4];
    for (i, triplet) in encoded.chunks_exact(3).enumerate().skip(1) {
        bytes[i] = escaped_byte(triplet)?;
    }
    Some((std::str::from_utf8(&bytes[..width]).ok()?.chars().next()?, encoded.len()))
}

/// The number of dots when `segment` is `.` or `..`, plain or percent-encoded.
fn dot_segment(segment: &str) -> Option<usize> {
    let mut rest = segment;
    let mut dots = 0;
    while !rest.is_empty() {
        rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix("%2e")).or_else(|| rest.strip_prefix("%2E"))?;
        dots += 1;
    }
    matches!(dots, 1 | 2).then_some(dots)
}

/// Resolves the dot segments of an absolute path and leaves all other escapes as sent.
/// Routing and `HttpRequest::path` share it, so a path check in middleware sees the path that is routed.
pub(crate) fn resolve_dot_segments(raw: &str) -> Cow<'_, str> {
    let Some(path) = raw.strip_prefix('/').filter(|path| path.split('/').any(|segment| dot_segment(segment).is_some())) else {
        return Cow::Borrowed(raw);
    };
    let mut segments = Vec::new();
    for segment in path.split('/') {
        match dot_segment(segment) {
            None => segments.push(segment),
            Some(1) => {}
            Some(_) => _ = segments.pop(),
        }
    }
    if path.rsplit('/').next().is_some_and(|last| dot_segment(last).is_some()) {
        segments.push("");
    }
    Cow::Owned(format!("/{}", segments.join("/")))
}

pub(super) fn decoded_path(raw: &str) -> Cow<'_, str> {
    if raw == "*" {
        return Cow::Borrowed("");
    }
    match resolve_dot_segments(raw) {
        Cow::Borrowed(path) => decode(path),
        Cow::Owned(path) => Cow::Owned(decode(&path).into_owned()),
    }
}

fn decode(raw: &str) -> Cow<'_, str> {
    let mut decoded = None;
    let mut rest = raw;
    let mut copied = 0;
    while let Some(index) = rest.find('%') {
        let offset = raw.len() - rest.len() + index;
        rest = &raw[offset + 1..];
        if let Some((ch, consumed)) = escaped_char(&raw.as_bytes()[offset..]) {
            let out = decoded.get_or_insert_with(|| String::with_capacity(raw.len()));
            out.push_str(&raw[copied..offset]);
            out.push(ch);
            copied = offset + consumed;
            rest = &raw[copied..];
        }
    }
    match decoded {
        Some(mut out) => {
            out.push_str(&raw[copied..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(raw),
    }
}
