use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::lang::descriptor::{self, LanguageDescriptor, SwitchableDescriptor};
use crate::lang::detect::{find_all_on_path, find_on_path, is_exe, probe_version, resolve_exe};
use crate::project::Project;

#[derive(Debug, Clone)]
pub struct Installation {
	pub home: PathBuf,
	pub tools: BTreeMap<String, PathBuf>,
	pub java_version: Option<String>,
	pub java_major: Option<u32>,
	pub vendor: Option<String>,
	pub vendor_id: Option<String>,
	pub source: String,
}

pub fn discover(
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
) -> Result<Vec<Installation>> {
	let mut candidates: Vec<(PathBuf, String)> = Vec::new();

	for name in &switchable.home_env {
		let Some(value) = env::var_os(name) else {
			continue;
		};

		if let Some(home) = env_candidate(&PathBuf::from(value)) {
			candidates.push((home, name.clone()));
		}
	}

	for dir in standard_dirs() {
		for home in candidate_homes(&dir) {
			candidates.push((home, dir.display().to_string()));
		}
	}

	for tool in tool_descriptors(desc, switchable) {
		let Some(name) = tool.names.first() else {
			continue;
		};

		for exe in find_all_on_path(name) {
			let exe = fs::canonicalize(&exe).unwrap_or(exe);
			candidates.push((home_from_exe(&exe), "PATH".to_string()));
		}
	}

	let mut seen: Vec<PathBuf> = Vec::new();
	let mut unique: Vec<(PathBuf, String)> = Vec::new();

	for (home, source) in candidates {
		let key = canonical(&home);

		if seen.contains(&key) {
			continue;
		}

		seen.push(key);
		unique.push((home, source));
	}

	let mut installations: Vec<Installation> = Vec::new();

	for (home, source) in unique {
		let Some(installation) = probe_home(desc, switchable, &home, &source)? else {
			continue;
		};

		installations.push(installation);
	}

	sort_installations(&mut installations);

	Ok(installations)
}

pub fn from_home(
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
	home: &Path,
) -> Result<Option<Installation>> {
	let Some(home) = normalize_home(home) else {
		return Ok(None);
	};

	probe_home(desc, switchable, &home, "explicit path")
}

pub fn resolve_selector(
	installations: &[Installation],
	major: u32,
	vendor_id: Option<&str>,
	java_home: Option<&Path>,
) -> Option<Installation> {
	let mut matches: Vec<&Installation> = installations
		.iter()
		.filter(|installation| installation.java_major == Some(major))
		.collect();

	if let Some(vendor_id) = vendor_id {
		let preferred: Vec<&Installation> = matches
			.iter()
			.filter(|installation| installation.vendor_id.as_deref() == Some(vendor_id))
			.copied()
			.collect();

		if !preferred.is_empty() {
			matches = preferred;
		}
	}

	if let Some(java_home) = java_home {
		let java_home = canonical(java_home);

		if let Some(installation) = matches
			.iter()
			.find(|installation| canonical(&installation.home) == java_home)
		{
			return Some((*installation).clone());
		}
	}

	matches.first().map(|installation| (*installation).clone())
}

pub fn resolve_for_project(
	project: &Project,
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
) -> Result<Option<Installation>> {
	let Some((major, vendor_id)) = selector_for_project(project, switchable) else {
		return Ok(None);
	};
	let java_home = switchable
		.home_env
		.first()
		.and_then(|name| env::var_os(name))
		.map(PathBuf::from);
	let key = format!(
		"{}:{}:{}:{}",
		switchable.id,
		major,
		vendor_id.as_deref().unwrap_or(""),
		java_home
			.as_ref()
			.map(|home| home.to_string_lossy())
			.unwrap_or_default()
	);

	project.cached_toolchain(key, || {
		let installations = discover(desc, switchable)?;

		if let Some(installation) = resolve_selector(
			&installations,
			major,
			vendor_id.as_deref(),
			java_home.as_deref(),
		) {
			return Ok(Some(installation));
		}

		let mut sources: Vec<String> = installations
			.iter()
			.map(|installation| installation.source.clone())
			.collect();
		sources.sort();
		sources.dedup();

		anyhow::bail!(
			"resolve: no {} {} installation found on this machine (searched: {}); run `jpak switch {}` to list available installations",
			vendor_id.as_deref().unwrap_or(""),
			major,
			if sources.is_empty() {
				switchable.home_env.join(", ")
			} else {
				sources.join(", ")
			},
			switchable.id
		)
	})
}

