use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::id as process_id;

use jpak::lang::descriptor;
use jpak::lang::toolchain;
use jpak::project::Project;

fn canonical(path: &PathBuf) -> PathBuf {
	fs::canonicalize(path).unwrap_or_else(|_| path.clone())
}

#[test]
fn discover_returns_unique_installations() {
	let desc = descriptor::find("java").unwrap().unwrap();
	let Some(switchable) = desc.switchables.first() else {
		return;
	};

	let installations = toolchain::discover(&desc, switchable).unwrap();
	let homes: HashSet<PathBuf> = installations
		.iter()
		.map(|inst| canonical(&inst.home))
		.collect();
	assert_eq!(homes.len(), installations.len());
}

#[test]
fn resolve_for_project_is_consistent_across_calls() {
	let desc = descriptor::find("java").unwrap().unwrap();
	let Some(switchable) = desc.switchables.first() else {
		return;
	};

	let installations = toolchain::discover(&desc, switchable).unwrap();
	let Some(major) = installations.first().and_then(|inst| inst.java_major) else {
		return;
	};

	let root = std::env::temp_dir().join(format!("jpak-toolchain-test-{}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	fs::write(
		root.join("project.toml"),
		format!(
			"[project]\nname = \"demo\"\nlang = \"java\"\n\n[lang]\njdk-version = \"{major}\"\n"
		),
	)
	.unwrap();

	let project = Project::load(&root).unwrap();
	let first = toolchain::resolve_for_project(&project, &desc, switchable)
		.unwrap()
		.expect("selector must resolve to the discovered installation");
	let second = toolchain::resolve_for_project(&project, &desc, switchable)
		.unwrap()
		.expect("selector must resolve to the discovered installation");

	assert_eq!(first.home, second.home);
	assert_eq!(first.source, second.source);
	assert_eq!(first.tools, second.tools);

	let _ = fs::remove_dir_all(&root);
}
