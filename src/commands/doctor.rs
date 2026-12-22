use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use toml_edit::{DocumentMut, Item};

use crate::commands::build;
use crate::commands::init::render;
use crate::deps::cache::Cache;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::{LOCK_FILE, Lockfile};
use crate::deps::resolver::Resolver;
use crate::lang::command;
use crate::lang::descriptor::{self, LanguageDescriptor};
use crate::lang::detect::detect_tool;
use crate::lang::toolchain;
use crate::project::Project;
use crate::utils::fs::normalize;

const DEFAULT_VERSION: &str = "0.0.1";
const DEFAULT_CENTRAL: &str = "https://repo1.maven.org/maven2";

pub fn run(start: &Path, fix: bool) -> Result<()> {
	let project = Project::discover(start)?;
	let config = &project.config().clone();
	let desc = descriptor::find(&config.project.lang)?;

	let doc_text = fs::read_to_string(project.config_file()).with_context(|| {
		format!(
			"doctor: failed to read: {}",
			project.config_file().display()
		)
	})?;
	let doc: DocumentMut = doc_text.parse().with_context(|| {
		format!(
			"doctor: failed to parse: {}",
			project.config_file().display()
		)
	})?;

	let mut warnings: Vec<String> = Vec::new();

	if desc.is_none() && !config.project.lang.eq_ignore_ascii_case("custom") {
		warnings.push(format!(
			"unknown language '{}' in project.toml (no descriptor found)",
			config.project.lang
		));
	}

	check_path_config(
		&project,
		"paths.src",
		&config.paths.src,
		true,
		&mut warnings,
	);
	check_path_config(
		&project,
		"paths.tests",
		&config.paths.tests,
		true,
		&mut warnings,
	);
	check_path_config(
		&project,
		"paths.build",
		&config.paths.build,
		false,
		&mut warnings,
	);

	for (name, version) in &config.deps {
		match Coordinate::parse(&format!("{name}:{version}")) {
			Ok(_) => {}
			Err(error) => warnings.push(format!("invalid dependency {name}={version}: {error:#}")),
		}
	}

	for (name, url) in &config.repos {
		if !valid_repo_url(url) {
			warnings.push(format!("repository {name} has invalid URL: {url}"));
		}
	}

	let desc_ref = desc.as_deref();
	let build_template = command::template(config.lang.build.as_deref(), desc_ref, "build");

	if build_template.is_none() {
		warnings.push(
			"build is not configured (no [lang] build command and no descriptor default)"
				.to_string(),
		);
	}

	let effective_main = config
		.lang
		.main
		.clone()
		.or_else(|| desc_ref.and_then(|desc| desc.defaults.main.clone()));

	if let Some(template) = command::template(config.lang.run.as_deref(), desc_ref, "run")
		&& effective_main.is_none()
		&& template.iter().any(|arg| arg.contains("{main}"))
	{
		warnings.push("run command uses {main} but no main class is configured".to_string());
	}

	if desc_ref.is_none() && config.lang.exts.is_empty() && build_template.is_some() {
		warnings.push(
			"no source file extensions configured ([lang] exts is empty and no descriptor provides defaults)"
				.to_string(),
		);
	}

	let pak_configured = config.lang.pak.is_some()
		|| config.lang.pak_native.is_some()
		|| desc_ref.is_some_and(|desc| {
			desc.cmds.contains_key("pak") || desc.cmds.contains_key("pak-native")
		});

	if pak_configured
		&& config
			.project
			.version
			.split('.')
			.next()
			.and_then(|major| major.parse::<u64>().ok())
			== Some(0)
	{
		warnings.push(format!(
			"project version {} starts with 0; jpackage requires a non-zero first version component (pak may fail)",
			config.project.version
		));
	}

	if let Some(desc) = desc_ref {
		for tool in &desc.tools {
			if !tool.required {
				continue;
			}

			match detect_tool(tool) {
				Ok(detection) if detection.path.is_none() => {
					let name = tool
						.names
						.first()
						.cloned()
						.unwrap_or_else(|| tool.key.clone());
					warnings.push(format!(
						"required tool '{}' ({name}) was not found on PATH or via configured environment variables",
						tool.key
					));
				}
				Ok(_) => {}
				Err(error) => warnings.push(format!(
					"failed to detect required tool '{}': {error:#}",
					tool.key
				)),
			}
		}

		for switchable in &desc.switchables {
			if toolchain::selector_for_project(&project, switchable).is_some()
				&& let Err(error) = toolchain::resolve_for_project(&project, desc, switchable)
			{
				warnings.push(format!(
					"selected {} cannot be resolved on this machine: {error:#}",
					switchable.id
				));
			}
		}
	}

	let redundant = redundant_removals(&project, desc_ref, &doc);

	let gitignore_path = project.root().join(".gitignore");
	let gitignore_ok = fs::read_to_string(&gitignore_path)
		.map(|text| {
			text.lines().any(|line| {
				matches!(
					line.trim(),
					"/lib/jpak" | "/lib/jpak/" | "lib/jpak" | "lib/jpak/"
				)
			})
		})
		.unwrap_or(false);

	if !gitignore_ok {
		warnings.push(".gitignore does not ignore /lib/jpak".to_string());
	}

	let mut needs_repair = false;
	let lock_path = project.root().join(LOCK_FILE);

	if lock_path.exists() {
		match Lockfile::load(&lock_path) {
			Ok(lockfile) => {
				if !lockfile.matches(&config.deps) {
					warnings.push(
						"project.lock is out of date with [deps] (run `jpak build` to regenerate)"
							.to_string(),
					);
					needs_repair = true;
				}

				match Cache::new() {
					Ok(cache) => {
						let mut missing = 0usize;

						for pkg in &lockfile.pkgs {
							let Ok(coord) =
								Coordinate::parse(&format!("{}:{}", pkg.name, pkg.version))
							else {
								continue;
							};
							let jar = cache
								.artifact_path(&coord, "jar")
								.map(|path| path.exists())
								.unwrap_or(false);
							let pom = cache
								.artifact_path(&coord, "pom")
								.map(|path| path.exists())
								.unwrap_or(false);

							if !jar && !pom {
								missing += 1;
							}
						}

						if missing > 0 {
							warnings.push(format!(
								"{missing} locked artifact(s) are missing from the cache"
							));
							needs_repair = true;
						}
					}
					Err(error) => warnings.push(format!("cache is unavailable: {error:#}")),
				}
			}
			Err(error) => warnings.push(format!("project.lock cannot be read: {error:#}")),
		}
	} else if !config.deps.is_empty() {
		warnings.push("project.lock is missing (run `jpak build` to generate)".to_string());
		needs_repair = true;
	}

	println!("Doctor for '{}':", config.project.name);

	for warning in &warnings {
		println!("warning: {warning}");
	}

	for removal in &redundant {
		println!(
			"redundant: {} matches the default and can be removed",
			removal.label
		);
	}

	if warnings.is_empty() && redundant.is_empty() {
		println!("no issues found");
		return Ok(());
	}

	if !fix {
		if needs_repair || !gitignore_ok || !redundant.is_empty() {
			println!("Run `jpak doctor --fix` to apply safe fixes");
		}

		return Ok(());
	}

	let mut fixed: Vec<String> = Vec::new();
	let mut fix_warnings: Vec<String> = Vec::new();

	if needs_repair {
		match Resolver::new(&project)
			.and_then(|mut resolver| build::resolve(&project, &mut resolver))
		{
			Ok(_) => fixed.push("regenerated project.lock / restored cache artifacts".to_string()),
			Err(error) => fix_warnings.push(format!("could not repair lockfile/cache: {error:#}")),
		}
	}

	if !gitignore_ok {
		match render::ensure_gitignore(project.root()) {
			Ok(_) => fixed.push("updated .gitignore".to_string()),
			Err(error) => fix_warnings.push(format!("could not update .gitignore: {error:#}")),
		}
	}

	if !redundant.is_empty() {
		let mut doc = doc.clone();
		let removed = apply_removals(&mut doc, &redundant);

		if !removed.is_empty() {
			match crate::utils::fs::write(&project.config_file(), doc.to_string().into_bytes()) {
				Ok(()) => {
					for label in &removed {
						fixed.push(format!("removed {label}"));
					}
				}
				Err(error) => {
					fix_warnings.push(format!("could not update project.toml: {error:#}"))
				}
			}
		}
	}

	for message in &fixed {
		println!("fixed: {message}");
	}

	for warning in &fix_warnings {
		println!("warning: {warning}");
	}

	if fixed.is_empty() && fix_warnings.is_empty() {
		println!("no safe fixes available for the remaining issues");
	}

	Ok(())
}

