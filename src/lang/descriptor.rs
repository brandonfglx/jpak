use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct TestDescriptor {
	#[serde(default)]
	pub output: Option<String>,
	#[serde(default)]
	pub main: Option<String>,
	#[serde(default)]
	pub deps: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct PakDescriptor {
	#[serde(default)]
	pub output: Option<String>,
	#[serde(default, rename = "type")]
	pub kind: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct LanguageDescriptor {
	pub id: String,
	pub display_name: String,
	#[serde(default)]
	pub aliases: Vec<String>,
	#[serde(default)]
	pub exts: Vec<String>,
	#[serde(default)]
	pub ide: Option<String>,
	#[serde(default)]
	pub test: TestDescriptor,
	#[serde(default)]
	pub pak: PakDescriptor,
	#[serde(default)]
	pub defaults: DescriptorDefaults,
	#[serde(default)]
	pub repos: BTreeMap<String, String>,
	#[serde(default)]
	pub tools: Vec<ToolDescriptor>,
	#[serde(default)]
	pub cmds: BTreeMap<String, Vec<String>>,
	#[serde(default)]
	pub files: Vec<TemplateFile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DescriptorDefaults {
	pub main: Option<String>,
	pub src: Option<String>,
	pub tests: Option<String>,
	pub build: Option<String>,
	pub provider: Option<String>,
	pub release: Option<String>,
	pub output: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct ToolDescriptor {
	pub key: String,
	#[serde(default)]
	pub names: Vec<String>,
	#[serde(default)]
	pub env: Vec<String>,
	#[serde(default)]
	pub env_subdir: Option<String>,
	#[serde(default)]
	pub version_args: Vec<String>,
	#[serde(default)]
	pub version_regex: Option<String>,
	#[serde(default)]
	pub version_key: Option<String>,
	#[serde(default)]
	pub version_major: bool,
	#[serde(default)]
	pub required: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TemplateFile {
	pub path: String,
	pub contents: String,
}

pub fn embedded() -> Result<Vec<LanguageDescriptor>> {
	let mut descs = Vec::new();

	for text in crate::lang::EMBEDDED_LANGUAGES {
		let desc = toml::from_str(text).context("failed to parse embedded language descriptor")?;
		descs.push(desc);
	}

	Ok(descs)
}

pub fn find(id: &str) -> Result<Option<LanguageDescriptor>> {
	for desc in embedded()? {
		if desc.id.to_lowercase() == id.to_lowercase()
			|| desc
				.aliases
				.iter()
				.any(|alias| alias.to_lowercase() == id.to_lowercase())
		{
			return Ok(Some(desc));
		}
	}

	Ok(None)
}
