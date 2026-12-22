use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use walkdir::WalkDir;

use crate::lang::descriptor::{self, LanguageDescriptor};
use crate::project::Project;
use crate::utils::fs::relative;
use crate::utils::os::cp_sep;

pub fn descriptor(project: &Project) -> Result<Option<Arc<LanguageDescriptor>>> {
	descriptor::find(&project.config().project.lang)
}

pub fn exts(project: &Project) -> Result<Vec<String>> {
	let exts = &project.config().lang.exts;

	if !exts.is_empty() {
		return Ok(exts.clone());
	}

	Ok(descriptor(project)?
		.map(|desc| desc.exts.clone())
		.unwrap_or_default())
}

pub fn template<'a>(
	field: Option<&'a [String]>,
	desc: Option<&'a LanguageDescriptor>,
	key: &str,
) -> Option<&'a [String]> {
	field.or_else(|| desc.and_then(|desc| desc.cmds.get(key).map(Vec::as_slice)))
}

pub fn sources(project: &Project) -> Result<Vec<PathBuf>> {
	sources_at(project, &project.src())
}

pub fn test_sources(project: &Project) -> Result<Vec<PathBuf>> {
	sources_at(project, &project.tests())
}

pub fn sources_at(project: &Project, dir: &Path) -> Result<Vec<PathBuf>> {
	let exts = exts(project)?;

	if exts.is_empty() || !dir.is_dir() {
		return Ok(Vec::new());
	}

	let mut sources = Vec::new();

	for entry in WalkDir::new(dir) {
		let entry = match entry {
			Ok(entry) => entry,
			Err(error) => {
				let path = error
					.path()
					.map(|path| path.display().to_string())
					.unwrap_or_else(|| dir.display().to_string());

				return Err(error).with_context(|| format!("sources: failed to read: {path}"));
			}
		};
		if !entry.file_type().is_file() {
			continue;
		}

		let path = entry.path();
		let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
			continue;
		};

		if exts.iter().any(|wanted| wanted == ext) {
			sources.push(path.to_path_buf());
		}
	}

	sources.sort();
	Ok(sources)
}

pub fn write_sources(project: &Project, sources: &[PathBuf]) -> Result<PathBuf> {
	write_sources_at(project, "sources.txt", sources)
}

pub fn write_sources_at(
	project: &Project,
	file_name: &str,
	sources: &[PathBuf],
) -> Result<PathBuf> {
	let build = project.build();

	fs::create_dir_all(&build)
		.with_context(|| format!("write_sources: failed to create: {}", build.display()))?;

	let path = build.join(file_name);
	let mut text = String::new();

	for source in sources {
		text.push_str(&argfile_line(
			&relative(project.root(), source).display().to_string(),
		));
		text.push('\n');
	}

	crate::utils::fs::write(&path, text.into_bytes())
		.with_context(|| format!("write_sources: failed to write: {}", path.display()))?;

	Ok(path)
}

pub fn output_dir(project: &Project) -> Result<PathBuf> {
	let desc = descriptor(project)?;
	let raw = project
		.config()
		.lang
		.vals
		.get("output")
		.and_then(|val| val.as_str())
		.or_else(|| {
			desc.as_ref()
				.and_then(|desc| desc.defaults.output.as_deref())
		})
		.unwrap_or("{build}");

	resolve_path(project, raw)
}

pub fn resolve_path(project: &Project, raw: &str) -> Result<PathBuf> {
	let expanded = expand_str(raw, &base_variables(project))?;
	let path = PathBuf::from(expanded);

	Ok(if path.is_absolute() {
		path
	} else {
		project.root().join(path)
	})
}

