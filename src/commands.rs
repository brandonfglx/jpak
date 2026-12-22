use std::path::PathBuf;

use anyhow::Result;

use crate::deps::resolver::Resolver;
use crate::project::Project;

pub mod add;
pub mod build;
pub mod cache;
pub mod clean;
pub mod deps;
pub mod doctor;
pub mod init;
pub mod pak;
pub mod rm;
pub mod run;
pub mod switch;
pub mod sync;
pub mod test;
pub mod update;

pub(crate) fn sync_artifacts(
	project: &Project,
	artifacts: &[PathBuf],
	resolver: &mut Resolver,
) -> Result<Vec<PathBuf>> {
	let mut artifacts = artifacts.to_vec();
	artifacts.extend(test::framework_artifacts(project, resolver)?);
	artifacts.sort();
	artifacts.dedup();

	Ok(artifacts)
}

// Attempts to sync the current project whenever possible - in here to share between add, rm, and sync commands
pub(crate) fn sync(project: &Project, artifacts: &[PathBuf], resolver: &mut Resolver) {
	let artifacts = match sync_artifacts(project, artifacts, resolver) {
		Ok(artifacts) => artifacts,
		Err(error) => {
			eprintln!("sync: warning: failed to resolve test dependencies: {error:#}");
			return;
		}
	};

	match crate::ide::auto_sync(project, &artifacts) {
		Ok(Some(report)) if report.skipped => {
			eprintln!(
				"sync: warning: IDE syncing has been skipped - run `jpak sync --force` to attempt a resync"
			);
		}
		Ok(Some(report)) => {
			println!("Synced with IDE ({} libraries)", report.libs);
		}
		Ok(None) => {}
		Err(error) => {
			eprintln!("sync: warning: failed to sync with IDE: {error:#}");
		}
	}
}
