use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::config::edit;
use crate::lang::descriptor::{LanguageDescriptor, SwitchableDescriptor};
use crate::lang::detect::find_on_path;
use crate::lang::toolchain::{self, Installation, canonical, home_from_exe, lang_string};
use crate::project::{PROJECT_CONFIG, Project};

pub fn run(start: &Path, attribute: Option<&str>, value: Option<&str>) -> Result<()> {
	let project = Project::discover(start)?;
	let lang_id = project.config().project.lang.clone();
	let desc = crate::lang::descriptor::find(&lang_id)?
		.with_context(|| format!("switch: no language descriptor for: {}", lang_id))?;

	if attribute.is_none() && value.is_some() {
		bail!(
			"switch: missing attribute (available: {})",
			desc.switchables
				.iter()
				.map(|switchable| switchable.id.as_str())
				.collect::<Vec<_>>()
				.join(", ")
		);
	}

	let switchables: Vec<&SwitchableDescriptor> = match attribute {
		Some(attribute) => vec![resolve_switchable(&desc, attribute)?],
		None => {
			if desc.switchables.is_empty() {
				bail!(
					"switch: {} projects have no switchable attributes configured in {}",
					desc.id,
					PROJECT_CONFIG
				);
			}

			desc.switchables.iter().collect()
		}
	};

	if let Some(value) = value {
		let switchable = switchables[0];
		let display = display_name(switchable);
		let installations = toolchain::discover(&desc, switchable)?;
		let current = current_installation(&project, &desc, switchable, &installations);

		return apply(
			&project,
			&desc,
			switchable,
			&display,
			&installations,
			current,
			value,
		);
	}

	for switchable in switchables {
		let display = display_name(switchable);
		let installations = toolchain::discover(&desc, switchable)?;
		let current = current_installation(&project, &desc, switchable, &installations);

		list(
			&project,
			switchable,
			&display,
			&installations,
			current.as_ref(),
		)?;
	}

	Ok(())
}

fn resolve_switchable<'a>(
	desc: &'a LanguageDescriptor,
	attribute: &str,
) -> Result<&'a SwitchableDescriptor> {
	if desc.switchables.is_empty() {
		bail!(
			"switch: {} projects have no switchable attributes configured in {}",
			desc.id,
			PROJECT_CONFIG
		);
	}

	if let Some(switchable) = desc.switchables.iter().find(|switchable| {
		switchable.id.eq_ignore_ascii_case(attribute)
			|| switchable
				.aliases
				.iter()
				.any(|alias| alias.eq_ignore_ascii_case(attribute))
	}) {
		if switchable.tools.is_empty() {
			bail!(
				"switch: attribute '{}' has no tools configured in {}",
				switchable.id,
				PROJECT_CONFIG
			);
		}

		return Ok(switchable);
	}

	let available = desc
		.switchables
		.iter()
		.map(|switchable| switchable.id.as_str())
		.collect::<Vec<_>>()
		.join(", ");

	bail!(
		"switch: '{}' is not switchable for {} projects (available: {})",
		attribute,
		desc.id,
		available
	)
}

fn list(
	project: &Project,
	switchable: &SwitchableDescriptor,
	display: &str,
	installations: &[Installation],
	current: Option<&Installation>,
) -> Result<()> {
	if installations.is_empty() {
		bail!(
			"switch: no {} installations found (searched {}, PATH, and standard locations)",
			display,
			switchable.home_env.join(", ")
		);
	}

	println!(
		"Available {}s for '{}':",
		display,
		project.config().project.name
	);

	for installation in installations {
		let marker = if current
			.is_some_and(|current| canonical(&current.home) == canonical(&installation.home))
		{
			"*"
		} else {
			" "
		};

		println!(
			" {} {:<14} {:<24} {} ({})",
			marker,
			installation
				.java_version
				.as_deref()
				.or_else(|| installation.java_major.map(|_| ""))
				.unwrap_or("-"),
			vendor_label(installation),
			installation.home.display(),
			installation.source
		);
	}

	match current {
		Some(current) => println!("\nCurrent: {}", format_installation(current)),
		None => println!("\nCurrent: none of the above ({})", legacy_summary(project)),
	}

	println!(
		"\nSwitch with: jpak switch {} <version|path>",
		switchable.id
	);

	Ok(())
}

