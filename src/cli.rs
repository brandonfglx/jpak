use std::path::PathBuf;

#[derive(Debug, clap::Parser)]
#[command(
	name = "jpak",
	version,
	about = "A simple project manager for any language"
)]
pub struct Cli {
	#[arg(short = 'C', long = "project", value_name = "DIR", global = true)]
	pub project: Option<PathBuf>,
	#[arg(short = 'v', long = "verbose", action = clap::ArgAction::Count, global = true)]
	pub verbose: u8,
	#[command(subcommand)]
	pub command: Command,
}

#[derive(Debug, clap::Subcommand)]
pub enum Command {
	Init {
		#[arg(default_value = ".")]
		loc: PathBuf,
		#[arg(long, short = 'l', alias = "language", value_name = "LANG")]
		lang: Option<String>,
		#[arg(long, short)]
		force: bool,
	},
	Add {
		name: String,
	},
	Rm {
		name: String,
	},
	Build {},
	Run {
		#[arg(last = true, allow_hyphen_values = true)]
		args: Vec<String>,
	},
	Test {
		#[arg(last = true, allow_hyphen_values = true)]
		args: Vec<String>,
	},
	Sync {
		#[arg(long, short)]
		force: bool,
	},
	Cache {
		#[arg(long)]
		clean: bool,
	},
	Clean {},
	Deps {},
	Doctor {
		#[arg(long)]
		fix: bool,
	},
	Pak {
		#[arg(long = "type", value_name = "TYPE")]
		kind: Option<String>,
		#[arg(long, value_name = "NAME")]
		name: Option<String>,
		#[arg(long, value_name = "OUTPUT")]
		output: Option<String>,
	},
	Switch {
		attribute: Option<String>,
		value: Option<String>,
	},
	Update {
		/// Skip the confirmation prompt
		#[arg(long, short)]
		yes: bool,
		/// Only check for a newer release, do not download or install it
		#[arg(long)]
		check: bool,
	},
}
