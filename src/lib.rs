pub mod cli;
pub mod commands;
pub mod config;
pub mod deps;
pub mod ide;
pub mod lang;
pub mod project;
pub mod utils;

use std::path::Path;

use clap::Parser;

use crate::cli::{Cli, Command};

pub fn run() -> anyhow::Result<()> {
	let cli = Cli::parse();
	utils::set_verbosity(cli.verbose);

	let start = cli.project.as_deref().unwrap_or_else(|| Path::new("."));

	match cli.command {
		Command::Init { loc, lang, force } => commands::init::run(&loc, lang, force),
		Command::Add { name } => commands::add::run(start, &name),
		Command::Rm { name } => commands::rm::run(start, &name),
		Command::Build { args } => commands::build::run(start, &args),
		Command::Run { args } => commands::run::run(start, &args),
		Command::Test { args } => commands::test::run(start, &args),
		Command::Sync { force } => commands::sync::run(start, force),
		Command::Cache { clean } => commands::cache::run(clean),
		Command::Clean {} => commands::clean::run(start),
		Command::Deps {} => commands::deps::run(start),
		Command::Doctor { fix } => commands::doctor::run(start, fix),
		Command::Pak {
			kind,
			name,
			output,
			args,
		} => commands::pak::run(
			start,
			commands::pak::PakOptions {
				kind,
				name,
				output,
				args,
			},
		),
		Command::Switch { attribute, value } => {
			commands::switch::run(start, attribute.as_deref(), value.as_deref())
		}
		Command::Update {
			targets,
			yes,
			check,
			no_self,
			no_deps,
		} => commands::update::run(
			start,
			commands::update::UpdateOptions {
				targets,
				yes,
				check,
				no_self,
				no_deps,
			},
		),
	}
}
