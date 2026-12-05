pub mod cli;
pub mod commands;
pub mod config;
pub mod deps;
pub mod lang;
pub mod project;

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
		Command::Pak {} => commands::pak::run(),
	}
}
