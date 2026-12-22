use anyhow::{Result, bail};

use crate::commands::build;
use crate::lang::command;
use crate::project::{PROJECT_CONFIG, Project};

pub fn run(args: &[String]) -> Result<()> {
	let project = Project::from_current_dir()?;
	let lang = &project.config().lang;
	let desc = command::descriptor(&project)?;

	let Some(template) = command::template(lang.run.as_deref(), desc.as_deref(), "run") else {
		bail!("run: lang is not configured in {}", PROJECT_CONFIG);
	};

	let built = build::build(&project)?;
	let sources = command::sources(&project)?;
	let sources_file = command::write_sources(&project, &sources)?;
	let vars = command::variables(&project, &sources_file, &built.dir, &built.classpath)?;

	let mut argv = command::expand_argv(&project, template, &vars, &sources)?;
	argv.extend(args.iter().cloned());

	command::execute(&project, &argv)
}
