use std::fs;
use std::path::PathBuf;
use std::process::{Command, id as process_id};

fn toolchain_available() -> bool {
	Command::new("javac")
		.arg("--version")
		.output()
		.is_ok_and(|output| output.status.success())
		&& Command::new("java")
			.arg("--version")
			.output()
			.is_ok_and(|output| output.status.success())
}

fn main_source(code: i32) -> String {
	format!(
		"public class Main {{ public static void main(String[] args) {{ System.exit({code}); }} }}\n"
	)
}

#[test]
fn run_propagates_child_exit_code() {
	if !toolchain_available() {
		return;
	}

	let root = std::env::temp_dir().join(format!("jpak-exit-code-test-{}", process_id()));
	let _ = fs::remove_dir_all(&root);
	let project_root: PathBuf = root.join("project");
	let cache_root: PathBuf = root.join("cache");
	fs::create_dir_all(project_root.join("src")).unwrap();
	fs::create_dir_all(&cache_root).unwrap();
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n\
		 [lang]\nmain = \"Main\"\nexts = [\"java\"]\n\
		 build = [\"javac\", \"-d\", \"{output}\", \"@{sources_file}\"]\n\
		 run = [\"java\", \"-cp\", \"{run_classpath}\", \"{main}\"]\n",
	)
	.unwrap();

	let run = |project_root: &PathBuf, cache_root: &PathBuf| {
		Command::new(env!("CARGO_BIN_EXE_jpak"))
			.arg("run")
			.current_dir(project_root)
			.env("JPAK_CACHE", cache_root)
			.output()
			.unwrap()
	};

	fs::write(project_root.join("src/Main.java"), main_source(42)).unwrap();
	let failed = run(&project_root, &cache_root);
	assert_eq!(failed.status.code(), Some(42));
	assert!(
		String::from_utf8_lossy(&failed.stderr).contains("execute: command failed"),
		"{}",
		String::from_utf8_lossy(&failed.stderr)
	);

	fs::write(project_root.join("src/Main.java"), main_source(0)).unwrap();
	let succeeded = run(&project_root, &cache_root);
	assert_eq!(succeeded.status.code(), Some(0));

	let _ = fs::remove_dir_all(&root);
}
