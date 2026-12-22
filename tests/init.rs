use std::fs;
use std::path::PathBuf;
use std::process::id as process_id;

use jpak::commands::init::render::ensure_gitignore;

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-init-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

#[test]
fn gitignore_created_when_missing() {
	let root = temp_root("gitignore-new");

	assert!(ensure_gitignore(&root).unwrap());
	assert_eq!(
		fs::read_to_string(root.join(".gitignore")).unwrap(),
		"/build\n/lib/jpak\n"
	);

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn gitignore_appends_lib_jpak_to_existing_file() {
	for (name, before, after) in [
		(
			"gitignore-no-trailing-newline",
			"target/",
			"target/\n/lib/jpak\n",
		),
		(
			"gitignore-trailing-newline",
			"target/\n",
			"target/\n/lib/jpak\n",
		),
		("gitignore-empty", "", "/lib/jpak\n"),
	] {
		let root = temp_root(name);
		fs::write(root.join(".gitignore"), before).unwrap();

		assert!(ensure_gitignore(&root).unwrap(), "{name}");
		assert_eq!(fs::read_to_string(root.join(".gitignore")).unwrap(), after);

		let _ = fs::remove_dir_all(&root);
	}
}

#[test]
fn gitignore_unchanged_when_lib_jpak_present() {
	for (name, content) in [
		("gitignore-present-plain", "lib/jpak\n"),
		("gitignore-present-slash", "/lib/jpak/\n"),
	] {
		let root = temp_root(name);
		fs::write(root.join(".gitignore"), content).unwrap();

		assert!(!ensure_gitignore(&root).unwrap(), "{name}");
		assert_eq!(
			fs::read_to_string(root.join(".gitignore")).unwrap(),
			content
		);

		let _ = fs::remove_dir_all(&root);
	}
}

#[test]
fn unknown_language_is_rejected_without_creating_project() {
	let base = temp_root("unknown-lang");
	let root = base.join("demo");

	let error = jpak::commands::init::run(&root, Some("javas".to_string()), false)
		.expect_err("unknown language must be rejected");

	let message = format!("{error:#}");
	assert!(message.contains("unknown language 'javas'"), "{message}");
	assert!(message.contains("java"), "{message}");
	assert!(!root.exists(), "no project directory should be created");

	let _ = fs::remove_dir_all(&base);
}

#[test]
fn custom_and_unspecified_language_create_generic_project() {
	for (name, lang) in [("custom-lang", Some("custom")), ("no-lang", None)] {
		let base = temp_root(name);
		let root = base.join("demo");

		jpak::commands::init::run(&root, lang.map(str::to_string), false).unwrap();

		let toml = fs::read_to_string(root.join("project.toml")).unwrap();
		assert!(toml.contains("lang = \"custom\""), "{name}: {toml}");
		assert!(root.join("src").is_dir(), "{name}");
		assert!(root.join("tests").is_dir(), "{name}");

		let _ = fs::remove_dir_all(&base);
	}
}
