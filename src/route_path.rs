pub(crate) fn join(root_route: &str, action_route: &str) -> String {
    let root = root_route.trim_matches('/');
    let action = action_route.trim_matches('/');
    match (root.is_empty(), action.is_empty()) {
        (true, true) => "/".into(),
        (true, false) => format!("/{action}"),
        (false, true) => format!("/{root}"),
        (false, false) => format!("/{root}/{action}"),
    }
}

pub(crate) fn normalize(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') { "/" } else { trimmed }
}
