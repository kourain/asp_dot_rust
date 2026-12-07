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

pub(super) fn decoded_path(raw: &str) -> Cow<'_, str> {
    if raw == "*" {
        return Cow::Borrowed("");
    }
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
    let path = match decoded {
        Some(mut out) => {
            out.push_str(&raw[copied..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(raw),
    };
    if !path.starts_with('/') || !path.split('/').any(|part| matches!(part, "." | "..")) {
        return path;
    }
    let mut segments = Vec::new();
    for part in path[1..].split('/') {
        match part {
            "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    if path.ends_with("/.") || path.ends_with("/..") {
        segments.push("");
    }
    Cow::Owned(format!("/{}", segments.join("/")))
}
