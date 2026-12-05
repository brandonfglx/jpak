use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use toml_edit::{DocumentMut, Item, Table, TableLike, value};

pub fn add(path: &Path, key: &str, version: &str) -> Result<()> {
	let mut doc = load(path)?;

	deps_mut(&mut doc)?.insert(key, value(version));

	write(path, &doc)
}

pub fn rm(path: &Path, key: &str) -> Result<bool> {
	let mut doc = load(path)?;
	let rem = deps_mut(&mut doc)?.remove(key).is_some();

	if rem {
		write(path, &doc)?;
	}

	Ok(rem)
}

fn load(path: &Path) -> Result<DocumentMut> {
	let text = fs::read_to_string(path)
		.with_context(|| format!("load: failed to read: {}", path.display()))?;
	text.parse::<DocumentMut>()
		.with_context(|| format!("load: failed to parse: {}", path.display()))
}

fn deps_mut(doc: &mut DocumentMut) -> Result<&mut dyn TableLike> {
	if !doc.contains_key("deps") || doc["deps"].is_none() {
		doc["deps"] = Item::Table(Table::new());
	}

	doc["deps"]
		.as_table_like_mut()
		.context("deps_mut: [deps] must be a TOML table")
}

fn write(path: &Path, doc: &DocumentMut) -> Result<()> {
	let temp = path.with_extension("toml.tmp");

	fs::write(&temp, doc.to_string())
		.with_context(|| format!("write: failed to write: {}", temp.display()))?;
	fs::rename(&temp, path).with_context(|| {
		format!(
			"write: failed to move: {} -> {}",
			temp.display(),
			path.display()
		)
	})?;

	Ok(())
}
