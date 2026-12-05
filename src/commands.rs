use std::path::PathBuf;

use crate::project::Project;

pub mod add;
pub mod build;
pub mod init;
pub mod pak;
pub mod rm;
pub mod run;
pub mod sync;

// Attempts to sync the current project whenever possible - in here to share between add, rm, and sync commands
pub(crate) fn sync(project: &Project, artifacts: &[PathBuf]) {
	match crate::ide::auto_sync(project, artifacts) {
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
