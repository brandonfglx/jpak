use std::path::Path;

use anyhow::Result;

use crate::deps::lockfile::{LOCK_FILE, Lockfile};
use crate::project::Project;

pub fn run(start: &Path) -> Result<()> {
	let project = Project::discover(start)?;
	let config = project.config();

	println!("Direct dependencies:");

	if config.deps.is_empty() {
		println!("  (none)");
	} else {
		for (name, version) in &config.deps {
			println!("  {name} {version}");
		}
	}

	let lock_path = project.root().join(LOCK_FILE);

	if !lock_path.exists() {
		println!("\nLockfile: missing (run `jpak build` to generate)");
		return Ok(());
	}

	let lockfile = Lockfile::load(&lock_path)?;
	let mut pkgs: Vec<_> = lockfile.pkgs.iter().collect();
	pkgs.sort_by(|left, right| {
		left.name
			.cmp(&right.name)
			.then_with(|| left.version.cmp(&right.version))
	});

	println!("\nLocked packages ({}):", pkgs.len());

	if pkgs.is_empty() {
		println!("  (none)");
	} else {
		for pkg in pkgs {
			match &pkg.src {
				Some(src) => println!("  {} {} [{src}]", pkg.name, pkg.version),
				None => println!("  {} {}", pkg.name, pkg.version),
			}

			for dep in &pkg.deps {
				println!("    -> {dep}");
			}
		}
	}

	Ok(())
}
