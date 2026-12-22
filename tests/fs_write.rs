use std::fs;
use std::path::PathBuf;
use std::process::id as process_id;

use jpak::utils::fs::write;

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-fs-write-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn assert_no_temp_files(root: &PathBuf) {
	for entry in fs::read_dir(root).unwrap() {
		let entry = entry.unwrap();
		let name = entry.file_name().to_string_lossy().into_owned();
		assert!(!name.contains(".jpak-"), "leftover temp file: {name}");
		assert!(!name.ends_with(".tmp"), "leftover temp file: {name}");
	}
}

#[test]
fn write_creates_and_replaces_without_leftovers() {
	let root = temp_root("create-replace");
	let path = root.join("project.toml");

	write(&path, b"first".to_vec()).unwrap();
	assert_eq!(fs::read(&path).unwrap(), b"first");

	write(&path, b"second".to_vec()).unwrap();
	assert_eq!(fs::read(&path).unwrap(), b"second");

	assert_no_temp_files(&root);
	let _ = fs::remove_dir_all(&root);
}

#[test]
fn write_into_missing_parent_fails_without_creating_it() {
	let root = temp_root("missing-parent");
	let path = root.join("missing").join("file.txt");

	assert!(write(&path, b"data".to_vec()).is_err());
	assert!(!path.parent().unwrap().exists());
	assert_no_temp_files(&root);

	let _ = fs::remove_dir_all(&root);
}
