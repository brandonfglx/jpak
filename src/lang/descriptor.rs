use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use anyhow::{Result, anyhow};
use regex::Regex;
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
	pub switchables: Vec<SwitchableDescriptor>,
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
	pub release: Option<String>,
	pub output: Option<String>,
	pub provider: Option<String>,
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
	#[serde(skip)]
	pub version_regex_compiled: Option<Regex>,
	#[serde(default)]
	pub version_key: Option<String>,
	#[serde(default)]
	pub version_major: bool,
	#[serde(default)]
	pub required: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SwitchableDescriptor {
	pub id: String,
	#[serde(default)]
	pub aliases: Vec<String>,
	#[serde(default)]
	pub display_name: Option<String>,
	#[serde(default)]
	pub tools: Vec<String>,
	#[serde(default)]
	pub home_env: Vec<String>,
	#[serde(default)]
	pub selector_version_key: Option<String>,
	#[serde(default)]
	pub selector_vendor_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TemplateFile {
	pub path: String,
	pub contents: String,
}

pub fn embedded() -> Result<Arc<Vec<Arc<LanguageDescriptor>>>> {
	static CACHE: OnceLock<Result<Arc<Vec<Arc<LanguageDescriptor>>>, String>> = OnceLock::new();

	let cached = CACHE.get_or_init(|| {
		let mut descs = Vec::new();

		for text in crate::lang::EMBEDDED_LANGUAGES {
			let mut desc: LanguageDescriptor = toml::from_str(text).map_err(|error| {
				format!("failed to parse embedded language descriptor: {error}")
			})?;

			for tool in &mut desc.tools {
				if let Some(pattern) = &tool.version_regex {
					tool.version_regex_compiled = Some(Regex::new(pattern).map_err(|error| {
						format!(
							"failed to compile version regex for tool {}: {error}",
							tool.key
						)
					})?);
				}
			}

			descs.push(Arc::new(desc));
		}

		Ok(Arc::new(descs))
	});

	cached
		.as_ref()
		.map(Arc::clone)
		.map_err(|error| anyhow!(error.clone()))
}

pub fn find(id: &str) -> Result<Option<Arc<LanguageDescriptor>>> {
	for desc in embedded()?.iter() {
		if desc.id.eq_ignore_ascii_case(id)
			|| desc
				.aliases
				.iter()
				.any(|alias| alias.eq_ignore_ascii_case(id))
		{
			return Ok(Some(Arc::clone(desc)));
		}
	}

	Ok(None)
}
