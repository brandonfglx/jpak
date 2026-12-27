#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, id as process_id};

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-build-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn run_build(project_root: &Path, cache_root: &Path, args: &[&str]) -> Output {
	Command::new(env!("CARGO_BIN_EXE_jpak"))
		.arg("build")
		.arg("--")
		.args(args)
		.current_dir(project_root)
		.env("JPAK_CACHE", cache_root)
		.output()
		.unwrap()
}

fn stdout(output: &Output) -> String {
	String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
	String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn build_args_reach_command_and_invalidate_fingerprint() {
	let root = temp_root("passthrough");
	let project_root = root.join("project");
	let cache_root = root.join("cache");
	fs::create_dir_all(&project_root).unwrap();
	fs::create_dir_all(&cache_root).unwrap();

	let script = project_root.join("fake-build.sh");
	fs::write(
		&script,
		"#!/bin/sh\nprintf '%s\\n' \"$@\" > build/build-args.txt\nmkdir -p \"$1\"\ntouch \"$1/built\"\n",
	)
	.unwrap();
	fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[lang]\noutput = \"{build}/classes\"\nbuild = [\"./fake-build.sh\", \"{output}\"]\n",
	)
	.unwrap();

	let args_file = project_root.join("build/build-args.txt");

	let first = run_build(&project_root, &cache_root, &["--flag=value"]);
	assert!(first.status.success(), "{}", stderr(&first));

	let recorded = fs::read_to_string(&args_file).unwrap();
	let lines: Vec<&str> = recorded.lines().collect();
	assert_eq!(lines.len(), 2, "{recorded}");
	assert!(lines[0].ends_with("build/classes"), "{recorded}");
	assert_eq!(lines[1], "--flag=value");

	let second = run_build(&project_root, &cache_root, &["--flag=value"]);
	assert!(second.status.success(), "{}", stderr(&second));
	assert!(
		stdout(&second).contains("build: up to date"),
		"{}",
		stdout(&second)
	);

	let third = run_build(&project_root, &cache_root, &["--other"]);
	assert!(third.status.success(), "{}", stderr(&third));
	assert!(
		!stdout(&third).contains("build: up to date"),
		"{}",
		stdout(&third)
	);

	let recorded = fs::read_to_string(&args_file).unwrap();
	assert!(recorded.ends_with("--other\n"), "{recorded}");

	let fourth = run_build(&project_root, &cache_root, &["--other"]);
	assert!(fourth.status.success(), "{}", stderr(&fourth));
	assert!(
		stdout(&fourth).contains("build: up to date"),
		"{}",
		stdout(&fourth)
	);

	let _ = fs::remove_dir_all(&root);
}
