use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::config::Config;

pub const PROJECT_CONFIG: &str = "project.toml";

#[derive(Debug, Clone)]
pub struct Project {
	root: PathBuf,
	config: Config,
}

impl Project {
	pub fn discover(start: impl AsRef<Path>) -> Result<Self> {
		let root = find_root(start.as_ref())?;
		Self::load(root)
	}

	pub fn from_current_dir() -> Result<Self> {
		let cwd = std::env::current_dir().context("failed to read current directory")?;
		Self::discover(cwd)
	}

	pub fn load(root: impl Into<PathBuf>) -> Result<Self> {
		let root = std::path::absolute(root.into()).context("failed to resolve project root")?;
		let config = Config::load(&root.join(PROJECT_CONFIG))?;

		Ok(Self { root, config })
	}

	pub fn root(&self) -> &Path {
		&self.root
	}

	pub fn config(&self) -> &Config {
		&self.config
	}

	pub fn config_file(&self) -> PathBuf {
		self.root.join(PROJECT_CONFIG)
	}

	pub fn src(&self) -> PathBuf {
		self.root.join(&self.config.paths.src)
	}

	pub fn tests(&self) -> PathBuf {
		self.root.join(&self.config.paths.tests)
	}

	pub fn build(&self) -> PathBuf {
		self.root.join(&self.config.paths.build)
	}
}

fn find_root(start: &Path) -> Result<PathBuf> {
	let mut current = std::path::absolute(start)
		.with_context(|| format!("find_root: failed to resolve: {}", start.display()))?;

	if current.is_file() {
		current.pop();
	}

	loop {
		if current.join(PROJECT_CONFIG).is_file() {
			return Ok(current);
		}

		if !current.pop() {
			bail!(
				"find_root: not inside a jpak project (no {} found)",
				PROJECT_CONFIG
			);
		}
	}
}
