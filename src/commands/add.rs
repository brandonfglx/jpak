use anyhow::{Context, Result};

use crate::config::edit;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::LOCK_FILE;
use crate::deps::resolver::Resolver;
use crate::project::Project;
use crate::utils::fs::write;

pub fn run(name: &str) -> Result<()> {
	let project = Project::from_current_dir()?;
	let coord = Coordinate::parse(name).context("add: invalid dependency")?;
	let mut resolver = Resolver::new(&project)?;
	let coord = if coord.version.is_none() {
		coord.with_version(resolver.latest(&coord)?)
	} else {
		coord
	};

	let key = coord.key();
	let version = coord.require_version()?.to_string();
	let mut deps = project.config().deps.clone();

	deps.insert(key.clone(), version.clone());

	let res = resolver.resolve(&deps)?;

	edit::add(&project.config_file(), &key, &version)?;
	write(
		&project.root().join(LOCK_FILE),
		toml::to_string_pretty(&res.lockfile)
			.context("write: failed to serialize")?
			.into_bytes(),
	)?;

	println!("\nAdded {}:{}\n", key, version);
	super::sync(&project, &res.artifacts);
	Ok(())
}
