/// Key of the attribute that is the request body limit of a route, in bytes (`#[max_body_size(..)]` sets it). Its value is a `usize`.
pub const MAX_BODY_SIZE_ATTRIBUTE: &str = "max_body_size";

/// Route override for the action deadline in seconds (`u64`). Zero disables the deadline.
pub const ACTION_TIMEOUT_ATTRIBUTE: &str = "action_timeout";