pub fn native_image_for(
	project: &Project,
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
) -> Result<(Installation, PathBuf)> {
	let floor = release_major(project, desc, switchable)
		.or_else(|| selector_for_project(project, switchable).map(|(major, _)| major));

	if let Some(raw) = lang_string(project, "native-image").filter(|raw| !raw.trim().is_empty()) {
		let raw = raw.trim();
		let exe = resolve_named_exe(raw).with_context(|| {
			format!("native_image_for: native-image override not found: {}", raw)
		})?;
		let home = home_from_exe(&exe);
		let installation = from_home(desc, switchable, &home)?.with_context(|| {
			format!(
				"native_image_for: native-image override '{}' does not belong to a recognized {} home: {}",
				exe.display(),
				switchable.id,
				home.display()
			)
		})?;
		let major = installation.java_major.with_context(|| {
			format!(
				"native_image_for: could not determine Java version of native-image override home: {}",
				home.display()
			)
		})?;

		if let Some(floor) = floor {
			if major < floor {
				anyhow::bail!(
					"native_image_for: native-image override '{}' is Java {} but the project SDK version is {}",
					exe.display(),
					major,
					floor
				);
			}
		}

		if let Some((selector_major, _)) = selector_for_project(project, switchable) {
			if major != selector_major {
				eprintln!(
					"warning: native-image override '{}' is Java {} but the selected {} is Java {}",
					exe.display(),
					major,
					switchable.id,
					selector_major
				);
			}
		}

		return Ok((installation, exe));
	}

	let Some(installation) = resolve_for_project(project, desc, switchable)? else {
		anyhow::bail!(
			"native_image_for: no {} selected for this project; run `jpak switch {}` or set `native-image` in project.toml",
			switchable.id,
			switchable.id
		);
	};

	let Some(exe) = installation.tools.get("native-image") else {
		if installation.vendor_id.as_deref() == Some("graalvm") {
			anyhow::bail!(
				"native_image_for: selected {} {} ({}) has no 'native-image'; install it with `gu install native-image` or select a different {}",
				switchable.id,
				installation.home.display(),
				installation.vendor.as_deref().unwrap_or("unknown vendor"),
				switchable.id
			);
		}

		anyhow::bail!(
			"native_image_for: selected {} {} ({}) has no 'native-image'; run `jpak switch {} graalvm` or set `native-image` in project.toml",
			switchable.id,
			installation.home.display(),
			installation.vendor.as_deref().unwrap_or("unknown vendor"),
			switchable.id
		);
	};

	if let (Some(floor), Some(major)) = (floor, installation.java_major) {
		if major < floor {
			anyhow::bail!(
				"native_image_for: selected {} is Java {} but the project SDK version is {}",
				switchable.id,
				major,
				floor
			);
		}
	}

	Ok((installation.clone(), exe.clone()))
}

fn resolve_named_exe(raw: &str) -> Option<PathBuf> {
	let path = PathBuf::from(raw);

	if path.is_absolute() {
		return resolve_exe(path);
	}

	if raw.contains('/') || raw.contains('\\') {
		if let Ok(absolute) = std::path::absolute(&path) {
			if let Some(exe) = resolve_exe(absolute) {
				return Some(exe);
			}
		}
	}

	find_on_path(raw)
}

fn release_major(
	project: &Project,
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
) -> Option<u32> {
	for tool in &switchable.tools {
		let key = desc
			.tools
			.iter()
			.find(|descriptor| &descriptor.key == tool)
			.and_then(|descriptor| descriptor.version_key.as_deref())?;

		if let Some(version) = lang_string(project, key) {
			return major_from_version(&version);
		}
	}

	None
}

pub fn apply_selector_vars(project: &Project, vars: &mut BTreeMap<String, String>) -> Result<()> {
	let Some(desc) = descriptor::find(&project.config().project.lang)? else {
		return Ok(());
	};

	for switchable in &desc.switchables {
		let resolved = resolve_for_project(project, &desc, switchable)?;
		let vendor_id = switchable
			.selector_vendor_key
			.as_deref()
			.and_then(|key| lang_string(project, key));

		if let (Some(resolved), Some(vendor_id)) = (&resolved, &vendor_id) {
			if resolved.vendor_id.as_deref() != Some(vendor_id.as_str()) {
				eprintln!(
					"warning: preferred {} vendor '{}' not available; using {}",
					switchable.id,
					vendor_id,
					resolved.home.display()
				);
			}
		}

		for tool in &switchable.tools {
			if lang_string(project, tool).is_some() {
				continue;
			}

			let resolved_tool = resolved
				.as_ref()
				.and_then(|installation| installation.tools.get(tool));

			if let Some(path) = resolved_tool {
				vars.insert(tool.clone(), path.display().to_string());
				continue;
			}

			vars.remove(tool);

			if resolved.is_none() {
				if let Some(name) = desc
					.tools
					.iter()
					.find(|descriptor| &descriptor.key == tool)
					.and_then(|descriptor| descriptor.names.first())
				{
					vars.insert(tool.clone(), name.clone());
				}
			}
		}
	}

	Ok(())
}

