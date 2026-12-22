use std::path::Path;

use anyhow::Result;

use crate::commands::{build, sync_artifacts};
use crate::deps::resolver::Resolver;
use crate::ide;
use crate::project::Project;
use crate::utils::fs::relative;

pub fn run(start: &Path, force: bool) -> Result<()> {
	let project = Project::discover(start)?;
	let mut resolver = Resolver::new(&project)?;
	let res = build::resolve(&project, &mut resolver)?;
	let artifacts = sync_artifacts(&project, &res.artifacts, &mut resolver)?;
	let report = ide::sync(&project, &artifacts, force, ide::Conflict::Error)?;

	println!("Synced with IDE:");
	for path in &report.files {
		println!("\t{}", relative(project.root(), path).display());
	}

	println!(
		"\t{} ({} libraries)",
		relative(project.root(), &report.lib_dir).display(),
		report.libs
	);
	println!("\nReload your IDE to finalize changes.");

	Ok(())
}
