use std::path::Path;
use std::{collections::BTreeMap, fs};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_inline_default::serde_inline_default;

use crate::config::paths::PathsConfig;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Config {
	pub project: ProjectConfig,
	#[serde(default)]
	pub paths: PathsConfig,
	#[serde(default)]
	pub lang: LangConfig,
	#[serde(default)]
	pub deps: BTreeMap<String, String>,
	#[serde(default)]
	pub repos: BTreeMap<String, String>,
}

#[serde_inline_default]
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ProjectConfig {
	pub name: String,
	pub lang: String,
	#[serde_inline_default("0.0.1".to_string())]
	pub version: String,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct LangConfig {
	#[serde(default)]
	pub main: Option<String>,
	#[serde(default)]
	pub exts: Vec<String>,
	#[serde(default)]
	pub provider: Option<String>,
	#[serde(default)]
	pub build: Option<Vec<String>>,
	#[serde(default)]
	pub run: Option<Vec<String>>,
	#[serde(default)]
	pub test: Option<Vec<String>>,
	#[serde(default)]
	pub pak: Option<Vec<String>>,
	#[serde(default)]
	pub pak_build: Option<Vec<String>>,
	#[serde(default)]
	pub pak_native: Option<Vec<String>>,
	#[serde(default)]
	pub pak_type: Option<String>,
	#[serde(default)]
	pub pak_output: Option<String>,
	#[serde(default)]
	pub pak_name: Option<String>,
	#[serde(default)]
	pub test_build: Option<Vec<String>>,
	#[serde(default)]
	pub test_output: Option<String>,
	#[serde(default)]
	pub test_main: Option<String>,
	#[serde(default)]
	pub test_deps: BTreeMap<String, String>,
	#[serde(flatten)]
	pub vals: BTreeMap<String, toml::Value>,
}

impl Config {
	pub fn load(path: &Path) -> Result<Self> {
		let text = fs::read_to_string(path)
			.with_context(|| format!("load: failed to read: {}", path.display()))?;

		Self::parse(&text).with_context(|| format!("load: failed to parse: {}", path.display()))
	}

	pub fn parse(text: &str) -> Result<Self> {
		toml::from_str(text).context("parse: invalid project.toml")
	}
}
