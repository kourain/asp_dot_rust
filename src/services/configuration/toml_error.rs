//! Descriptions of TOML errors for the log. A configured value can be a secret, so they never quote one.

/// Describes why `content` is not TOML. The parser quotes the line only in its `Display` output, not in its message.
pub(super) fn describe_syntax_error(error: &toml::de::Error, content: &str) -> String {
    let Some(before) = error.span().and_then(|span| content.get(..span.start)) else {
        return error.message().to_owned();
    };
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
    format!("line {line}, column {column}: {}", error.message())
}
