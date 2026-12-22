use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::lang::descriptor::LanguageDescriptor;
use crate::lang::detect::Detection;
use crate::project::PROJECT_CONFIG;

pub const DEFAULT_VERSION: &str = "0.0.1";

#[derive(Debug, Default)]
pub struct WriteReport {
	pub created: Vec<PathBuf>,
	pub skipped: Vec<PathBuf>,
}

pub fn empty_config(name: &str, version: &str, lang: &str) -> Result<String> {
	let mut doc: DocumentMut = crate::lang::EMPTY_TEMPLATE
		.parse()
		.context("empty_config: failed to parse")?;

	doc["project"]["name"] = value(name);
	doc["project"]["version"] = value(version);
	doc["project"]["lang"] = value(lang);

	Ok(doc.to_string())
}

pub fn descriptor_config(
	name: &str,
	desc: &LanguageDescriptor,
	detections: &[Detection],
) -> Result<String> {
	let mut doc = DocumentMut::new();

	let mut project = Table::new();
	project["name"] = value(name);
	project["lang"] = value(desc.id.as_str());
	doc["project"] = Item::Table(project);

	let mut paths = Table::new();

	for (key, val, default) in [
		("src", desc.defaults.src.as_deref(), "src"),
		("tests", desc.defaults.tests.as_deref(), "tests"),
		("build", desc.defaults.build.as_deref(), "build"),
	] {
		if let Some(val) = val.filter(|val| *val != default) {
			paths[key] = value(val);
		}
	}

	if !paths.is_empty() {
		doc["paths"] = Item::Table(paths);
	}

	let mut lang = Table::new();

	let switchable_tools: Vec<&String> = desc
		.switchables
		.iter()
		.flat_map(|switchable| switchable.tools.iter())
		.collect();

	for detection in detections {
		if switchable_tools.contains(&&detection.key) {
			continue;
		}

		lang[detection.key.as_str()] = value(detection.invoc.as_str());

		if let (Some(key), Some(version)) = (&detection.version_key, &detection.version) {
			lang[key.as_str()] = value(version.as_str());
		}
	}

	if !lang.is_empty() {
		doc["lang"] = Item::Table(lang);
	}

	if !desc.repos.is_empty() {
		doc["repos"] = Item::Table(string_table(&desc.repos));
	}

	Ok(doc.to_string())
}

fn string_table(map: &std::collections::BTreeMap<String, String>) -> Table {
	let mut table = Table::new();

	for (key, val) in map {
		table[key.as_str()] = value(val.as_str());
	}

	table
}

pub fn write_templates(root: &Path, desc: &LanguageDescriptor) -> Result<WriteReport> {
	let mut report = WriteReport::default();

	for template in &desc.files {
		let rel = Path::new(&template.path);

		if rel.as_os_str().is_empty()
			|| rel.is_absolute()
			|| rel
				.components()
				.any(|comp| !matches!(comp, Component::Normal(_)))
		{
			bail!("write_templates: unsafe template path: {}", template.path);
		}

		let path = root.join(rel);
		if path.exists() {
			report.skipped.push(path);
			continue;
		}

		if let Some(parent) = path.parent() {
			fs::create_dir_all(parent)
				.with_context(|| format!("failed to create: {}", parent.display()))?;
		}

		fs::write(&path, &template.contents)
			.with_context(|| format!("failed to write: {}", path.display()))?;

		report.created.push(path);
	}

	Ok(report)
}

pub fn ensure_gitignore(root: &Path) -> Result<bool> {
	let path = root.join(".gitignore");

	if !path.exists() {
		fs::write(&path, "/build\n/lib/jpak\n")
			.with_context(|| format!("ensure_gitignore: failed to write: {}", path.display()))?;

		return Ok(true);
	}

	let mut text = fs::read_to_string(&path)
		.with_context(|| format!("ensure_gitignore: failed to read: {}", path.display()))?;

	if text.lines().any(|line| {
		matches!(
			line.trim(),
			"/lib/jpak" | "/lib/jpak/" | "lib/jpak" | "lib/jpak/"
		)
	}) {
		return Ok(false);
	}

	if !text.is_empty() && !text.ends_with('\n') {
		text.push('\n');
	}

	text.push_str("/lib/jpak\n");

	fs::write(&path, text)
		.with_context(|| format!("ensure_gitignore: failed to write: {}", path.display()))?;

	Ok(true)
}

// Writes to a .tmp copy before moving into project.toml
pub fn write_config(root: &Path, contents: &str) -> Result<PathBuf> {
	let path = root.join(PROJECT_CONFIG);
	let temp = root.join(".jpak-project.toml.tmp");

	fs::write(&temp, contents).with_context(|| format!("failed to write: {}", temp.display()))?;

	fs::rename(&temp, &path)
		.with_context(|| format!("failed to rename: {} -> {}", temp.display(), path.display()))?;

	Ok(path)
}
