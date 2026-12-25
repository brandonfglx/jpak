use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::id as process_id;

use jpak::config::edit;
use jpak::config::manifest::Config;

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-edit-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn write_project(root: &std::path::Path, text: &str) -> PathBuf {
	let path = root.join("project.toml");
	fs::write(&path, text).unwrap();
	path
}

#[test]
fn set_deps_updates_multiple_versions_and_preserves_rest() {
	let root = temp_root("multiple");
	let path = write_project(
		&root,
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[deps]\n\"com.example:a\" = \"1.0\"\n\"com.example:b\" = \"1.0\"\n\"com.example:c\" = \"1.0\"\n\n[lang]\nmain = \"Main\"\n",
	);
	let versions = BTreeMap::from([
		("com.example:a".to_string(), "2.0".to_string()),
		("com.example:b".to_string(), "3.0".to_string()),
	]);

	edit::set_deps(&path, &versions).unwrap();

	let config = Config::load(&path).unwrap();
	assert_eq!(config.project.name, "demo");
	assert_eq!(config.deps["com.example:a"], "2.0");
	assert_eq!(config.deps["com.example:b"], "3.0");
	assert_eq!(config.deps["com.example:c"], "1.0");
	assert_eq!(config.lang.main.as_deref(), Some("Main"));

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn set_deps_creates_deps_table_when_missing() {
	let root = temp_root("missing-table");
	let path = write_project(&root, "[project]\nname = \"demo\"\nlang = \"custom\"\n");
	let versions = BTreeMap::from([("com.example:a".to_string(), "2.0".to_string())]);

	edit::set_deps(&path, &versions).unwrap();

	assert_eq!(Config::load(&path).unwrap().deps["com.example:a"], "2.0");

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn set_deps_with_no_changes_leaves_file_untouched() {
	let root = temp_root("unchanged");
	let text =
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[deps]\n\"com.example:a\" = \"1.0\"\n";
	let path = write_project(&root, text);

	edit::set_deps(&path, &BTreeMap::new()).unwrap();
	edit::set_deps(
		&path,
		&BTreeMap::from([("com.example:a".to_string(), "1.0".to_string())]),
	)
	.unwrap();

	assert_eq!(fs::read_to_string(&path).unwrap(), text);

	let _ = fs::remove_dir_all(&root);
}