pub fn variables(
	project: &Project,
	sources_file: &Path,
	output: &Path,
	classpath: &str,
) -> Result<BTreeMap<String, String>> {
	let lang = &project.config().lang;
	let mut vars = BTreeMap::new();

	for (key, val) in &lang.vals {
		if let Some(val) = scalar_to_string(val) {
			vars.insert(key.clone(), val);
		}
	}

	vars.extend(base_variables(project));

	let desc = descriptor(project)?;
	let main = lang
		.main
		.clone()
		.or_else(|| desc.as_ref().and_then(|desc| desc.defaults.main.clone()));

	if let Some(main) = main {
		vars.insert("main".to_string(), main);
	}

	if !vars.contains_key("release")
		&& let Some(release) = desc.as_ref().and_then(|desc| desc.defaults.release.clone())
	{
		vars.insert("release".to_string(), release);
	}

	vars.insert("output".to_string(), output.display().to_string());
	vars.insert("sources".to_string(), sources_file.display().to_string());
	vars.insert(
		"sources_file".to_string(),
		sources_file.display().to_string(),
	);

	let sep = cp_sep();
	let run_cp = if classpath.is_empty() {
		output.display().to_string()
	} else {
		format!("{}{sep}{classpath}", output.display())
	};

	vars.insert("classpath".to_string(), classpath.to_string());
	vars.insert("run_classpath".to_string(), run_cp);

	crate::lang::toolchain::apply_selector_vars(project, &mut vars)?;

	Ok(vars)
}

pub fn expand_argv(
	project: &Project,
	template: &[String],
	vars: &BTreeMap<String, String>,
	sources: &[PathBuf],
) -> Result<Vec<String>> {
	let mut argv = Vec::new();

	for arg in template {
		if arg == "{sources}" {
			argv.extend(
				sources
					.iter()
					.map(|source| relative(project.root(), source).display().to_string()),
			);
			continue;
		}

		argv.push(expand_str(arg, vars)?);
	}

	Ok(argv)
}

pub fn expand_str(template: &str, vars: &BTreeMap<String, String>) -> Result<String> {
	let mut output = String::new();
	let mut rest = template;

	while let Some(start) = rest.find('{') {
		output.push_str(&rest[..start]);

		let after = &rest[start + 1..];
		let Some(end) = after.find('}') else {
			bail!("expand_str: unexpected character: {}", template);
		};

		let key = &after[..end];
		let Some(val) = vars.get(key) else {
			bail!("expand_str: unexpected variable: {} ({})", key, template);
		};

		output.push_str(val);
		rest = &after[end + 1..];
	}

	output.push_str(rest);
	Ok(output)
}

#[derive(Debug)]
pub struct ExitStatusError {
	code: Option<i32>,
	message: String,
}

impl ExitStatusError {
	pub fn code(&self) -> Option<i32> {
		self.code
	}
}

impl fmt::Display for ExitStatusError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}", self.message)
	}
}

impl std::error::Error for ExitStatusError {}

pub fn execute(project: &Project, argv: &[String]) -> Result<()> {
	let Some((program, args)) = argv.split_first() else {
		bail!("execute: empty command");
	};

	let status = Command::new(program.as_str())
		.args(args.iter().map(String::as_str))
		.current_dir(project.root())
		.status()
		.with_context(|| format!("execute: failed to run: {}", program))?;

	if !status.success() {
		return Err(ExitStatusError {
			code: status.code(),
			message: format!("execute: command failed: {} ({})", argv.join(" "), status),
		}
		.into());
	}

	Ok(())
}

fn base_variables(project: &Project) -> BTreeMap<String, String> {
	let mut vars = BTreeMap::new();

	vars.insert("root".to_string(), project.root().display().to_string());
	vars.insert("src".to_string(), project.src().display().to_string());
	vars.insert("tests".to_string(), project.tests().display().to_string());
	vars.insert("build".to_string(), project.build().display().to_string());
	vars.insert("name".to_string(), project.config().project.name.clone());
	vars.insert(
		"version".to_string(),
		project.config().project.version.clone(),
	);

	vars
}

fn argfile_line(path: &str) -> String {
	if path.chars().any(char::is_whitespace) || path.contains('"') || path.contains('#') {
		format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
	} else {
		path.to_string()
	}
}

fn scalar_to_string(val: &toml::Value) -> Option<String> {
	match val {
		toml::Value::String(val) => Some(val.clone()),
		toml::Value::Integer(val) => Some(val.to_string()),
		toml::Value::Float(val) => Some(val.to_string()),
		toml::Value::Boolean(val) => Some(val.to_string()),
		toml::Value::Datetime(val) => Some(val.to_string()),
		_ => None,
	}
}