struct Removal {
	section: String,
	key: String,
	label: String,
}

fn redundant_removals(
	project: &Project,
	desc: Option<&LanguageDescriptor>,
	doc: &DocumentMut,
) -> Vec<Removal> {
	let config = project.config();
	let mut removals: Vec<Removal> = Vec::new();

	let push = |section: &str, key: &str, label: String, removals: &mut Vec<Removal>| {
		if !removals
			.iter()
			.any(|removal| removal.section == section && removal.key == key)
		{
			removals.push(Removal {
				section: section.to_string(),
				key: key.to_string(),
				label,
			});
		}
	};

	let has = |section: &str, key: &str| {
		doc.get(section)
			.and_then(Item::as_table_like)
			.is_some_and(|table| table.contains_key(key))
	};

	if has("project", "version") && config.project.version == DEFAULT_VERSION {
		push(
			"project",
			"version",
			"project.version".to_string(),
			&mut removals,
		);
	}

	for (key, value, default) in [
		("src", &config.paths.src, "src"),
		("tests", &config.paths.tests, "tests"),
		("build", &config.paths.build, "build"),
	] {
		if has("paths", key) && value == default {
			push("paths", key, format!("paths.{key}"), &mut removals);
		}
	}

	if has("repos", "central")
		&& config.repos.len() == 1
		&& config.repos.get("central").map(String::as_str) == Some(DEFAULT_CENTRAL)
	{
		push(
			"repos",
			"central",
			"repos.central".to_string(),
			&mut removals,
		);
	}

	let Some(desc) = desc else {
		return removals;
	};
	let lang = &config.lang;

	let lang_has = |key: &str| {
		doc.get("lang")
			.and_then(Item::as_table_like)
			.is_some_and(|table| table.contains_key(key))
	};

	if lang_has("main")
		&& matches!((&lang.main, &desc.defaults.main), (Some(left), Some(right)) if left == right)
	{
		push("lang", "main", "lang.main".to_string(), &mut removals);
	}

	if lang_has("exts") && lang.exts == desc.exts {
		push("lang", "exts", "lang.exts".to_string(), &mut removals);
	}

	for (key, field) in [
		("build", &lang.build),
		("run", &lang.run),
		("test-build", &lang.test_build),
		("test", &lang.test),
		("pak-build", &lang.pak_build),
		("pak", &lang.pak),
		("pak-native", &lang.pak_native),
	] {
		if lang_has(key)
			&& matches!((field, desc.cmds.get(key)), (Some(left), Some(right)) if left == right)
		{
			push("lang", key, format!("lang.{key}"), &mut removals);
		}
	}

	if lang_has("test-output")
		&& matches!((&lang.test_output, &desc.test.output), (Some(left), Some(right)) if left == right)
	{
		push(
			"lang",
			"test-output",
			"lang.test-output".to_string(),
			&mut removals,
		);
	}

	if lang_has("test-main")
		&& matches!((&lang.test_main, &desc.test.main), (Some(left), Some(right)) if left == right)
	{
		push(
			"lang",
			"test-main",
			"lang.test-main".to_string(),
			&mut removals,
		);
	}

	if lang_has("pak-output")
		&& matches!((&lang.pak_output, &desc.pak.output), (Some(left), Some(right)) if left == right)
	{
		push(
			"lang",
			"pak-output",
			"lang.pak-output".to_string(),
			&mut removals,
		);
	}

	if lang_has("pak-type")
		&& matches!((&lang.pak_type, &desc.pak.kind), (Some(left), Some(right)) if left == right)
	{
		push(
			"lang",
			"pak-type",
			"lang.pak-type".to_string(),
			&mut removals,
		);
	}

	if lang_has("test-deps") && lang.test_deps == desc.test.deps {
		push(
			"lang",
			"test-deps",
			"lang.test-deps".to_string(),
			&mut removals,
		);
	}

	if lang_has("release")
		&& toolchain::lang_string(project, "release").as_deref() == desc.defaults.release.as_deref()
		&& desc.defaults.release.is_some()
	{
		push("lang", "release", "lang.release".to_string(), &mut removals);
	}

	if lang_has("output")
		&& lang.vals.get("output").and_then(|val| val.as_str()) == desc.defaults.output.as_deref()
		&& desc.defaults.output.is_some()
	{
		push("lang", "output", "lang.output".to_string(), &mut removals);
	}

	for switchable in &desc.switchables {
		let selected = switchable
			.selector_version_key
			.as_deref()
			.is_some_and(|key| toolchain::lang_string(project, key).is_some());

		if !selected {
			continue;
		}

		for tool in &switchable.tools {
			if lang_has(tool) {
				push("lang", tool, format!("lang.{tool}"), &mut removals);
			}
		}
	}

	removals
}

