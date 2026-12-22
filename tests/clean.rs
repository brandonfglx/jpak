use std::fs;
use std::path::PathBuf;
use std::process::{Command, id as process_id};

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-clean-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn run_clean(project_root: &PathBuf) -> std::process::Output {
	Command::new(env!("CARGO_BIN_EXE_jpak"))
		.arg("clean")
		.current_dir(project_root)
		.output()
		.unwrap()
}

#[test]
fn clean_removes_build_and_lib_jpak_but_keeps_sources() {
	let root = temp_root("normal");
	let project_root = root.join("project");
	fs::create_dir_all(project_root.join("src")).unwrap();
	fs::write(project_root.join("src/Main.java"), "class Main {}\n").unwrap();
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"java\"\n",
	)
	.unwrap();

	fs::create_dir_all(project_root.join("build/classes")).unwrap();
	fs::write(project_root.join("build/classes/Main.class"), b"class").unwrap();
	fs::create_dir_all(project_root.join("lib/jpak/com/example/a/1.0")).unwrap();
	fs::write(
		project_root.join("lib/jpak/com/example/a/1.0/a-1.0.jar"),
		b"jar",
	)
	.unwrap();

	let output = run_clean(&project_root);

	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	let stdout = String::from_utf8_lossy(&output.stdout);
	assert!(stdout.contains("Removed build"), "{stdout}");
	assert!(stdout.contains("Removed lib/jpak"), "{stdout}");

	assert!(!project_root.join("build").exists());
	assert!(!project_root.join("lib/jpak").exists());
	assert!(project_root.join("src/Main.java").is_file());

	let second = run_clean(&project_root);
	assert!(second.status.success());
	assert!(String::from_utf8_lossy(&second.stdout).contains("Nothing to clean"));

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn clean_refuses_build_path_pointing_at_src() {
	let root = temp_root("unsafe");
	let project_root = root.join("project");
	fs::create_dir_all(project_root.join("src")).unwrap();
	fs::write(project_root.join("src/Main.java"), "class Main {}\n").unwrap();
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"java\"\n\n[paths]\nsrc = \"src\"\nbuild = \"src\"\n",
	)
	.unwrap();

	let output = run_clean(&project_root);

	assert!(!output.status.success());
	let stderr = String::from_utf8_lossy(&output.stderr);
	assert!(
		stderr.contains("refusing to remove protected directory"),
		"{stderr}"
	);
	assert!(project_root.join("src/Main.java").is_file());

	let _ = fs::remove_dir_all(&root);
}