pub fn selector_for_project(
	project: &Project,
	switchable: &SwitchableDescriptor,
) -> Option<(u32, Option<String>)> {
	let key = switchable.selector_version_key.as_deref()?;
	let version = lang_string(project, key)?;
	let major = major_from_version(&version)?;
	let vendor_id = switchable
		.selector_vendor_key
		.as_deref()
		.and_then(|key| lang_string(project, key));

	Some((major, vendor_id))
}

pub fn lang_string(project: &Project, key: &str) -> Option<String> {
	match project.config().lang.vals.get(key) {
		Some(toml::Value::String(val)) => Some(val.clone()),
		Some(toml::Value::Integer(val)) => Some(val.to_string()),
		_ => None,
	}
}

pub fn probe_home(
	desc: &LanguageDescriptor,
	switchable: &SwitchableDescriptor,
	home: &Path,
	source: &str,
) -> Result<Option<Installation>> {
	let mut tools: BTreeMap<String, PathBuf> = BTreeMap::new();

	for tool in tool_descriptors(desc, switchable) {
		let Some(name) = tool.names.first() else {
			continue;
		};

		if let Some(exe) = resolve_exe(home.join("bin").join(name)) {
			tools.insert(tool.key.clone(), exe);
		}
	}

	let required: Vec<&str> = tool_descriptors(desc, switchable)
		.iter()
		.filter(|tool| tool.required)
		.map(|tool| tool.key.as_str())
		.collect();

	if required.is_empty() {
		if tools.is_empty() {
			return Ok(None);
		}
	} else if required.iter().any(|key| !tools.contains_key(*key)) {
		return Ok(None);
	}

	if !looks_like_jdk(home) {
		return Ok(None);
	}

	let release = parse_release(&home.join("release"));
	let mut java_version = release.get("JAVA_VERSION").cloned();
	let vendor = release
		.get("IMPLEMENTOR_VERSION")
		.or_else(|| release.get("IMPLEMENTOR"))
		.cloned();

	if java_version.is_none() {
		for tool in tool_descriptors(desc, switchable) {
			if let Some(exe) = tools.get(&tool.key) {
				if tool.version_regex_compiled.is_some() {
					java_version = probe_version(
						exe,
						&tool.version_args,
						tool.version_regex_compiled.as_ref(),
						false,
					)?;
					break;
				}
			}
		}
	}

	let mut vendor_id = vendor_id_from(&[
		release.get("IMPLEMENTOR_VERSION").map(String::as_str),
		release.get("IMPLEMENTOR").map(String::as_str),
		vendor.as_deref(),
	]);

	if tools.contains_key("native-image") {
		vendor_id = Some("graalvm".to_string());
	}

	Ok(Some(Installation {
		home: home.to_path_buf(),
		java_major: java_version.as_deref().and_then(major_from_version),
		java_version,
		vendor,
		vendor_id,
		tools,
		source: source.to_string(),
	}))
}

pub fn vendor_id_from(parts: &[Option<&str>]) -> Option<String> {
	let haystack = parts
		.iter()
		.filter_map(|part| *part)
		.map(|part| part.to_ascii_lowercase())
		.collect::<Vec<_>>()
		.join(" ");

	let checked: &[(&str, &[&str])] = &[
		("graalvm", &["graalvm"]),
		("temurin", &["temurin", "adoptium"]),
		("corretto", &["corretto"]),
		("microsoft", &["microsoft"]),
		("zulu", &["zulu", "azul"]),
		("homebrew", &["homebrew"]),
		("oracle", &["oracle"]),
		("openjdk", &["openjdk"]),
	];

	for (id, needles) in checked {
		if needles.iter().any(|needle| haystack.contains(needle)) {
			return Some(id.to_string());
		}
	}

	None
}

pub fn major_from_version(version: &str) -> Option<u32> {
	let clean = version
		.trim()
		.trim_matches('"')
		.split('+')
		.next()
		.unwrap_or_default();
	let parts: Vec<&str> = clean.split('.').collect();

	if parts.len() > 1 && parts[0] == "1" {
		return parts[1].parse().ok();
	}

	parts.first().and_then(|part| part.parse().ok())
}

