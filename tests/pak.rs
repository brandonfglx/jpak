#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, id as process_id};

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-pak-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn write_script(path: &PathBuf, body: &str) {
	fs::write(path, body).unwrap();
	fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn pak_args_reach_build_step_and_packaging_command() {
	let root = temp_root("passthrough");
	let project_root = root.join("project");
	let cache_root = root.join("cache");
	fs::create_dir_all(&project_root).unwrap();
	fs::create_dir_all(&cache_root).unwrap();

	write_script(
		&project_root.join("fake-pak.sh"),
		"#!/bin/sh\nprintf '%s\\n' \"$@\" > build/pak-args.txt\n",
	);
	write_script(
		&project_root.join("fake-pak-build.sh"),
		"#!/bin/sh\nprintf '%s\\n' \"$@\" > build/pak-build-args.txt\n: > \"$1\"\n",
	);
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[lang]\noutput = \"{build}/classes\"\nbuild = [\"/bin/sh\", \"-c\", \"mkdir -p {output} && touch {output}/built\"]\npak-build = [\"./fake-pak-build.sh\", \"{pak_main_jar}\"]\npak = [\"./fake-pak.sh\", \"{pak_output}\"]\n",
	)
	.unwrap();

	let output = Command::new(env!("CARGO_BIN_EXE_jpak"))
		.args(["pak", "--", "--sign", "--flag=value"])
		.current_dir(&project_root)
		.env("JPAK_CACHE", &cache_root)
		.output()
		.unwrap();

	let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
	let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
	assert!(output.status.success(), "{stdout}\n{stderr}");
	assert!(stdout.contains("Packaged 'demo'"), "{stdout}");

	let pak_args = fs::read_to_string(project_root.join("build/pak-args.txt")).unwrap();
	let pak_lines: Vec<&str> = pak_args.lines().collect();
	assert_eq!(pak_lines.len(), 3, "{pak_args}");
	assert!(pak_lines[0].ends_with("build/package"), "{pak_args}");
	assert_eq!(&pak_lines[1..], &["--sign", "--flag=value"]);

	let build_args = fs::read_to_string(project_root.join("build/pak-build-args.txt")).unwrap();
	let build_lines: Vec<&str> = build_args.lines().collect();
	assert_eq!(build_lines.len(), 3, "{build_args}");
	assert!(build_lines[0].ends_with(".jar"), "{build_args}");
	assert_eq!(&build_lines[1..], &["--sign", "--flag=value"]);

	let _ = fs::remove_dir_all(&root);
}
