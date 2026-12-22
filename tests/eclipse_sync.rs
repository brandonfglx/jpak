use std::fs;
use std::path::{Path, PathBuf};
use std::process::id as process_id;
use std::time::SystemTime;

use jpak::ide::{self, Conflict};
use jpak::project::Project;

fn stamp(path: &Path) -> (SystemTime, u64) {
	let metadata = fs::symlink_metadata(path).unwrap();

	#[cfg(unix)]
	let ino = {
		use std::os::unix::fs::MetadataExt;
		metadata.ino()
	};
	#[cfg(not(unix))]
	let ino = 0;

	(metadata.modified().unwrap(), ino)
}

#[test]
fn sync_materializes_incrementally() {
	let base = std::env::temp_dir().join(format!("jpak-eclipse-test-{}", process_id()));
	let _ = fs::remove_dir_all(&base);
	let project_root = base.join("project");
	let cache_root = base.join("cache");
	fs::create_dir_all(&project_root).unwrap();

	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"java\"\n",
	)
	.unwrap();

	let artifact = |name: &str, version: &str, contents: &str| {
		let dir = cache_root.join(format!("maven2/com/example/{name}/{version}"));
		fs::create_dir_all(&dir).unwrap();
		let path = dir.join(format!("{name}-{version}.jar"));
		fs::write(&path, contents).unwrap();
		path
	};
	let artifact_a = artifact("a", "1.0", "AAA");
	let artifact_b = artifact("b", "1.0", "BBB");

	let lib_dir = project_root.join("lib/jpak");
	let stale = lib_dir.join("com/example/old/1.0/old-1.0.jar");
	fs::create_dir_all(stale.parent().unwrap()).unwrap();
	fs::write(&stale, "stale").unwrap();

	let dest_a = lib_dir.join("com/example/a/1.0/a-1.0.jar");
	let dest_b = lib_dir.join("com/example/b/1.0/b-1.0.jar");

	let project = Project::load(&project_root).unwrap();

	unsafe {
		std::env::set_var("JPAK_CACHE", &cache_root);
	}

	let sync =
		|artifacts: &[PathBuf]| ide::sync(&project, artifacts, false, Conflict::Error).unwrap();

	let report = sync(std::slice::from_ref(&artifact_a));
	assert_eq!(report.libs, 1);
	assert_eq!(fs::read(&dest_a).unwrap(), b"AAA");
	assert!(!stale.exists(), "stale files must be removed");
	let stamp_a = stamp(&dest_a);

	sync(std::slice::from_ref(&artifact_a));
	assert_eq!(
		stamp(&dest_a),
		stamp_a,
		"unchanged link must not be recreated"
	);

	let report = sync(&[artifact_a.clone(), artifact_b.clone()]);
	assert_eq!(report.libs, 2);
	assert_eq!(fs::read(&dest_b).unwrap(), b"BBB");
	assert_eq!(stamp(&dest_a), stamp_a, "existing link must be left alone");

	fs::remove_file(&dest_b).unwrap();
	fs::write(&dest_b, "XXX").unwrap();
	sync(&[artifact_a.clone(), artifact_b.clone()]);
	assert_eq!(
		fs::read(&dest_b).unwrap(),
		b"BBB",
		"mismatched copy must be replaced"
	);
	assert_eq!(stamp(&dest_a), stamp_a);

	sync(std::slice::from_ref(&artifact_b));
	assert!(!dest_a.exists());
	assert!(
		!lib_dir.join("com/example/a").exists(),
		"emptied directories must be pruned"
	);
	assert_eq!(fs::read(&dest_b).unwrap(), b"BBB");

	let report = sync(&[]);
	assert_eq!(report.libs, 0);
	assert!(!dest_b.exists());
	assert!(lib_dir.is_dir());
	assert!(fs::read_dir(&lib_dir).unwrap().next().is_none());

	unsafe {
		std::env::remove_var("JPAK_CACHE");
	}

	let _ = fs::remove_dir_all(&base);
}
