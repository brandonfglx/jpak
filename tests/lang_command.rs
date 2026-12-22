use std::fs;
use std::path::PathBuf;
use std::process::id as process_id;

use jpak::lang::command::{descriptor, exts, output_dir, sources, template, variables};
use jpak::project::Project;

fn test_project(name: &str, toml: &str, files: &[(&str, &str)]) -> (PathBuf, Project) {
	let root = std::env::temp_dir().join(format!("jpak-command-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	fs::write(root.join("project.toml"), toml).unwrap();

	for (path, contents) in files {
		let path = root.join(path);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, contents).unwrap();
	}

	let project = Project::load(root.clone()).unwrap();
	(root, project)
}

#[test]
fn minimal_toml_falls_back_to_descriptor() {
	let (root, project) = test_project(
		"minimal",
		"[project]\nname = \"demo\"\nlang = \"java\"\n",
		&[("src/Main.java", "public class Main {}")],
	);

	assert_eq!(exts(&project).unwrap(), vec!["java".to_string()]);
	assert_eq!(sources(&project).unwrap().len(), 1);

	let output = output_dir(&project).unwrap();
	assert_eq!(output, root.join("build").join("classes"));

	let sources_file = root.join("build/sources.txt");
	let vars = variables(&project, &sources_file, &output, "").unwrap();
	assert_eq!(vars.get("main").map(String::as_str), Some("Main"));
	assert_eq!(vars.get("release").map(String::as_str), Some("21"));
	assert_eq!(vars.get("compiler").map(String::as_str), Some("javac"));

	let desc = descriptor(&project).unwrap().unwrap();
	assert_eq!(
		template(None, Some(&desc), "build"),
		desc.cmds.get("build").map(Vec::as_slice)
	);

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn explicit_lang_values_win_over_descriptor() {
	let (root, project) = test_project(
		"override",
		"[project]\nname = \"demo\"\nlang = \"java\"\n\n\
		 [lang]\nmain = \"Other\"\nrelease = \"17\"\noutput = \"{build}/out\"\nexts = [\"kt\"]\nbuild = [\"custom\"]\n",
		&[("src/Main.kt", "class Main")],
	);

	assert_eq!(exts(&project).unwrap(), vec!["kt".to_string()]);
	assert_eq!(sources(&project).unwrap().len(), 1);

	assert_eq!(
		output_dir(&project).unwrap(),
		root.join("build").join("out")
	);

	let desc = descriptor(&project).unwrap().unwrap();
	let field = vec!["custom".to_string()];
	assert_eq!(
		template(Some(&field), Some(&desc), "build"),
		Some(field.as_slice())
	);
	assert_eq!(template(None, None, "build"), None);

	let output = output_dir(&project).unwrap();
	let sources_file = root.join("build/sources.txt");
	let vars = variables(&project, &sources_file, &output, "").unwrap();
	assert_eq!(vars.get("main").map(String::as_str), Some("Other"));
	assert_eq!(vars.get("release").map(String::as_str), Some("17"));

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn unknown_language_has_no_descriptor_fallback() {
	let (root, project) = test_project(
		"unknown",
		"[project]\nname = \"demo\"\nlang = \"no-such-language\"\n",
		&[("src/Main.java", "public class Main {}")],
	);

	assert!(descriptor(&project).unwrap().is_none());
	assert!(exts(&project).unwrap().is_empty());
	assert!(sources(&project).unwrap().is_empty());
	assert_eq!(output_dir(&project).unwrap(), root.join("build"));

	let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn sources_at_surfaces_walk_errors() {
	use std::os::unix::fs::PermissionsExt;

	let (root, project) = test_project(
		"walk-error",
		"[project]\nname = \"demo\"\nlang = \"java\"\n",
		&[
			("src/Main.java", "public class Main {}"),
			("src/secret/Hidden.java", "class Hidden {}"),
		],
	);

	let secret = root.join("src/secret");
	fs::set_permissions(&secret, fs::Permissions::from_mode(0o000)).unwrap();

	if fs::read_dir(&secret).is_ok() {
		// Running with privileges that bypass permission checks; cannot
		// provoke a walk error in this environment.
		fs::set_permissions(&secret, fs::Permissions::from_mode(0o755)).unwrap();
		let _ = fs::remove_dir_all(&root);
		return;
	}

	let result = sources(&project);

	fs::set_permissions(&secret, fs::Permissions::from_mode(0o755)).unwrap();

	let error = result.expect_err("unreadable directory must surface an error");
	let message = format!("{error:#}");
	assert!(message.contains("failed to read"), "{message}");
	assert!(message.contains("secret"), "{message}");

	let _ = fs::remove_dir_all(&root);
}
