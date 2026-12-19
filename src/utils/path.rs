/// get real path of a file(ignore case), if the file does not exist, return the original path
/// Eg: get_real_path("C:\\Users\\User\\documents\\file.txt") -> "C:\\Users\\User\\Documents\\file.txt"
pub fn get_real_path(path: impl AsRef<str>) -> Option<String> {
    let path = path.as_ref();
    let path = std::path::Path::new(path);
    match std::fs::canonicalize(path) {
        Ok(p) => Some(p.to_string_lossy().to_string()),
        Err(_) => None,
    }
}

/// check if the path is in the folder, after resolving symlinks, `.` and `..`.
/// The folder must exist. The path may not exist yet, for example a file about to be created.
/// Eg: is_path_in_folder("C:\\Users\\User\\Documents\\file.txt", "C:\\Users\\User") -> true
/// Eg: is_path_in_folder("C:\\Users\\User\\..\\Other\\file.txt", "C:\\Users\\User") -> false
pub fn is_path_in_folder(path: impl AsRef<str>, folder: impl AsRef<str>) -> bool {
    let Ok(folder) = std::fs::canonicalize(folder.as_ref()) else {
        return false;
    };
    resolve_path(std::path::Path::new(path.as_ref())).is_some_and(|path| path.starts_with(folder))
}

/// Canonicalize the deepest existing ancestor, then apply the remaining components lexically.
fn resolve_path(path: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let path = std::path::absolute(path).ok()?;
    let mut existing = path.as_path();
    let mut rest = Vec::new();
    let mut resolved = loop {
        if let Ok(real) = std::fs::canonicalize(existing) {
            break real;
        }
        rest.push(existing.components().next_back()?);
        existing = existing.parent()?;
    };
    for component in rest.into_iter().rev() {
        match component {
            Component::Normal(name) => resolved.push(name),
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => return None,
        }
    }
    Some(resolved)
}

/// get current executable folder path
pub fn get_executable_folder() -> String {
    let exe_path = std::env::current_exe().unwrap();
    let exe_folder = exe_path.parent().unwrap();
    exe_folder.to_string_lossy().to_string()
}
