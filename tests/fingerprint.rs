use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, id as process_id};

fn detected_release() -> Option<String> {
	let output = Command::new("javac").arg("--version").output().ok()?;
	if !output.status.success() {
		return None;
	}

	let text = String::from_utf8_lossy(&output.stdout).into_owned()
		+ &String::from_utf8_lossy(&output.stderr);
	let version = text
		.split_whitespace()
		.find(|token| token.chars().next().is_some_and(|ch| ch.is_ascii_digit()))?;
	let parts: Vec<&str> = version.split('.').collect();

	if parts.first() == Some(&"1") {
		parts.get(1).map(|major| major.to_string())
	} else {
		parts.first().map(|major| major.to_string())
	}
}

fn run_jpak(project_root: &Path, cache_root: &Path, arg: &str) -> Output {
	Command::new(env!("CARGO_BIN_EXE_jpak"))
		.arg(arg)
		.current_dir(project_root)
		.env("JPAK_CACHE", cache_root)
		.output()
		.unwrap()
}

fn main_source(message: &str) -> String {
	format!(
		"public class Main {{ public static void main(String[] args) {{ System.out.println(\"{message}\"); }} }}\n"
	)
}

#[test]
fn unchanged_build_is_skipped_and_changed_build_reruns() {
	let Some(release) = detected_release() else {
		return;
	};
	if Command::new("java").arg("--version").output().is_err() {
		return;
	}

	let root = std::env::temp_dir().join(format!("jpak-fingerprint-test-{}", process_id()));
	let _ = fs::remove_dir_all(&root);
	let project_root = root.join("project");
	let cache_root = root.join("cache");
	fs::create_dir_all(project_root.join("src")).unwrap();
	fs::create_dir_all(&cache_root).unwrap();
	fs::write(project_root.join("src/Main.java"), main_source("first")).unwrap();
	fs::write(
		project_root.join("project.toml"),
		format!("[project]\nname = \"demo\"\nlang = \"java\"\n\n[lang]\nrelease = \"{release}\"\n"),
	)
	.unwrap();

	let class_file: PathBuf = project_root.join("build/classes/Main.class");
	let fingerprint_file: PathBuf = project_root.join("build/.jpak-fingerprint");

	let first = run_jpak(&project_root, &cache_root, "build");
	assert!(
		first.status.success(),
		"first build failed: {}",
		String::from_utf8_lossy(&first.stderr)
	);
	assert!(class_file.is_file());
	assert!(fingerprint_file.is_file());

	let class_bytes = fs::read(&class_file).unwrap();
	let class_modified = fs::metadata(&class_file).unwrap().modified().unwrap();

	let second = run_jpak(&project_root, &cache_root, "build");
	assert!(second.status.success());
	assert!(
		String::from_utf8_lossy(&second.stdout).contains("build: up to date"),
		"second build must be skipped: {}",
		String::from_utf8_lossy(&second.stdout)
	);
	assert_eq!(fs::read(&class_file).unwrap(), class_bytes);
	assert_eq!(
		fs::metadata(&class_file).unwrap().modified().unwrap(),
		class_modified
	);

	fs::remove_dir_all(project_root.join("build/classes")).unwrap();
	let third = run_jpak(&project_root, &cache_root, "build");
	assert!(third.status.success());
	assert!(
		!String::from_utf8_lossy(&third.stdout).contains("up to date"),
		"missing output must force a rebuild"
	);
	assert!(class_file.is_file());

	fs::write(project_root.join("src/Main.java"), main_source("second")).unwrap();
	let fourth = run_jpak(&project_root, &cache_root, "build");
	assert!(fourth.status.success());
	assert!(
		!String::from_utf8_lossy(&fourth.stdout).contains("up to date"),
		"changed source must force a rebuild"
	);

	let run = run_jpak(&project_root, &cache_root, "run");
	assert!(run.status.success());
	let stdout = String::from_utf8_lossy(&run.stdout);
	assert!(stdout.contains("second"), "{stdout}");

	let _ = fs::remove_dir_all(&root);
}
