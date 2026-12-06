use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use crate::deps::lockfile::{LOCK_FILE, Lockfile};
use crate::deps::resolver::{Resolution, Resolver};
use crate::lang::command;
use crate::project::{PROJECT_CONFIG, Project};
use crate::utils::fs::write;

#[derive(Debug, Clone)]
pub struct Output {
	pub dir: PathBuf,
	pub classpath: String,
	pub artifacts: Vec<PathBuf>,
}

pub fn run() -> Result<()> {
	let project = Project::from_current_dir()?;
	build(&project)?;
	Ok(())
}

pub fn resolve(project: &Project) -> Result<Resolution> {
	let lock_path = project.root().join(LOCK_FILE);
	let lockfile = Lockfile::load(&lock_path)?;
	let mut resolver = Resolver::new(project)?;

	if lockfile.matches(&project.config().deps) {
		resolver.restore(&lockfile)
	} else {
		let res = resolver.resolve(&project.config().deps)?;
		write(
			&lock_path,
			toml::to_string_pretty(&res.lockfile)
				.context("write: failed to serialize")?
				.into_bytes(),
		)?;
		Ok(res)
	}
}

pub fn build(project: &Project) -> Result<Output> {
	let lang = &project.config().lang;
	let Some(template) = lang.build.as_deref() else {
		bail!("build: build is not configured in {}", PROJECT_CONFIG);
	};

	let res = resolve(project)?;
	let classpath = res.classpath();

	fs::create_dir_all(project.build())
		.with_context(|| format!("build: failed to create: {}", project.build().display()))?;

	let sources = command::sources(project)?;

	if !lang.exts.is_empty() && sources.is_empty() {
		bail!(
			"build: no source files with extension {:?} found in {}",
			lang.exts,
			project.src().display()
		);
	}

	let sources_file = command::write_sources(project, &sources)?;
	let output = command::output_dir(project)?;

	fs::create_dir_all(&output)
		.with_context(|| format!("build: failed to create: {}", output.display()))?;

	let vars = command::variables(project, &sources_file, &output, &classpath)?;
	let argv = command::expand_argv(project, template, &vars, &sources)?;

	command::execute(project, &argv)?;

	Ok(Output {
		dir: output,
		classpath,
		artifacts: res.artifacts,
	})
}
