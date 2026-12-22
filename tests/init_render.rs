use std::path::PathBuf;

use jpak::commands::init::render::descriptor_config;
use jpak::config::{Config, PathsConfig};
use jpak::lang::descriptor;
use jpak::lang::detect::Detection;

fn detection(key: &str, invoc: &str) -> Detection {
	Detection {
		key: key.to_string(),
		invoc: invoc.to_string(),
		path: None,
		home: None,
		version: None,
		version_key: None,
		required: false,
	}
}

#[test]
fn descriptor_config_is_minimal_and_unpinned() {
	let desc = descriptor::find("java").unwrap().unwrap();

	let mut compiler = detection("compiler", "/opt/fake/bin/javac");
	compiler.path = Some(PathBuf::from("/opt/fake/bin/javac"));
	compiler.home = Some(PathBuf::from("/opt/fake"));
	compiler.version = Some("99".to_string());
	compiler.version_key = Some("release".to_string());
	compiler.required = true;

	let text = descriptor_config("demo", &desc, &[compiler]).unwrap();

	assert!(text.contains("name = \"demo\""), "{text}");
	assert!(text.contains("lang = \"java\""), "{text}");
	assert!(!text.contains("/opt/fake"), "{text}");
	assert!(!text.contains("[lang]"), "{text}");
	assert!(!text.contains("[paths]"), "{text}");
	assert!(!text.contains("[repos]"), "{text}");
	assert!(!text.contains("{compiler}"), "{text}");
	assert!(!text.contains("repo1.maven.org"), "{text}");
	assert!(!text.contains("jdk-version"), "{text}");

	let config = Config::parse(&text).unwrap();
	assert_eq!(config.project.name, "demo");
	assert_eq!(config.project.lang, "java");
	assert_eq!(config.project.version, "0.0.1");
	assert_eq!(config.paths, PathsConfig::default());
	assert!(config.lang.build.is_none());
	assert!(config.lang.run.is_none());
	assert!(config.lang.main.is_none());
	assert!(config.lang.exts.is_empty());
	assert!(config.lang.test_deps.is_empty());
	assert!(config.repos.is_empty());
}

#[test]
fn non_switchable_tool_detections_are_written() {
	let desc = descriptor::find("java").unwrap().unwrap();

	let mut tool = detection("frobnicate", "frob");
	tool.version = Some("3".to_string());
	tool.version_key = Some("frob-version".to_string());

	let text = descriptor_config("demo", &desc, &[tool]).unwrap();

	assert!(text.contains("[lang]"), "{text}");
	assert!(text.contains("frobnicate = \"frob\""), "{text}");
	assert!(text.contains("frob-version = \"3\""), "{text}");

	let config = Config::parse(&text).unwrap();
	assert_eq!(
		config
			.lang
			.vals
			.get("frobnicate")
			.and_then(|val| val.as_str()),
		Some("frob")
	);
}

#[test]
fn non_default_descriptor_paths_are_written() {
	let mut desc = descriptor::find("java").unwrap().unwrap();
	std::sync::Arc::make_mut(&mut desc).defaults.src = Some("source".to_string());

	let text = descriptor_config("demo", &desc, &[]).unwrap();

	assert!(text.contains("[paths]"), "{text}");
	assert!(text.contains("src = \"source\""), "{text}");
	assert!(!text.contains("tests = "), "{text}");
	assert!(!text.contains("build = "), "{text}");

	let config = Config::parse(&text).unwrap();
	assert_eq!(config.paths.src, "source");
	assert_eq!(config.paths.tests, "tests");
	assert_eq!(config.paths.build, "build");
}
