use anyhow::{Context, Result};
use roxmltree::Document;

use crate::utils::xml::{child, text};

pub fn latest(xml: &str) -> Result<String> {
	let doc = Document::parse(xml).context("latest: invalid XML")?;
	let root = doc.root_element();
	let versioning = child(root, "versioning").context("latest: missing versioning")?;

	if let Some(rel) = child(versioning, "release").and_then(|node| text(node)) {
		return Ok(rel);
	}

	if let Some(latest) = child(versioning, "latest").and_then(|node| text(node)) {
		return Ok(latest);
	}

	let versions = child(versioning, "versions").context("latest: missing versions")?;

	versions
		.children()
		.filter(|node| node.is_element() && node.tag_name().name() == "version")
		.filter_map(|node| text(node))
		.next_back()
		.context("latest: no versions")
}