fn apply(
	project: &Project,
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
	display: &str,
	installations: &[Installation],
	current: Option<Installation>,
	value: &str,
) -> Result<()> {
	let target = resolve_value(desc, switchable, installations, value)?;
	let target_major = target.java_major.with_context(|| {
		format!(
			"switch: could not determine version of: {}",
			target.home.display()
		)
	})?;
	let release_key = release_key(desc, switchable);
	let old_release = release_key
		.as_deref()
		.and_then(|key| lang_string(project, key));
	let old_major = current
		.as_ref()
		.and_then(|current| current.java_major)
		.or_else(|| {
			old_release
				.as_deref()
				.and_then(toolchain::major_from_version)
		});
	let legacy_keys: Vec<String> = switchable
		.tools
		.iter()
		.filter(|key| lang_string(project, key).is_some())
		.cloned()
		.collect();
	let selector_matches = switchable
		.selector_version_key
		.as_deref()
		.is_some_and(|key| {
			lang_string(project, key).as_deref() == Some(target_major.to_string().as_str())
		});

	if !legacy_keys.is_empty()
		|| !selector_matches
		|| old_release.as_deref() != Some(target_major.to_string().as_str())
	{
		let old_label = match &current {
			Some(current) => format_installation(current),
			None => format!("none of the above ({})", legacy_summary(project)),
		};
		let missing: Vec<String> = switchable
			.tools
			.iter()
			.filter_map(|key| desc.tools.iter().find(|tool| &tool.key == key))
			.filter(|tool| {
				tool.key != "native-image"
					&& !tool.required
					&& !target.tools.contains_key(&tool.key)
			})
			.filter_map(|tool| tool.names.first().cloned())
			.collect();

		println!(
			"Notice: switching the {} also changes the project SDK version.",
			display
		);
		println!(
			"  {}: {} -> {}",
			display,
			old_label,
			format_installation(&target)
		);

		if let Some(key) = &release_key {
			println!(
				"  SDK: {} {} -> {}",
				key,
				old_release.as_deref().unwrap_or("unset"),
				target_major
			);
		}

		if let (Some(old_major), Some(key)) = (old_major, &release_key) {
			if target_major < old_major {
				println!(
					"Notice: this lowers the project SDK version ({} {} -> {}); code using APIs or language features above {} will fail to compile.",
					key, old_major, target_major, target_major
				);
			}
		}

		for name in &missing {
			println!(
				"Notice: this {} has no {}; steps needing it will fail until a {} providing it is selected.",
				display, name, display
			);
		}

		if !legacy_keys.is_empty() {
			println!(
				"Notice: removing absolute tool paths from {} ({}); tools will now be resolved from the selected {} ({}, {}) on each machine. Machines without that {} will fail resolution until switched.",
				PROJECT_CONFIG,
				legacy_keys.join(", "),
				display,
				target_major,
				target.vendor_id.as_deref().unwrap_or("any vendor"),
				display
			);
		}
	} else {
		println!("switch: already using {}", format_installation(&target));
		return Ok(());
	}

	let mut values: BTreeMap<String, Option<String>> = BTreeMap::new();

	for tool in &switchable.tools {
		values.insert(tool.clone(), None);
	}

	if let Some(key) = &switchable.selector_version_key {
		values.insert(key.clone(), Some(target_major.to_string()));
	}

	if let Some(key) = &switchable.selector_vendor_key {
		values.insert(key.clone(), target.vendor_id.clone());
	}

	if let Some(key) = &release_key {
		values.insert(key.clone(), Some(target_major.to_string()));
	}

	edit::set_lang_values(&project.config_file(), &values)?;

	println!(
		"Switched '{}' {} to {}",
		project.config().project.name,
		display,
		format_installation(&target)
	);

	if let Some(key) = &release_key {
		println!(
			"Project SDK version ({}): {} -> {}",
			key,
			old_release.as_deref().unwrap_or("unset"),
			target_major
		);
	}

	println!("Next: jpak run");

	Ok(())
}

