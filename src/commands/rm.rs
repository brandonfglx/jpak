use anyhow::{Result, bail};

use crate::config::edit;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::LOCK_FILE;
use crate::deps::resolver::Resolver;
use crate::project::Project;

pub fn run(name: &str) -> Result<()> {
	let project = Project::from_current_dir()?;
	let coord = Coordinate::parse(name)?;
	let key = coord.key();
	let mut deps = project.config().deps.clone();

	if deps.remove(&key).is_none() {
		bail!("rm: not a dependency: {}", key);
	}

	let mut resolver = Resolver::new(&project)?;
	let res = resolver.resolve(&deps)?;

	if !edit::rm(&project.config_file(), &key)? {
		bail!("rm: not a dependency: {}", key);
	}

	res.lockfile.write(&project.root().join(LOCK_FILE))?;

	println!("\nRemoved {}\n", key);
	super::sync(&project, &res.artifacts, &mut resolver);
	Ok(())
}
