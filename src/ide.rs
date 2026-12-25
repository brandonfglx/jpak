pub mod eclipse;

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use crate::deps::cache::Cache;
use crate::lang::descriptor;
use crate::project::Project;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
	Error,
	Skip,
}

#[derive(Debug, Default)]
pub struct Report {
	pub files: Vec<PathBuf>,
	pub lib_dir: PathBuf,
	pub libs: usize,
	pub skipped: bool,
}

pub fn sync(
	project: &Project,
	artifacts: &[PathBuf],
	force: bool,
	conflict: Conflict,
) -> Result<Report> {
	sync_with_cache(project, artifacts, force, conflict, &Cache::new()?)
}

pub fn sync_with_cache(
	project: &Project,
	artifacts: &[PathBuf],
	force: bool,
	conflict: Conflict,
	cache: &Cache,
) -> Result<Report> {
	let desc = descriptor::find(&project.config().project.lang)?
		.with_context(|| format!("sync: unknown language: {}", project.config().project.lang))?;

	match desc.ide.as_deref() {
		Some("eclipse") => eclipse::sync_with_cache(project, artifacts, force, conflict, cache),
		Some(other) => bail!("sync: unsupported IDE: {}", other),
		None => bail!("sync: undefined language: {}", desc.id),
	}
}

pub fn auto_sync(project: &Project, artifacts: &[PathBuf]) -> Result<Option<Report>> {
	let Some(desc) = descriptor::find(&project.config().project.lang)? else {
		return Ok(None);
	};

	match desc.ide.as_deref() {
		Some("eclipse") => Ok(Some(eclipse::sync(
			project,
			artifacts,
			false,
			Conflict::Skip,
		)?)),
		Some(other) => bail!("sync: unsupported IDE: {}", other),
		None => bail!("sync: undefined language: {}", desc.id),
	}
}
