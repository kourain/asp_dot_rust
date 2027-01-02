//! Finds the field at which reading a body stopped. serde reports only the reason, and some formats a line and column.

use quick_xml::DeError;
use serde::de::{Deserialize, Deserializer};
use serde_json::error::Category;
use serde_path_to_error::Path;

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
    // serde reports these errors at the value around the field, and names the field in its message.
    let named = ["missing field `", "duplicate field `"].iter().find_map(|reason| message.strip_prefix(reason));
    let name = named.and_then(|rest| rest.split_once('`')).map(|(name, _)| name);
    let path = (path.iter().len() > 0).then(|| path.to_string());
    path.as_deref().into_iter().chain(name).collect::<Vec<_>>().join(".")
}