fn tool_descriptors<'a>(
	desc: &'a LanguageDescriptor,
	switchable: &SwitchableDescriptor,
) -> Vec<&'a crate::lang::descriptor::ToolDescriptor> {
	switchable
		.tools
		.iter()
		.filter_map(|key| desc.tools.iter().find(|tool| &tool.key == key))
		.collect()
}

fn looks_like_jdk(home: &Path) -> bool {
	home.join("release").is_file()
		|| home.join("lib/modules").exists()
		|| home.join("lib/server").is_dir()
}

fn parse_release(path: &Path) -> BTreeMap<String, String> {
	let mut values = BTreeMap::new();
	let Ok(text) = fs::read_to_string(path) else {
		return values;
	};

	for line in text.lines() {
		if let Some((key, value)) = line.split_once('=') {
			values.insert(
				key.trim().to_string(),
				value.trim().trim_matches('"').to_string(),
			);
		}
	}

	values
}

pub(crate) fn canonical(path: &Path) -> PathBuf {
	fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn sort_installations(installations: &mut [Installation]) {
	installations.sort_by(|a, b| {
		b.java_major
			.cmp(&a.java_major)
			.then_with(|| {
				version_key(b.java_version.as_deref()).cmp(&version_key(a.java_version.as_deref()))
			})
			.then_with(|| a.vendor.cmp(&b.vendor))
			.then_with(|| a.home.cmp(&b.home))
	});
}

fn version_key(version: Option<&str>) -> Vec<u32> {
	let Some(version) = version else {
		return Vec::new();
	};

	version
		.split(|ch: char| !ch.is_ascii_digit())
		.filter_map(|part| part.parse().ok())
		.collect()
}

fn env_candidate(value: &Path) -> Option<PathBuf> {
	if value.is_file() {
		return Some(home_from_exe(value));
	}

	normalize_home(value)
}

pub(crate) fn home_from_exe(exe: &Path) -> PathBuf {
	let Some(parent) = exe.parent() else {
		return exe.to_path_buf();
	};

	if parent.file_name().is_some_and(|name| name == "bin") {
		parent.parent().unwrap_or(parent).to_path_buf()
	} else {
		parent.to_path_buf()
	}
}

fn normalize_home(path: &Path) -> Option<PathBuf> {
	let candidates = [
		path.to_path_buf(),
		path.join("Contents/Home"),
		path.join("libexec/openjdk.jdk/Contents/Home"),
	];

	for candidate in candidates {
		if !candidate.is_dir() {
			continue;
		}

		if candidate.join("bin").is_dir() {
			return Some(candidate);
		}
	}

	if is_exe(&path.join("bin/java")) || is_exe(&path.join("bin/javac")) {
		return Some(path.to_path_buf());
	}

	None
}

fn candidate_homes(dir: &Path) -> Vec<PathBuf> {
	let Ok(entries) = fs::read_dir(dir) else {
		return Vec::new();
	};

	let mut homes = Vec::new();

	for entry in entries.filter_map(|entry| entry.ok()) {
		if let Some(home) = normalize_home(&entry.path()) {
			homes.push(home);
		}
	}

	homes
}

#[cfg(target_os = "macos")]
fn standard_dirs() -> Vec<PathBuf> {
	let mut dirs = vec![
		PathBuf::from("/Library/Java/JavaVirtualMachines"),
		PathBuf::from("/System/Library/Java/JavaVirtualMachines"),
		PathBuf::from("/opt/homebrew/opt"),
		PathBuf::from("/usr/local/opt"),
	];

	if let Some(home) = env::var_os("HOME") {
		dirs.push(PathBuf::from(home).join("Library/Java/JavaVirtualMachines"));
	}

	dirs
}

#[cfg(target_os = "linux")]
fn standard_dirs() -> Vec<PathBuf> {
	vec![PathBuf::from("/usr/lib/jvm"), PathBuf::from("/opt")]
}

#[cfg(windows)]
fn standard_dirs() -> Vec<PathBuf> {
	let Some(program_files) = env::var_os("ProgramFiles") else {
		return Vec::new();
	};
	let root = PathBuf::from(program_files);

	[
		"Java",
		"Eclipse Adoptium",
		"Microsoft",
		"Amazon Corretto",
		"BellSoft",
		"Zulu",
		"Oracle",
	]
	.iter()
	.map(|name| root.join(name))
	.collect()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn standard_dirs() -> Vec<PathBuf> {
	Vec::new()
}
