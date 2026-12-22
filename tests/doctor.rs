use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, id as process_id};

const REDUNDANT_TOML: &str = "[project]\nname = \"demo\"\nversion = \"0.0.1\"\nlang = \"java\"\n\n\
	[paths]\nsrc = \"src\"\n\n\
	[lang]\nmain = \"Main\"\nrelease = \"21\"\n\n\
	[repos]\ncentral = \"https://repo1.maven.org/maven2\"\n";

fn setup(name: &str, toml: &str) -> (PathBuf, PathBuf, PathBuf) {
	let base = std::env::temp_dir().join(format!("jpak-doctor-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&base);
	let project_root = base.join("project");
	let cache_root = base.join("cache");
	fs::create_dir_all(&project_root).unwrap();
	fs::create_dir_all(project_root.join("src")).unwrap();
	fs::write(project_root.join("src/Main.java"), "public class Main {}\n").unwrap();
	fs::write(project_root.join("project.toml"), toml).unwrap();
	(base, project_root, cache_root)
}

fn run_doctor(project_root: &PathBuf, cache_root: &PathBuf, fix: bool) -> Output {
	let mut command = Command::new(env!("CARGO_BIN_EXE_jpak"));
	command
		.arg("doctor")
		.current_dir(project_root)
		.env("JPAK_CACHE", cache_root);
	if fix {
		command.arg("--fix");
	}
	command.output().unwrap()
}

#[test]
fn doctor_warns_about_redundant_keys_without_fixing() {
	let (base, project_root, cache_root) = setup("warn", REDUNDANT_TOML);
	fs::write(project_root.join(".gitignore"), "target/\n").unwrap();

	let output = run_doctor(&project_root, &cache_root, false);
	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	let stdout = String::from_utf8_lossy(&output.stdout);

	for expected in [
		"redundant: project.version",
		"redundant: paths.src",
		"redundant: lang.main",
		"redundant: lang.release",
		"redundant: repos.central",
		"warning: .gitignore does not ignore /lib/jpak",
		"starts with 0",
	] {
		assert!(
			stdout.contains(expected),
			"{expected} missing from:\n{stdout}"
		);
	}

	assert_eq!(
		fs::read_to_string(project_root.join("project.toml")).unwrap(),
		REDUNDANT_TOML
	);
	assert_eq!(
		fs::read_to_string(project_root.join(".gitignore")).unwrap(),
		"target/\n"
	);

	let _ = fs::remove_dir_all(&base);
}

#[test]
fn doctor_fix_removes_redundant_keys_and_updates_gitignore() {
	let (base, project_root, cache_root) = setup("fix", REDUNDANT_TOML);
	fs::write(project_root.join(".gitignore"), "target/\n").unwrap();

	let output = run_doctor(&project_root, &cache_root, true);
	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	let stdout = String::from_utf8_lossy(&output.stdout);
	assert!(stdout.contains("fixed: removed lang.main"), "{stdout}");
	assert!(stdout.contains("fixed: removed lang.release"), "{stdout}");
	assert!(stdout.contains("fixed: updated .gitignore"), "{stdout}");

	let toml = fs::read_to_string(project_root.join("project.toml")).unwrap();
	assert!(toml.contains("name = \"demo\""), "{toml}");
	assert!(toml.contains("lang = \"java\""), "{toml}");
	assert!(!toml.contains("version ="), "{toml}");
	assert!(!toml.contains("[paths]"), "{toml}");
	assert!(!toml.contains("[lang]"), "{toml}");
	assert!(!toml.contains("[repos]"), "{toml}");

	assert_eq!(
		fs::read_to_string(project_root.join(".gitignore")).unwrap(),
		"target/\n/lib/jpak\n"
	);

	let _ = fs::remove_dir_all(&base);
}

#[test]
fn doctor_warns_about_missing_lockfile_without_creating_it() {
	let (base, project_root, cache_root) = setup(
		"missing-lock",
		"[project]\nname = \"demo\"\nversion = \"1.0.0\"\nlang = \"java\"\n\n\
		 [deps]\n\"com.example:a\" = \"1.0\"\n",
	);

	let output = run_doctor(&project_root, &cache_root, false);
	assert!(output.status.success());
	let stdout = String::from_utf8_lossy(&output.stdout);
	assert!(stdout.contains("project.lock is missing"), "{stdout}");
	assert!(!project_root.join("project.lock").exists());

	let _ = fs::remove_dir_all(&base);
}
