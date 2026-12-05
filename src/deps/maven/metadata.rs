use anyhow::{Context, Result};
use roxmltree::Document;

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

fn child<'a, 'inp>(
	node: roxmltree::Node<'a, 'inp>,
	name: &str,
) -> Option<roxmltree::Node<'a, 'inp>> {
	node.children()
		.find(|child| child.is_element() && child.tag_name().name() == name)
}

fn text(node: roxmltree::Node<'_, '_>) -> Option<String> {
	node.text()
		.map(str::trim)
		.filter(|txt| !txt.is_empty())
		.map(str::to_string)
}
