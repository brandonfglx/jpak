use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use toml_edit::{DocumentMut, Item, Table, TableLike, value};

use crate::utils::fs::write;

pub fn add(path: &Path, key: &str, version: &str) -> Result<()> {
	let mut doc = load(path)?;

	deps_mut(&mut doc)?.insert(key, value(version));

	write(path, doc.to_string().into_bytes())
}

pub fn set_deps(path: &Path, versions: &BTreeMap<String, String>) -> Result<()> {
	if versions.is_empty() {
		return Ok(());
	}

	let mut doc = load(path)?;
	let deps = deps_mut(&mut doc)?;
	let mut changed = false;

	for (key, version) in versions {
		if deps.get(key).and_then(Item::as_str) != Some(version.as_str()) {
			deps.insert(key.as_str(), value(version.as_str()));
			changed = true;
		}
	}

	if changed {
		write(path, doc.to_string().into_bytes())?;
	}

	Ok(())
}

pub fn set_lang_values(path: &Path, values: &BTreeMap<String, Option<String>>) -> Result<()> {
	let mut doc = load(path)?;
	let lang = lang_mut(&mut doc)?;
	let mut changed = false;

	for (key, val) in values {
		match val {
			Some(val) => {
				if lang.get(key).and_then(Item::as_str) != Some(val.as_str()) {
					lang.insert(key, value(val.as_str()));
					changed = true;
				}
			}
			None => {
				if lang.remove(key).is_some() {
					changed = true;
				}
			}
		}
	}

	if changed {
		write(path, doc.to_string().into_bytes())?;
	}

	Ok(())
}

pub fn rm(path: &Path, key: &str) -> Result<bool> {
	let mut doc = load(path)?;
	let rem = deps_mut(&mut doc)?.remove(key).is_some();

	if rem {
		write(path, doc.to_string().into_bytes())?;
	}

	Ok(rem)
}

fn load(path: &Path) -> Result<DocumentMut> {
	let text = fs::read_to_string(path)
		.with_context(|| format!("load: failed to read: {}", path.display()))?;
	text.parse::<DocumentMut>()
		.with_context(|| format!("load: failed to parse: {}", path.display()))
}

fn lang_mut(doc: &mut DocumentMut) -> Result<&mut dyn TableLike> {
	if !doc.contains_key("lang") || doc["lang"].is_none() {
		doc["lang"] = Item::Table(Table::new());
	}

	doc["lang"]
		.as_table_like_mut()
		.context("lang_mut: [lang] must be a TOML table")
}

fn deps_mut(doc: &mut DocumentMut) -> Result<&mut dyn TableLike> {
	if !doc.contains_key("deps") || doc["deps"].is_none() {
		doc["deps"] = Item::Table(Table::new());
	}

	doc["deps"]
		.as_table_like_mut()
		.context("deps_mut: [deps] must be a TOML table")
}
