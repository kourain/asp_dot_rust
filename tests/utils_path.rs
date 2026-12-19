use asp_dot_rust::utils::path::is_path_in_folder;
use std::path::Path;

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn is_path_in_folder_resolves_dot_segments_and_missing_files() {
    let root = std::env::temp_dir().join(format!("asp_rs_is_path_in_folder_{}", std::process::id()));
    let folder = root.join("folder");
    let sibling = root.join("sibling");
    std::fs::create_dir_all(folder.join("inner")).unwrap();
    std::fs::create_dir_all(&sibling).unwrap();
    std::fs::write(folder.join("inner").join("file.txt"), b"x").unwrap();
    std::fs::write(sibling.join("secret.txt"), b"x").unwrap();

    let folder_text = text(&folder);
    for (path, expected) in [
        (folder.join("inner").join("file.txt"), true),
        (folder.clone(), true),
        (folder.join("new.txt"), true),
        (folder.join("missing").join("..").join("new.txt"), true),
        (folder.join(".").join("inner").join("file.txt"), true),
        (sibling.join("secret.txt"), false),
        (folder.join("..").join("sibling").join("secret.txt"), false),
        (folder.join("missing").join("..").join("..").join("sibling").join("new.txt"), false),
    ] {
        assert_eq!(is_path_in_folder(text(&path), folder_text), expected, "{}", path.display());
    }
    assert!(!is_path_in_folder(text(&folder.join("inner").join("file.txt")), text(&root.join("missing-folder"))));

    std::fs::remove_dir_all(&root).unwrap();
}
