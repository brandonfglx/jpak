use std::path::Path;

use anyhow::{Context, Result};

use crate::config::edit;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::LOCK_FILE;
use crate::deps::resolver::Resolver;
use crate::project::Project;

pub fn run(start: &Path, name: &str) -> Result<()> {
	let project = Project::discover(start)?;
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
	res.lockfile.write(&project.root().join(LOCK_FILE))?;

	println!("\nAdded {}:{}\n", key, version);
	super::sync(&project, &res.artifacts, &mut resolver);
	Ok(())
}
