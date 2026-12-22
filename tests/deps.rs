use std::fs;
use std::process::{Command, id as process_id};

#[test]
fn deps_lists_direct_and_locked_packages() {
	let root = std::env::temp_dir().join(format!("jpak-deps-test-{}", process_id()));
	let _ = fs::remove_dir_all(&root);
	let project_root = root.join("project");
	fs::create_dir_all(&project_root).unwrap();
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"java\"\n\n[deps]\n\"com.example:a\" = \"1.0\"\n",
	)
	.unwrap();

	let run_deps = || {
		let output = Command::new(env!("CARGO_BIN_EXE_jpak"))
			.arg("deps")
			.current_dir(&project_root)
			.output()
			.unwrap();
		assert!(
			output.status.success(),
			"{}",
			String::from_utf8_lossy(&output.stderr)
		);
		String::from_utf8_lossy(&output.stdout).into_owned()
	};

	let without_lock = run_deps();
	assert!(without_lock.contains("com.example:a 1.0"), "{without_lock}");
	assert!(without_lock.contains("missing"), "{without_lock}");

	fs::write(
		project_root.join("project.lock"),
		"version = 1\n\n\
		 [[pkg]]\nname = \"com.example:a\"\nversion = \"1.0\"\nsrc = \"central\"\nchecksum = \"abc\"\ndeps = [\"com.example:shared\"]\n\n\
		 [[pkg]]\nname = \"com.example:shared\"\nversion = \"2.0\"\nsrc = \"central\"\nchecksum = \"def\"\n",
	)
	.unwrap();

	let with_lock = run_deps();
	assert!(with_lock.contains("Locked packages (2)"), "{with_lock}");
	assert!(
		with_lock.contains("com.example:a 1.0 [central]"),
		"{with_lock}"
	);
	assert!(with_lock.contains("-> com.example:shared"), "{with_lock}");
	assert!(
		with_lock.contains("com.example:shared 2.0 [central]"),
		"{with_lock}"
	);

	let _ = fs::remove_dir_all(&root);
}
