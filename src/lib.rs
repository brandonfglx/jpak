pub mod cli;
pub mod commands;
pub mod config;
pub mod deps;
pub mod ide;
pub mod lang;
pub mod project;
pub mod utils;

use clap::Parser;

use crate::cli::{Cli, Command};

pub fn run() -> anyhow::Result<()> {
	let cli = Cli::parse();

	match cli.command {
		Command::Init { loc, lang, force } => commands::init::run(&loc, lang, force),
		Command::Add { name } => commands::add::run(&name),
		Command::Rm { name } => commands::rm::run(&name),
		Command::Build {} => commands::build::run(),
		Command::Run { args } => commands::run::run(&args),
		Command::Test { args } => commands::test::run(&args),
		Command::Sync { force } => commands::sync::run(force),
		Command::Pak {} => commands::pak::run(),
		Command::Switch { attribute, value } => commands::switch::run(&attribute, value.as_deref()),
		Command::Update { yes, check } => commands::update::run(yes, check),
	}
}
