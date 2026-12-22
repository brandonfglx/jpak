use std::path::Path;

use anyhow::{Result, bail};

use crate::config::edit;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::LOCK_FILE;
use crate::deps::resolver::Resolver;
use crate::project::Project;

pub fn run(start: &Path, name: &str) -> Result<()> {
	let project = Project::discover(start)?;
	let coord = Coordinate::parse(name)?;
	let key = coord.key();
	let mut deps = project.config().deps.clone();

	if let (Some(requested), Some(current)) =
		(coord.version.as_deref(), deps.get(&key).map(String::as_str))
		&& requested != current
	{
		eprintln!(
			"rm: warning: removing {key} {current} (requested version {requested} does not match)"
		);
	}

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
