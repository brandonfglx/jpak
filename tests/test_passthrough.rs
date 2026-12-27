#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, id as process_id};

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-test-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn write_script(path: &Path, body: &str) {
	fs::write(path, body).unwrap();
	fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn test_args_reach_test_build_and_test_commands() {
	let root = temp_root("passthrough");
	let project_root = root.join("project");
	let cache_root = root.join("cache");
	fs::create_dir_all(&project_root).unwrap();
	fs::create_dir_all(&cache_root).unwrap();

	write_script(
		&project_root.join("fake-build.sh"),
		"#!/bin/sh\nprintf '%s\\n' \"$@\" > build/build-args.txt\nmkdir -p \"$1\"\ntouch \"$1/built\"\n",
	);
	write_script(
		&project_root.join("fake-test-build.sh"),
		"#!/bin/sh\nprintf '%s\\n' \"$@\" > build/test-build-args.txt\n",
	);
	write_script(
		&project_root.join("fake-test.sh"),
		"#!/bin/sh\nprintf '%s\\n' \"$@\" > build/test-args.txt\n",
	);
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[lang]\noutput = \"{build}/classes\"\nbuild = [\"./fake-build.sh\", \"{output}\"]\ntest-build = [\"./fake-test-build.sh\", \"{test_output}\", \"prep\"]\ntest = [\"./fake-test.sh\", \"{test_output}\"]\n",
	)
	.unwrap();

	let output = Command::new(env!("CARGO_BIN_EXE_jpak"))
		.args(["test", "--", "--check", "x=1"])
		.current_dir(&project_root)
		.env("JPAK_CACHE", &cache_root)
		.output()
		.unwrap();

	let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
	let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
	assert!(output.status.success(), "{stdout}\n{stderr}");

	let test_build_args =
		fs::read_to_string(project_root.join("build/test-build-args.txt")).unwrap();
	let test_build_lines: Vec<&str> = test_build_args.lines().collect();
	assert_eq!(test_build_lines.len(), 4, "{test_build_args}");
	assert!(
		test_build_lines[0].ends_with("build/tests"),
		"{test_build_args}"
	);
	assert_eq!(&test_build_lines[1..], &["prep", "--check", "x=1"]);

	let test_args = fs::read_to_string(project_root.join("build/test-args.txt")).unwrap();
	let test_lines: Vec<&str> = test_args.lines().collect();
	assert_eq!(test_lines.len(), 3, "{test_args}");
	assert!(test_lines[0].ends_with("build/tests"), "{test_args}");
	assert_eq!(&test_lines[1..], &["--check", "x=1"]);

	let build_args = fs::read_to_string(project_root.join("build/build-args.txt")).unwrap();
	assert_eq!(build_args.lines().count(), 1, "{build_args}");
	assert!(!build_args.contains("--check"), "{build_args}");

	let _ = fs::remove_dir_all(&root);
}
