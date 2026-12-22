use serde::{Deserialize, Serialize};
use serde_inline_default::serde_inline_default;

#[serde_inline_default]
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PathsConfig {
	#[serde_inline_default("src".to_string())]
	pub src: String,
	#[serde_inline_default("tests".to_string())]
	pub tests: String,
	#[serde_inline_default("build".to_string())]
	pub build: String,
}

impl Default for PathsConfig {
	fn default() -> Self {
		Self {
			src: "src".to_string(),
			tests: "tests".to_string(),
			build: "build".to_string(),
		}
	}
}
