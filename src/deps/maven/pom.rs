use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use roxmltree::{Document, Node};

#[derive(Debug, Clone, Default)]
pub struct Pom {
	pub group_id: Option<String>,
	pub artifact_id: String,
	pub version: Option<String>,
	pub pkg: Option<String>,
	pub parent: Option<Parent>,
	pub properties: BTreeMap<String, String>,
	pub dep_management: Vec<Dependency>,
	pub deps: Vec<Dependency>,
}

#[derive(Debug, Clone)]
pub struct Parent {
	pub group_id: String,
	pub artifact_id: String,
	pub version: String,
}

#[derive(Debug, Clone, Default)]
pub struct Dependency {
	pub group_id: String,
	pub artifact_id: String,
	pub version: Option<String>,
	pub scope: Option<String>,
	pub dep_type: Option<String>,
	pub classifier: Option<String>,
	pub optional: bool,
	pub exclusions: Vec<Exclusion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
	pub group_id: String,
	pub artifact_id: String,
}

impl Pom {
	pub fn parse(xml: &str) -> Result<Self> {
		let doc = Document::parse(xml).context("parse: invalid XML")?;
		let project = doc.root_element();

		if project.tag_name().name() != "project" {
			bail!("parse: root element is not <project>");
		}

		let parent = child(project, "parent").map(parse_parent).transpose()?;
		let artifact_id = child_text(project, "artifactId").context("parse: missing artifactId")?;
		let group_id = child_text(project, "groupId");
		let version = child_text(project, "version");
		let pkg = child_text(project, "packaging");
		let properties = parse_properties(project);
		let dep_management = child(project, "dependencyManagement")
			.and_then(|node| child(node, "dependencies"))
			.map(parse_dependencies)
			.transpose()?
			.unwrap_or_default();
		let deps = child(project, "dependencies")
			.map(parse_dependencies)
			.transpose()?
			.unwrap_or_default();

		Ok(Self {
			group_id,
			artifact_id,
			version,
			pkg,
			parent,
			properties,
			dep_management,
			deps,
		})
	}
}

impl Dependency {
	pub fn key(&self) -> String {
		format!("{}:{}", self.group_id, self.artifact_id)
	}
}

pub fn interpolate(val: &str, props: &BTreeMap<String, String>) -> String {
	let mut out = String::new();
	let mut rest = val;

	while let Some(start) = rest.find("${") {
		out.push_str(&rest[..start]);

		let after = &rest[start + 2..];

		if let Some(end) = after.find('}') {
			let key = &after[..end];

			if let Some(repl) = props.get(key) {
				out.push_str(repl);
				rest = &after[end + 1..];
				continue;
			}
		}

		out.push_str("${");
		rest = after;
	}

	out.push_str(rest);
	out
}

pub fn resolve_properties(
	raw: &BTreeMap<String, String>,
	parent: Option<&BTreeMap<String, String>>,
	builtins: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
	let mut props = parent.cloned().unwrap_or_default();

	for (key, val) in raw {
		props.insert(key.clone(), val.clone());
	}

	for (key, val) in builtins {
		props.insert(key.clone(), val.clone());
	}

	for _ in 0..32 {
		let snapshot = props.clone();
		let mut changed = false;

		for (key, val) in raw {
			if builtins.contains_key(key) {
				continue;
			}

			let res = interpolate(val, &snapshot);

			if props.get(key) != Some(&res) {
				props.insert(key.clone(), res);
				changed = true;
			}
		}

		if !changed {
			break;
		}
	}

	props
}

fn parse_parent(node: Node<'_, '_>) -> Result<Parent> {
	Ok(Parent {
		group_id: child_text(node, "groupId").context("parse_parent: missing parent groupId")?,
		artifact_id: child_text(node, "artifactId")
			.context("parse_parent: missing parent artifact_id")?,
		version: child_text(node, "version").context("parse_parent: missing parent version")?,
	})
}

fn parse_dependencies(node: Node<'_, '_>) -> Result<Vec<Dependency>> {
	node.children()
		.filter(|child| child.is_element() && child.tag_name().name() == "dependency")
		.map(parse_dependency)
		.collect()
}

fn parse_dependency(node: Node<'_, '_>) -> Result<Dependency> {
	let group_id =
		child_text(node, "groupId").context("parse_dependency: dependency missing groupId")?;
	let artifact_id = child_text(node, "artifactId")
		.context("parse_dependency: dependency missing artifactId")?;
	let optional = child_text(node, "optional")
		.map(|val| val.eq_ignore_ascii_case("true"))
		.unwrap_or(false);
	let exclusions = child(node, "exclusions")
		.map(parse_exclusions)
		.transpose()?
		.unwrap_or_default();

	Ok(Dependency {
		group_id,
		artifact_id,
		version: child_text(node, "version"),
		scope: child_text(node, "scope"),
		dep_type: child_text(node, "type"),
		classifier: child_text(node, "classifier"),
		optional,
		exclusions,
	})
}

fn parse_exclusions(node: Node<'_, '_>) -> Result<Vec<Exclusion>> {
	node.children()
		.filter(|child| child.is_element() && child.tag_name().name() == "exclusion")
		.map(|node| {
			Ok(Exclusion {
				group_id: child_text(node, "groupId")
					.context("parse_exclusions: exclusion missing groupId")?,
				artifact_id: child_text(node, "artifactId")
					.context("parse_exclusions: exclusion missing artifactId")?,
			})
		})
		.collect()
}

fn parse_properties(project: Node<'_, '_>) -> BTreeMap<String, String> {
	let mut props = BTreeMap::new();

	if let Some(node) = child(project, "properties") {
		for prop in node.children().filter(|child| child.is_element()) {
			if let Some(val) = text(prop) {
				props.insert(prop.tag_name().name().to_string(), val);
			}
		}
	}

	props
}

fn child_text(node: Node<'_, '_>, name: &str) -> Option<String> {
	child(node, name).and_then(text)
}

fn child<'a, 'inp>(node: Node<'a, 'inp>, name: &str) -> Option<Node<'a, 'inp>> {
	node.children()
		.find(|child| child.is_element() && child.tag_name().name() == name)
}

fn text(node: Node<'_, '_>) -> Option<String> {
	node.text()
		.map(str::trim)
		.filter(|text| !text.is_empty())
		.map(str::to_string)
}
