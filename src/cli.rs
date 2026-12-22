use std::path::PathBuf;

#[derive(Debug, clap::Parser)]
#[command(
	name = "jpak",
	version,
	about = "A simple project manager for any language"
)]
pub struct Cli {
	#[command(subcommand)]
	pub command: Command,
}

#[derive(Debug, clap::Subcommand)]
pub enum Command {
	Init {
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
	Pak {},
	Switch {
		attribute: String,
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
