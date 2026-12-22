use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::ide::eclipse;
use crate::project::Project;
use crate::utils::fs::{normalize, relative};

pub fn run(start: &Path) -> Result<()> {
	let project = Project::discover(start)?;

	let build_dir = project.build();
	ensure_safe_build_dir(&project, &build_dir)?;

	let mut removed = Vec::new();

	if remove_path(&build_dir)? {
		removed.push(relative(project.root(), &build_dir));
	}

	let lib_dir = project.root().join(eclipse::LIB_DIR);

	if remove_path(&lib_dir)? {
		removed.push(relative(project.root(), &lib_dir));
	}

	if let Some(lib_parent) = lib_dir.parent() {
		let _ = fs::remove_dir(lib_parent);
	}

	if removed.is_empty() {
		println!("Nothing to clean");
	} else {
		for path in &removed {
			println!("Removed {}", path.display());
		}
	}

	Ok(())
}

fn ensure_safe_build_dir(project: &Project, build_dir: &Path) -> Result<()> {
	let root = normalize(project.root());
	let build = normalize(build_dir);
	let src = normalize(&project.src());
	let tests = normalize(&project.tests());

	if build == root || build == src || build == tests {
		bail!(
			"clean: refusing to remove protected directory: {}",
			build_dir.display()
		);
	}

	if !build.starts_with(&root) {
		bail!(
			"clean: refusing to remove build directory outside the project: {}",
			build_dir.display()
		);
	}

	Ok(())
}

fn remove_path(path: &Path) -> Result<bool> {
	match fs::symlink_metadata(path) {
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
		Err(error) => {
			Err(error).with_context(|| format!("clean: failed to inspect: {}", path.display()))
		}
		Ok(meta) if meta.is_dir() => {
			fs::remove_dir_all(path)
				.with_context(|| format!("clean: failed to remove: {}", path.display()))?;
			Ok(true)
		}
		Ok(_) => {
			fs::remove_file(path)
				.with_context(|| format!("clean: failed to remove: {}", path.display()))?;
			Ok(true)
		}
	}
}
