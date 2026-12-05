use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_inline_default::serde_inline_default;

pub const LOCK_FILE: &str = "project.lock";
pub const VERSION_DEFAULT: u32 = 1;

#[serde_inline_default]
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Lockfile {
	#[serde_inline_default(VERSION_DEFAULT)]
	pub version: u32,
	#[serde(default, rename = "pkg")]
	pub pkgs: Vec<LockedPackage>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct LockedPackage {
	pub name: String,
	pub version: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub src: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub checksum: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub deps: Vec<String>,
}

impl Default for Lockfile {
	fn default() -> Self {
		Self {
			version: VERSION_DEFAULT,
			pkgs: Vec::new(),
		}
	}
}

impl Lockfile {
	pub fn load(path: &Path) -> Result<Self> {
		if !path.exists() {
			return Ok(Self::default());
		}

		let text = fs::read_to_string(path)
			.with_context(|| format!("load: failed to read: {}", path.display()))?;

		toml::from_str(&text).with_context(|| format!("load: failed to parse: {}", path.display()))
	}

	pub fn write(&self, path: &Path) -> Result<()> {
		let text = toml::to_string_pretty(self).context("write: failed to serialize")?;
		let temp = path.with_extension("lock.tmp");

		fs::write(&temp, text)
			.with_context(|| format!("write: failed to write: {}", temp.display()))?;
		fs::rename(&temp, path)
			.with_context(|| format!("write: failed to move: {}", path.display()))?;

		Ok(())
	}

	pub fn sort(&mut self) {
		self.pkgs.sort_by(|left, right| {
			left.name
				.cmp(&right.name)
				.then_with(|| left.version.cmp(&right.version))
		});
	}

	pub fn matches(&self, direct: &BTreeMap<String, String>) -> bool {
		if self.version != VERSION_DEFAULT {
			return false;
		}

		let mut pkgs = BTreeMap::new();

		for pkg in &self.pkgs {
			if pkg.checksum.is_none() || pkgs.insert(pkg.name.as_str(), pkg).is_some() {
				return false;
			}
		}

		let mut seen = BTreeSet::new();
		let mut queue = VecDeque::new();

		for (name, version) in direct {
			let Some(pkg) = pkgs.get(name.as_str()) else {
				return false;
			};

			if &pkg.version != version {
				return false;
			}

			if seen.insert(name.clone()) {
				queue.push_back(name.clone());
			}
		}

		while let Some(name) = queue.pop_front() {
			let Some(pkg) = pkgs.get(name.as_str()) else {
				return false;
			};

			for dep in &pkg.deps {
				if !pkgs.contains_key(dep.as_str()) {
					return false;
				}

				if seen.insert(dep.clone()) {
					queue.push_back(dep.clone());
				}
			}
		}

		seen.len() == pkgs.len()
	}
}