fn apply_removals(doc: &mut DocumentMut, removals: &[Removal]) -> Vec<String> {
	let mut removed = Vec::new();

	for removal in removals {
		let did_remove = if removal.section == "repos" {
			doc.remove("repos").is_some()
		} else {
			doc.get_mut(&removal.section)
				.and_then(Item::as_table_like_mut)
				.map(|table| table.remove(&removal.key).is_some())
				.unwrap_or(false)
		};

		if did_remove {
			removed.push(removal.label.clone());
		}
	}

	for section in ["paths", "lang", "repos"] {
		let empty = doc
			.get(section)
			.and_then(Item::as_table_like)
			.is_some_and(|table| table.is_empty());

		if empty {
			doc.remove(section);
		}
	}

	removed
}

fn check_path_config(
	project: &Project,
	label: &str,
	value: &str,
	allow_root: bool,
	warnings: &mut Vec<String>,
) {
	if value.trim().is_empty() {
		warnings.push(format!("{label} is empty"));
		return;
	}

	let root = normalize(project.root());
	let joined = normalize(&root.join(value));

	if (!allow_root && joined == root) || !joined.starts_with(&root) {
		warnings.push(format!(
			"{label} '{value}' must be a path inside the project"
		));
	}
}

fn valid_repo_url(url: &str) -> bool {
	if url.is_empty() || url.chars().any(char::is_whitespace) {
		return false;
	}

	let Some((scheme, rest)) = url.split_once("://") else {
		return false;
	};

	if scheme != "http" && scheme != "https" {
		return false;
	}

	let host = rest.split('/').next().unwrap_or("");
	!host.is_empty()
}