fn resolve_value(
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
	installations: &[Installation],
	value: &str,
) -> Result<Installation> {
	let path_like = value.contains('/') || value.contains('\\') || Path::new(value).is_absolute();

	if path_like {
		let path = std::path::absolute(value)
			.with_context(|| format!("switch: failed to resolve: {}", value))?;

		if let Some(installation) = toolchain::from_home(desc, switchable, &path)? {
			return Ok(installation);
		}

		bail!(
			"switch: not a valid {} installation: {}",
			switchable.id,
			path.display()
		);
	}

	let exact: Vec<&Installation> = installations
		.iter()
		.filter(|installation| installation.java_version.as_deref() == Some(value))
		.collect();

	if let Some(installation) = exactly_one(exact, value)? {
		return Ok(installation);
	}

	if let Some(major) = toolchain::major_from_version(value) {
		let by_major: Vec<&Installation> = installations
			.iter()
			.filter(|installation| installation.java_major == Some(major))
			.collect();

		if let Some(installation) = exactly_one(by_major, value)? {
			return Ok(installation);
		}
	}

	let needle = value.to_ascii_lowercase();
	let by_text: Vec<&Installation> = installations
		.iter()
		.filter(|installation| {
			[
				installation.vendor.as_deref().unwrap_or_default(),
				installation.vendor_id.as_deref().unwrap_or_default(),
				installation.java_version.as_deref().unwrap_or_default(),
				installation.home.to_string_lossy().as_ref(),
			]
			.iter()
			.any(|haystack| haystack.to_ascii_lowercase().contains(&needle))
		})
		.collect();

	if let Some(installation) = exactly_one(by_text, value)? {
		return Ok(installation);
	}

	bail!(
		"switch: no {} installation matches '{}'\nAvailable:\n{}",
		switchable.id,
		value,
		format_all(installations)
	)
}

fn exactly_one<'a>(matches: Vec<&'a Installation>, value: &str) -> Result<Option<Installation>> {
	match matches.len() {
		0 => Ok(None),
		1 => Ok(Some(matches[0].clone())),
		_ => bail!(
			"switch: '{}' matches multiple installations; use a full path:\n{}",
			value,
			matches
				.iter()
				.map(|installation| format!("  {}", format_installation(installation)))
				.collect::<Vec<_>>()
				.join("\n")
		),
	}
}

fn current_installation(
	project: &Project,
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
	installations: &[Installation],
) -> Option<Installation> {
	if let Some((major, vendor_id)) = toolchain::selector_for_project(project, switchable) {
		let java_home = switchable
			.home_env
			.first()
			.and_then(|name| env::var_os(name))
			.map(PathBuf::from);

		if let Some(installation) = toolchain::resolve_selector(
			installations,
			major,
			vendor_id.as_deref(),
			java_home.as_deref(),
		) {
			return Some(installation);
		}
	}

	let first = switchable.tools.first()?;
	let raw = lang_string(project, first)?;
	let path = PathBuf::from(&raw);
	let exe = if path.is_absolute() {
		path
	} else {
		find_on_path(&raw)?
	};
	let home = home_from_exe(&exe);

	toolchain::from_home(desc, switchable, &home).ok().flatten()
}

fn release_key(desc: &LanguageDescriptor, switchable: &SwitchableDescriptor) -> Option<String> {
	let first = switchable.tools.first()?;

	desc.tools
		.iter()
		.find(|tool| &tool.key == first)
		.and_then(|tool| tool.version_key.clone())
}

fn legacy_summary(project: &Project) -> String {
	project
		.config()
		.lang
		.vals
		.get("compiler")
		.and_then(|val| match val {
			toml::Value::String(val) => Some(format!("compiler: {}", val)),
			_ => None,
		})
		.unwrap_or_else(|| "no toolchain pinned".to_string())
}

fn display_name(switchable: &SwitchableDescriptor) -> String {
	switchable
		.display_name
		.clone()
		.unwrap_or_else(|| switchable.id.clone())
}

fn vendor_label(installation: &Installation) -> &str {
	installation
		.vendor
		.as_deref()
		.or(installation.vendor_id.as_deref())
		.unwrap_or("unknown")
}

fn format_installation(installation: &Installation) -> String {
	format!(
		"{} ({}) {}",
		installation
			.java_version
			.as_deref()
			.unwrap_or("unknown version"),
		vendor_label(installation),
		installation.home.display()
	)
}

fn format_all(installations: &[Installation]) -> String {
	installations
		.iter()
		.map(|installation| format!("  {}", format_installation(installation)))
		.collect::<Vec<_>>()
		.join("\n")
}
