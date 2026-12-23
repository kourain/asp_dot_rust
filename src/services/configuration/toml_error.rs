//! Descriptions of TOML errors for the log. A configured value can be a secret, so they never quote one.

/// The reasons of serde that quote the value before `, expected `.
const QUOTING_REASONS: [&str; 5] = ["invalid type: ", "invalid value: ", "invalid length ", "unknown variant ", "unknown field "];

/// Describes why `content` is not TOML. The parser quotes the line only in its `Display` output, not in its message.
pub(super) fn describe_syntax_error(error: &toml::de::Error, content: &str) -> String {
    let Some(before) = error.span().and_then(|span| content.get(..span.start)) else {
        return error.message().to_owned();
    };
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
    format!("line {line}, column {column}: {}", error.message())
}

/// Describes which key of `section` does not fit its type, and what the type expects.
pub(super) fn describe_type_error(error: &toml::de::Error, section: &str) -> String {
    let message = error.message();
    let reason = if message.starts_with("missing field ") || message.starts_with("duplicate field ") {
        message.to_owned()
    } else if QUOTING_REASONS.iter().any(|reason| message.starts_with(reason))
        && let Some((_, expected)) = message.rsplit_once(", expected ")
    {
        format!("expected {expected}")
    } else {
        // The text of a custom deserializer can contain the value.
        "invalid value".to_owned()
    };
    // The error names the key only in its `Display` output: the message, then `in \`key\``.
    let display = error.to_string();
    let key = display.strip_prefix(message).and_then(|rest| rest.trim().strip_prefix("in `")?.strip_suffix('`'));
    match key {
        Some(key) => format!("{section}.{key}: {reason}"),
        None => format!("{section}: {reason}"),
    }
}
