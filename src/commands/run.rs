use anyhow::{Result, bail};

use crate::commands::build;
use crate::lang::command;
use crate::project::{PROJECT_CONFIG, Project};

pub fn run(args: &[String]) -> Result<()> {
	let project = Project::from_current_dir()?;
	let lang = &project.config().lang;

	let Some(template) = lang.run.as_deref() else {
		bail!("run: lang is not configured in {}", PROJECT_CONFIG);
	};

	build::build(&project)?;

	let sources = command::sources(&project)?;
	let sources_file = command::write_sources(&project, &sources)?;
	let output = command::output_dir(&project)?;
	let vars = command::variables(&project, &sources_file, &output)?;

	let mut argv = command::expand_argv(&project, template, &vars, &sources)?;
	argv.extend(args.iter().cloned());

	command::execute(&project, &argv)
}
