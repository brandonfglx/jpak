use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::deps::lockfile::{LOCK_FILE, Lockfile};
use crate::deps::resolver::{Resolution, Resolver};
use crate::lang::command;
use crate::project::{PROJECT_CONFIG, Project};
use crate::utils::fs::relative;

const FINGERPRINT_FILE: &str = ".jpak-fingerprint";

#[derive(Debug, Clone)]
pub struct Output {
	pub dir: PathBuf,
	pub classpath: String,
	pub artifacts: Vec<PathBuf>,
}

pub fn run(start: &Path, args: &[String]) -> Result<()> {
	let project = Project::discover(start)?;
	let mut resolver = Resolver::new(&project)?;
	build_with_args(&project, &mut resolver, args)?;
	Ok(())
}

pub fn resolve(project: &Project, resolver: &mut Resolver) -> Result<Resolution> {
	let lock_path = project.root().join(LOCK_FILE);
	let lockfile = Lockfile::load(&lock_path)?;

	if lockfile.matches(&project.config().deps) {
		resolver.restore(&lockfile)
	} else {
		let res = resolver.resolve(&project.config().deps)?;
		res.lockfile.write(&lock_path)?;
		Ok(res)
	}
}

pub fn build(project: &Project, resolver: &mut Resolver) -> Result<Output> {
	build_with_args(project, resolver, &[])
}

pub fn build_with_args(
	project: &Project,
	resolver: &mut Resolver,
	args: &[String],
) -> Result<Output> {
	let lang = &project.config().lang;
	let desc = command::descriptor(project)?;
	let Some(template) = command::template(lang.build.as_deref(), desc.as_deref(), "build") else {
		bail!("build: build is not configured in {}", PROJECT_CONFIG);
	};

	let res = resolve(project, resolver)?;
	let classpath = res.classpath();

	fs::create_dir_all(project.build())
		.with_context(|| format!("build: failed to create: {}", project.build().display()))?;

	let sources = command::sources(project)?;

	let exts = command::exts(project)?;

	if !exts.is_empty() && sources.is_empty() {
		bail!(
			"build: no source files with extension {:?} found in {}",
			exts,
			project.src().display()
		);
	}

	let sources_file = command::write_sources(project, &sources)?;
	let output = command::output_dir(project)?;

	fs::create_dir_all(&output)
		.with_context(|| format!("build: failed to create: {}", output.display()))?;

	let vars = command::variables(project, &sources_file, &output, &classpath)?;
	let mut argv = command::expand_argv(project, template, &vars, &sources)?;
	argv.extend(args.iter().cloned());

	let fingerprint = fingerprint(project, &sources, &res.lockfile, &argv)?;
	let fingerprint_path = project.build().join(FINGERPRINT_FILE);

	if fingerprint_matches(&fingerprint_path, &fingerprint) && output_ready(&output) {
		println!("build: up to date");

		return Ok(Output {
			dir: output,
			classpath,
			artifacts: res.artifacts,
		});
	}

	command::execute(project, &argv)?;

	crate::utils::fs::write(&fingerprint_path, format!("{fingerprint}\n").into_bytes())
		.with_context(|| {
			format!(
				"build: failed to write fingerprint: {}",
				fingerprint_path.display()
			)
		})?;

	Ok(Output {
		dir: output,
		classpath,
		artifacts: res.artifacts,
	})
}

fn fingerprint(
	project: &Project,
	sources: &[PathBuf],
	lockfile: &Lockfile,
	argv: &[String],
) -> Result<String> {
	let mut hasher = Sha256::new();
	hasher.update(b"jpak-fingerprint-v1\0");
	hash_file(&mut hasher, &project.config_file())?;

	for source in sources {
		hasher.update(
			relative(project.root(), source)
				.display()
				.to_string()
				.as_bytes(),
		);
		hasher.update(b"\0");

		let mut source_hasher = Sha256::new();
		hash_file(&mut source_hasher, source)?;
		hasher.update(hex::encode(source_hasher.finalize()).as_bytes());
		hasher.update(b"\0");
	}

	let mut pkgs: Vec<_> = lockfile.pkgs.iter().collect();
	pkgs.sort_by(|left, right| {
		left.name
			.cmp(&right.name)
			.then_with(|| left.version.cmp(&right.version))
	});

	for pkg in pkgs {
		hasher.update(pkg.name.as_bytes());
		hasher.update(b"\0");
		hasher.update(pkg.version.as_bytes());
		hasher.update(b"\0");
		hasher.update(pkg.checksum.as_deref().unwrap_or("").as_bytes());
		hasher.update(b"\0");
	}

	for arg in argv {
		hasher.update(arg.as_bytes());
		hasher.update(b"\0");
	}

	Ok(hex::encode(hasher.finalize()))
}

fn hash_file(hasher: &mut Sha256, path: &Path) -> Result<u64> {
	let mut file = fs::File::open(path)
		.with_context(|| format!("fingerprint: failed to read: {}", path.display()))?;
	let mut buffer = [0u8; 64 * 1024];
	let mut total: u64 = 0;

	loop {
		let read = file
			.read(&mut buffer)
			.with_context(|| format!("fingerprint: failed to read: {}", path.display()))?;

		if read == 0 {
			break;
		}

		hasher.update(&buffer[..read]);
		total += read as u64;
	}

	Ok(total)
}

fn fingerprint_matches(path: &Path, expected: &str) -> bool {
	fs::read_to_string(path)
		.map(|text| text.trim() == expected)
		.unwrap_or(false)
}

fn output_ready(output: &Path) -> bool {
	fs::read_dir(output)
		.map(|mut entries| entries.next().is_some())
		.unwrap_or(false)
}
