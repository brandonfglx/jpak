use anyhow::Result;

use crate::commands::{build, sync_artifacts};
use crate::ide;
use crate::project::Project;
use crate::utils::fs::relative;

pub fn run(force: bool) -> Result<()> {
	let project = Project::from_current_dir()?;
	let res = build::resolve(&project)?;
	let artifacts = sync_artifacts(&project, &res.artifacts)?;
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
