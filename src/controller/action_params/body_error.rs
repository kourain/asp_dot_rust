//! Finds the field at which reading a body stopped. serde reports only the reason, and some formats a line and column.

use quick_xml::DeError;
use serde::de::{Deserialize, Deserializer};
use serde_json::error::Category;
use serde_path_to_error::{Path, Segment};
use std::fmt::Write;

use super::BindError;

/// Tells if the document is broken, rather than one of its values.
pub(super) fn is_malformed_json(error: &serde_json::Error) -> bool {
    matches!(error.classify(), Category::Syntax | Category::Eof)
}

pub(super) fn is_malformed_xml(error: &DeError) -> bool {
    matches!(error, DeError::InvalidXml(_) | DeError::UnexpectedEof | DeError::TooDeeplyNested(_))
}

/// Reads `T` once more and returns the place where that fails. Following the place makes reading several times
/// slower, so a valid body never comes here.
pub(super) fn failed_at<'de, T: Deserialize<'de>>(deserializer: impl Deserializer<'de>) -> Option<Path> {
    serde_path_to_error::deserialize::<_, T>(deserializer).err().map(|error| error.path().clone())
}

/// `name` is the field that a binder was reading, and `path` is missing for a malformed body.
pub(super) fn body_error(name: Option<&str>, path: Option<Path>, message: String) -> BindError {
    BindError::Deserialize {
        name: name.map(str::to_owned),
        field: path.map(|path| field_at(&path, &message)).unwrap_or_default(),
        message,
    }
}

fn field_at(path: &Path, message: &str) -> String {
    fn push(field: &mut String, name: &str) {
        if !field.is_empty() {
            field.push('.');
        }
        field.push_str(name);
    }

    let mut field = String::new();
    for segment in path {
        match segment {
            Segment::Seq { index } => _ = write!(field, "[{index}]"),
            Segment::Map { key: name } | Segment::Enum { variant: name } => push(&mut field, name),
            Segment::Unknown => {}
        }
    }
    // serde reports these errors at the value around the field, and names the field in its message.
    let named = ["missing field `", "duplicate field `"].iter().find_map(|reason| message.strip_prefix(reason));
    if let Some((name, _)) = named.and_then(|rest| rest.split_once('`')) {
        push(&mut field, name);
    }
    field
}
