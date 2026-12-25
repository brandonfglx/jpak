use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};

use crate::config::Config;
use crate::lang::toolchain::Installation;

pub const PROJECT_CONFIG: &str = "project.toml";

#[derive(Debug)]
pub struct Project {
	root: PathBuf,
	config: Config,
	toolchains: Mutex<BTreeMap<String, Option<Installation>>>,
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

		Ok(Self {
			root,
			config,
			toolchains: Mutex::new(BTreeMap::new()),
		})
	}

	pub(crate) fn cached_toolchain(
		&self,
		key: String,
		resolve: impl FnOnce() -> Result<Option<Installation>>,
	) -> Result<Option<Installation>> {
		{
			let cache = match self.toolchains.lock() {
				Ok(cache) => cache,
				Err(poisoned) => poisoned.into_inner(),
			};

			if let Some(cached) = cache.get(&key) {
				return Ok(cached.clone());
			}
		}

		let resolved = resolve()?;

		let mut cache = match self.toolchains.lock() {
			Ok(cache) => cache,
			Err(poisoned) => poisoned.into_inner(),
		};
		cache.insert(key, resolved.clone());

		Ok(resolved)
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

pub(crate) fn find_root(start: &Path) -> Result<PathBuf> {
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
