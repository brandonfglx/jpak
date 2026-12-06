use anyhow::{Context, Result, bail};

use crate::config::edit;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::LOCK_FILE;
use crate::deps::resolver::Resolver;
use crate::project::Project;
use crate::utils::fs::write;

pub fn run(name: &str) -> Result<()> {
	let project = Project::from_current_dir()?;
	let coord = Coordinate::parse(name)?;
	let key = coord.key();
	let mut deps = project.config().deps.clone();

	if deps.remove(&key).is_none() {
		bail!("rm: not a dependency: {}", key);
	}

	let res = Resolver::new(&project)?.resolve(&deps)?;

	if !edit::rm(&project.config_file(), &key)? {
		bail!("rm: not a dependency: {}", key);
	}

	write(
		&project.root().join(LOCK_FILE),
		toml::to_string_pretty(&res.lockfile)
			.context("write: failed to serialize")?
			.into_bytes(),
	)?;

	println!("\nRemoved {}\n", key);
	super::sync(&project, &res.artifacts);
	Ok(())
}
