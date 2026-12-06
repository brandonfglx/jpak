use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::commands::build;
use crate::deps::resolver::Resolver;
use crate::lang::command;
use crate::lang::descriptor::{self, TestDescriptor};
use crate::project::{PROJECT_CONFIG, Project};

const DEFAULT_TEST_OUTPUT: &str = "{build}/tests";

pub fn run(args: &[String]) -> Result<()> {
	let project = Project::from_current_dir()?;
	let lang = &project.config().lang;
	let desc = descriptor::find(&project.config().project.lang)?;
	let test = desc.as_ref().map(|desc| &desc.test);
	let cmds = desc.as_ref().map(|desc| &desc.cmds);

	let Some(template) = lang
		.test
		.as_deref()
		.or_else(|| cmds.and_then(|cmds| cmds.get("test").map(Vec::as_slice)))
	else {
		bail!("test: test not configured: {}", PROJECT_CONFIG);
	};

	let test_build = lang.test_build.as_deref().or_else(|| {
		cmds.and_then(|cmds| cmds.get("test-build"))
			.map(Vec::as_slice)
	});

	let output = test_output(&project, test)?;
	let main = lang
		.test_main
		.clone()
		.or_else(|| test.and_then(|test| test.main.clone()))
		.filter(|main| !main.trim().is_empty());

	let built = build::build(&project)?;
	let framework = resolve_framework(&project, test)?;
	let framework_cp = join_paths(&framework);
	let test_build_cp = join_classpath(&[
		built.dir.display().to_string(),
		built.classpath.clone(),
		framework_cp.clone(),
	]);
	let test_cp = join_classpath(&[
		output.display().to_string(),
		built.dir.display().to_string(),
		built.classpath.clone(),
		framework_cp.clone(),
	]);

	let sources = command::test_sources(&project)?;
	let sources_file = command::write_sources_at(&project, "test-sources.txt", &sources)?;
	let mut vars = command::variables(&project, &sources_file, &output, &framework_cp)?;

	vars.insert("test_output".to_string(), output.display().to_string());
	vars.insert(
		"test_sources_file".to_string(),
		sources_file.display().to_string(),
	);
	vars.insert("test_framework_classpath".to_string(), framework_cp);
	vars.insert("test_build_classpath".to_string(), test_build_cp);
	vars.insert("test_classpath".to_string(), test_cp);

	if let Some(main) = main {
		vars.insert("test_main".to_string(), main);
	}

	if let Some(template) = test_build {
		if !lang.exts.is_empty() && sources.is_empty() {
			bail!(
				"tests: tests unavailable: {:?} ({})",
				lang.exts,
				project.tests().display()
			);
		}

		prepare_output(&project, &output, &built.dir)?;

		let argv = command::expand_argv(&project, template, &vars, &sources)?;
		command::execute(&project, &argv)?;
	}

	let mut argv = command::expand_argv(&project, template, &vars, &sources)?;
	argv.extend(args.iter().cloned());

	command::execute(&project, &argv)
}

pub fn framework_artifacts(project: &Project) -> Result<Vec<PathBuf>> {
	let desc = descriptor::find(&project.config().project.lang)?;
	let test = desc.as_ref().map(|desc| &desc.test);

	resolve_framework(project, test)
}

pub fn get_test_output(project: &Project) -> Result<PathBuf> {
	let desc = descriptor::find(&project.config().project.lang)?;
	let test = desc.as_ref().map(|desc| &desc.test);
	test_output(project, test)
}

fn test_output(project: &Project, test: Option<&TestDescriptor>) -> Result<PathBuf> {
	let raw = project
		.config()
		.lang
		.test_output
		.as_deref()
		.or_else(|| test.and_then(|test| test.output.as_deref()))
		.filter(|val| !val.trim().is_empty())
		.unwrap_or(DEFAULT_TEST_OUTPUT);
	command::resolve_path(project, raw)
}

fn resolve_framework(project: &Project, test: Option<&TestDescriptor>) -> Result<Vec<PathBuf>> {
	let mut deps = test.map(|test| test.deps.clone()).unwrap_or_default();
	deps.extend(project.config().lang.test_deps.clone());

	if deps.is_empty() {
		return Ok(Vec::new());
	}

	let res = Resolver::new(project)?.resolve(&deps)?;

	Ok(res.artifacts)
}

fn prepare_output(project: &Project, output: &Path, main_output: &Path) -> Result<()> {
	let root = normalize(project.root());
	let build = normalize(&project.build());
	let src = normalize(&project.src());
	let tests = normalize(&project.tests());
	let output = normalize(output);
	let main_output = normalize(main_output);

	if output == root || output == build || output == src || output == tests {
		bail!(
			"prepare_output: cannot clean protected directory: {}",
			output.display()
		);
	}

	if !output.starts_with(&build) {
		bail!("prepare_output: invalid test output: {}", output.display());
	}

	if output.starts_with(&src) || src.starts_with(&output) {
		bail!(
			"prepare_output: test output overlaps with src: {}",
			output.display()
		);
	}

	if output.starts_with(&tests) || tests.starts_with(&output) {
		bail!(
			"prepare_output: test output overlaps with tests: {}",
			output.display()
		);
	}

	if main_output.starts_with(&output) {
		bail!(
			"prepare_output: test output cannot contain main build output: {}",
			output.display()
		);
	}

	clean_dir(&output)
}

fn clean_dir(path: &Path) -> Result<()> {
	match fs::symlink_metadata(path) {
		Ok(meta) if meta.file_type().is_symlink() => {
			fs::remove_file(path)
				.with_context(|| format!("clean_dir: failed to remove: {}", path.display()))?;
		}
		Ok(meta) if meta.is_dir() => {
			fs::remove_dir_all(path)
				.with_context(|| format!("clean_dir: failed to remove: {}", path.display()))?;
		}
		Ok(_) => {
			fs::remove_file(path)
				.with_context(|| format!("clean_dir: failed to remove: {}", path.display()))?;
		}
		Err(error) if error.kind() == ErrorKind::NotFound => {}
		Err(error) => {
			return Err(error)
				.with_context(|| format!("clean_dir: failed to inspect: {}", path.display()));
		}
	}

	fs::create_dir_all(path)
		.with_context(|| format!("clean_dir: failed to create: {}", path.display()))
}

fn normalize(path: &Path) -> PathBuf {
	let mut out = PathBuf::new();

	for comp in path.components() {
		match comp {
			Component::CurDir => {}
			Component::ParentDir => {
				if !out.pop() && !out.has_root() {
					out.push(comp.as_os_str());
				}
			}
			_ => out.push(comp.as_os_str()),
		}
	}

	out
}

fn join_paths(paths: &[PathBuf]) -> String {
	let sep = if cfg!(windows) { ";" } else { ":" };

	paths
		.iter()
		.map(|path| path.display().to_string())
		.collect::<Vec<_>>()
		.join(sep)
}

fn join_classpath(parts: &[String]) -> String {
	let sep = if cfg!(windows) { ";" } else { ":" };

	parts
		.iter()
		.filter(|part| !part.is_empty())
		.map(String::as_str)
		.collect::<Vec<_>>()
		.join(sep)
}
