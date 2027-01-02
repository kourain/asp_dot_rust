mod path;
mod http_request;

pub use http_request::HttpRequest;
pub(crate) use path::resolve_dot_segments;
