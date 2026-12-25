use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, id as process_id};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::config::edit;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::LOCK_FILE;
use crate::deps::resolver::Resolver;
use crate::project::{self, Project};

#[cfg(not(windows))]
use std::os::unix::fs::PermissionsExt;

const API_URL: &str = "https://api.github.com/repos/brandonfglx/jpak/releases/latest";
const RELEASES_URL: &str = "https://github.com/brandonfglx/jpak/releases";
const CHECKSUM_ASSET: &str = "SHA256SUMS";

#[derive(Debug, Deserialize)]
struct Release {
	tag_name: String,
	assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
	name: String,
	browser_download_url: String,
	size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Version {
	major: u64,
	minor: u64,
	patch: u64,
	prerelease: bool,
}

impl PartialOrd for Version {
	fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
		Some(self.cmp(other))
	}
}

impl Ord for Version {
	fn cmp(&self, other: &Self) -> Ordering {
		let core =
			(self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));

		if core != Ordering::Equal {
			return core;
		}

		match (self.prerelease, other.prerelease) {
			(true, false) => Ordering::Less,
			(false, true) => Ordering::Greater,
			_ => Ordering::Equal,
		}
	}
}

struct Options {
	yes: bool,
	check: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateOptions {
	pub targets: Vec<String>,
	pub yes: bool,
	pub check: bool,
	pub no_self: bool,
	pub no_deps: bool,
}

pub fn run(start: &Path, options: UpdateOptions) -> Result<()> {
	let targets = parse_targets(&options.targets)?;

	if options.no_deps && !targets.is_empty() {
		bail!(
			"update: --no-deps cannot be combined with dependency arguments: {}",
			targets
				.iter()
				.map(Coordinate::key)
				.collect::<Vec<_>>()
				.join(", ")
		);
	}

	if !targets.is_empty() {
		let project = Project::discover(start)
			.context("update: cannot update dependencies outside a jpak project")?;
		validate_targets(&project, &targets)?;
	}

	let mut errors = Vec::new();

	if !options.no_deps
		&& let Err(error) = update_deps(start, &targets, options.check)
	{
		errors.push(format!("{error:#}"));
	}

	if !options.no_self
		&& let Err(error) = update_self(options.yes, options.check)
	{
		errors.push(format!("{error:#}"));
	}

	if !errors.is_empty() {
		bail!("update: {}", errors.join("; "));
	}

	Ok(())
}

fn parse_targets(inputs: &[String]) -> Result<Vec<Coordinate>> {
	let mut targets = Vec::new();
	let mut seen = BTreeSet::new();
	let mut errors = Vec::new();

	for input in inputs {
		match Coordinate::parse(input) {
			Ok(coord) if coord.version.is_some() => {
				errors.push(format!(
					"{input}: expected group:artifact without a version"
				));
			}
			Ok(coord) => {
				if seen.insert(coord.key()) {
					targets.push(coord);
				}
			}
			Err(error) => errors.push(format!("{input}: {error:#}")),
		}
	}

	if !errors.is_empty() {
		bail!(
			"update: invalid dependency arguments: {}",
			errors.join("; ")
		);
	}

	Ok(targets)
}

fn validate_targets(project: &Project, targets: &[Coordinate]) -> Result<()> {
	let unknown: Vec<String> = targets
		.iter()
		.map(Coordinate::key)
		.filter(|key| !project.config().deps.contains_key(key))
		.collect();

	if !unknown.is_empty() {
		bail!(
			"update: not dependencies of this project: {}",
			unknown.join(", ")
		);
	}

	Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DepUpdate {
	key: String,
	current: String,
	latest: String,
}

fn plan_updates<F>(
	deps: &BTreeMap<String, String>,
	candidates: &[String],
	latest: &mut F,
) -> Result<Vec<DepUpdate>>
where
	F: FnMut(&Coordinate) -> Result<String>,
{
	let mut plan = Vec::new();
	let mut errors = Vec::new();

	for key in candidates {
		let Some(current) = deps.get(key) else {
			errors.push(format!("{key}: not a dependency"));
			continue;
		};

		let coord = match Coordinate::parse(key) {
			Ok(coord) => coord,
			Err(error) => {
				errors.push(format!("{key}: {error:#}"));
				continue;
			}
		};

		match latest(&coord) {
			Ok(version) if &version != current => plan.push(DepUpdate {
				key: key.clone(),
				current: current.clone(),
				latest: version,
			}),
			Ok(_) => {}
			Err(error) => errors.push(format!("{key}: {error:#}")),
		}
	}

	if !errors.is_empty() {
		bail!(
			"update: failed to fetch latest versions: {}",
			errors.join("; ")
		);
	}

	Ok(plan)
}

fn update_deps(start: &Path, targets: &[Coordinate], check: bool) -> Result<()> {
	let project = match Project::discover(start) {
		Ok(project) => project,
		Err(error) => {
			if targets.is_empty() && project::find_root(start).is_err() {
				println!("update: not in a jpak project, skipping dependency update");
				return Ok(());
			}

			return Err(error);
		}
	};

	if !targets.is_empty() {
		validate_targets(&project, targets)?;
	}

	let candidates: Vec<String> = if targets.is_empty() {
		project.config().deps.keys().cloned().collect()
	} else {
		targets.iter().map(Coordinate::key).collect()
	};

	if candidates.is_empty() {
		println!("update: no dependencies to update");
		return Ok(());
	}

	let mut resolver = Resolver::new(&project)?;
	let plan = {
		let mut latest = |coord: &Coordinate| resolver.latest(coord);
		plan_updates(&project.config().deps, &candidates, &mut latest)?
	};

	if plan.is_empty() {
		println!("update: all dependencies are up to date");
		return Ok(());
	}

	if check {
		for update in &plan {
			println!(
				"Update available: {} {} -> {}",
				update.key, update.current, update.latest
			);
		}

		return Ok(());
	}

	let mut deps = project.config().deps.clone();
	let mut versions = BTreeMap::new();

	for update in &plan {
		deps.insert(update.key.clone(), update.latest.clone());
		versions.insert(update.key.clone(), update.latest.clone());
	}

	let res = resolver.resolve(&deps)?;

	edit::set_deps(&project.config_file(), &versions)?;
	res.lockfile.write(&project.root().join(LOCK_FILE))?;

	for update in &plan {
		println!(
			"Updated {} {} -> {}",
			update.key, update.current, update.latest
		);
	}

	super::sync(&project, &res.artifacts, &mut resolver);

	Ok(())
}

fn update_self(yes: bool, check: bool) -> Result<()> {
	let exe = env::current_exe().context("update: failed to locate current executable")?;
	let mut input = io::stdin().lock();
	let mut output = io::stdout().lock();

	update_with(
		&exe,
		env!("CARGO_PKG_VERSION"),
		env::consts::ARCH,
		env::consts::OS,
		Options { yes, check },
		&mut input,
		&mut output,
	)
}

fn update_with<I: BufRead, O: Write>(
	exe: &Path,
	current_version: &str,
	arch: &str,
	os: &str,
	options: Options,
	input: &mut I,
	output: &mut O,
) -> Result<()> {
	let Some((triple, archive_ext)) = target_asset(arch, os) else {
		bail!("update: unsupported platform: {arch}-{os} (no release asset available)");
	};

	let archive_name = format!("jpak-{triple}.{archive_ext}");
	let binary_name = binary_name(os);
	let agent = agent();

	let release = fetch_latest(&agent)?;
	let latest = parse_version(&release.tag_name)?;
	let current = parse_version(current_version)?;
	let latest_display = display_version(&release.tag_name);

	if latest <= current {
		writeln!(
			output,
			"jpak {current_version} is up to date (latest {latest_display})"
		)?;
		return Ok(());
	}

	if options.check {
		writeln!(
			output,
			"Update available: jpak {current_version} -> {latest_display}"
		)?;
		writeln!(output, "{RELEASES_URL}/tag/{}", release.tag_name)?;
		return Ok(());
	}

	let asset = find_asset(&release, &archive_name)?;
	let sums_asset = find_asset(&release, CHECKSUM_ASSET)?;

	if !options.yes && !confirm(input, output, current_version, latest_display)? {
		writeln!(output, "Update aborted.")?;
		return Ok(());
	}

	let pid = process_id();
	let archive = env::temp_dir().join(format!("jpak-update-{pid}.{archive_ext}"));
	let staging = staging_path(exe, pid)?;
	let _cleanup = Cleanup(vec![archive.clone(), staging.clone()]);

	writeln!(
		output,
		"Downloading {archive_name} from release {latest_display}..."
	)?;
	download(&agent, &asset.browser_download_url, &archive, asset.size)?;

	let sums = fetch_text(&agent, &sums_asset.browser_download_url)?;
	let Some(expected) = checksum_for(&sums, &archive_name) else {
		bail!("update: {CHECKSUM_ASSET} has no checksum for {archive_name} - refusing to update");
	};

	let actual = sha256_file(&archive)?;

	if !actual.eq_ignore_ascii_case(&expected) {
		bail!("update: checksum mismatch for {archive_name}: expected {expected}, got {actual}");
	}

	extract_binary(&archive, &staging, binary_name)?;
	verify_staged(&staging, &latest)?;
	replace_exe(&staging, exe)?;

	writeln!(
		output,
		"Updated jpak {current_version} -> {latest_display} ({})",
		exe.display()
	)?;
	Ok(())
}

fn agent() -> ureq::Agent {
	ureq::Agent::config_builder()
		.user_agent(format!("jpak/{}", env!("CARGO_PKG_VERSION")))
		.https_only(true)
		.timeout_global(Some(Duration::from_secs(180)))
		.timeout_connect(Some(Duration::from_secs(10)))
		.build()
		.new_agent()
}

fn get(agent: &ureq::Agent, url: &str, what: &str) -> Result<ureq::http::Response<ureq::Body>> {
	match agent.get(url).call() {
		Ok(response) => Ok(response),
		Err(ureq::Error::StatusCode(403 | 429)) => {
			bail!("update: GitHub rate limit exceeded while fetching {what} - try again later")
		}
		Err(error) => Err(error).with_context(|| format!("update: failed to fetch {what}: {url}")),
	}
}

fn fetch_latest(agent: &ureq::Agent) -> Result<Release> {
	let mut response = match agent
		.get(API_URL)
		.header("Accept", "application/vnd.github+json")
		.call()
	{
		Ok(response) => response,
		Err(ureq::Error::StatusCode(403 | 429)) => {
			bail!(
				"update: GitHub rate limit exceeded while fetching the latest release - try again later"
			)
		}
		Err(error) => {
			return Err(error)
				.with_context(|| format!("update: failed to fetch the latest release: {API_URL}"));
		}
	};

	let text = response
		.body_mut()
		.read_to_string()
		.context("update: failed to read the latest release response")?;

	serde_json::from_str(&text).context("update: invalid response from GitHub releases API")
}

fn fetch_text(agent: &ureq::Agent, url: &str) -> Result<String> {
	let mut response = get(agent, url, "checksums")?;

	response
		.body_mut()
		.read_to_string()
		.with_context(|| format!("fetch_text: failed to read response: {url}"))
}

fn download(agent: &ureq::Agent, url: &str, dest: &Path, expected_size: Option<u64>) -> Result<()> {
	let mut response = get(agent, url, "release archive")?;
	let mut file = File::create(dest)
		.with_context(|| format!("download: failed to create: {}", dest.display()))?;
	let mut reader = response.body_mut().as_reader();
	let copied = io::copy(&mut reader, &mut file)
		.with_context(|| format!("download: failed to write: {}", dest.display()))?;

	if let Some(expected) = expected_size
		&& copied != expected
	{
		bail!("download: truncated download from {url}: expected {expected} bytes, got {copied}");
	}

	Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
	let mut file = File::open(path)
		.with_context(|| format!("sha256_file: failed to open: {}", path.display()))?;
	let mut hasher = Sha256::new();
	let mut buffer = [0u8; 64 * 1024];

	loop {
		let read = file
			.read(&mut buffer)
			.with_context(|| format!("sha256_file: failed to read: {}", path.display()))?;

		if read == 0 {
			break;
		}

		hasher.update(&buffer[..read]);
	}

	Ok(hex::encode(hasher.finalize()))
}

fn find_asset<'a>(release: &'a Release, name: &str) -> Result<&'a Asset> {
	release
		.assets
		.iter()
		.find(|asset| asset.name == name)
		.with_context(|| format!("update: release {} has no asset {name}", release.tag_name))
}

fn confirm<I: BufRead, O: Write>(
	input: &mut I,
	output: &mut O,
	current: &str,
	latest: &str,
) -> Result<bool> {
	write!(output, "Update jpak {current} -> {latest}? [y/N] ")?;
	output.flush()?;

	let mut line = String::new();
	input.read_line(&mut line)?;

	Ok(matches!(
		line.trim().to_ascii_lowercase().as_str(),
		"y" | "yes"
	))
}

fn parse_version(raw: &str) -> Result<Version> {
	let invalid = || anyhow::anyhow!("update: invalid version: {raw}");

	let text = raw.trim();
	let text = text.strip_prefix('v').unwrap_or(text);
	let core = match text.split_once('+') {
		Some((core, _metadata)) => core,
		None => text,
	};
	let (core, prerelease) = match core.split_once('-') {
		Some((core, suffix)) if !suffix.is_empty() => (core, true),
		Some(_) => return Err(invalid()),
		None => (core, false),
	};

	let mut parts = core.split('.');
	let major = parts
		.next()
		.ok_or_else(invalid)?
		.parse()
		.map_err(|_| invalid())?;
	let minor = parts
		.next()
		.ok_or_else(invalid)?
		.parse()
		.map_err(|_| invalid())?;
	let patch = parts
		.next()
		.ok_or_else(invalid)?
		.parse()
		.map_err(|_| invalid())?;

	if parts.next().is_some() {
		return Err(invalid());
	}

	Ok(Version {
		major,
		minor,
		patch,
		prerelease,
	})
}

fn display_version(tag: &str) -> &str {
	tag.trim().strip_prefix('v').unwrap_or_else(|| tag.trim())
}

fn version_core(version: &Version) -> String {
	format!("{}.{}.{}", version.major, version.minor, version.patch)
}

fn target_asset(arch: &str, os: &str) -> Option<(&'static str, &'static str)> {
	match (arch, os) {
		("x86_64", "linux") => Some(("x86_64-unknown-linux-gnu", "tar.gz")),
		("aarch64", "macos") => Some(("aarch64-apple-darwin", "tar.gz")),
		("x86_64", "windows") => Some(("x86_64-pc-windows-msvc", "zip")),
		_ => None,
	}
}

fn binary_name(os: &str) -> &'static str {
	if os == "windows" { "jpak.exe" } else { "jpak" }
}

fn checksum_for(sums: &str, file_name: &str) -> Option<String> {
	for line in sums.lines() {
		let mut parts = line.split_whitespace();
		let Some(hash) = parts.next() else { continue };
		let Some(name) = parts.next() else { continue };

		if name.trim_start_matches('*') == file_name {
			return Some(hash.to_string());
		}
	}

	None
}

fn staging_path(exe: &Path, pid: u32) -> Result<PathBuf> {
	let dir = exe
		.parent()
		.filter(|parent| !parent.as_os_str().is_empty())
		.with_context(|| {
			format!(
				"update: cannot locate executable directory: {}",
				exe.display()
			)
		})?;

	Ok(if cfg!(windows) {
		dir.join(format!(".jpak-update-{pid}.exe"))
	} else {
		dir.join(format!(".jpak-update-{pid}"))
	})
}

#[cfg(not(windows))]
fn is_plain_binary_path(path: &Path, name: &str) -> bool {
	let mut count = 0;

	for component in path.components() {
		match component {
			Component::CurDir => {}
			Component::Normal(part) if part == name => count += 1,
			_ => return false,
		}
	}

	count == 1
}

#[cfg(not(windows))]
fn extract_binary(archive: &Path, staging: &Path, binary_name: &str) -> Result<()> {
	let file = File::open(archive)
		.with_context(|| format!("extract_binary: failed to open: {}", archive.display()))?;
	let gz = flate2::read::GzDecoder::new(file);
	let mut tar = tar::Archive::new(gz);
	let entries = tar
		.entries()
		.with_context(|| format!("extract_binary: invalid archive: {}", archive.display()))?;

	for entry in entries {
		let mut entry = entry
			.with_context(|| format!("extract_binary: invalid archive: {}", archive.display()))?;
		let path = entry
			.path()
			.with_context(|| format!("extract_binary: invalid entry in: {}", archive.display()))?
			.into_owned();

		if !is_plain_binary_path(&path, binary_name) || !entry.header().entry_type().is_file() {
			continue;
		}

		let mut out = File::create(staging)
			.with_context(|| format!("extract_binary: failed to create: {}", staging.display()))?;

		io::copy(&mut entry, &mut out)
			.with_context(|| format!("extract_binary: failed to extract: {}", staging.display()))?;
		drop(out);

		fs_set_executable(staging)?;
		return Ok(());
	}

	bail!(
		"update: archive {} has no {binary_name} binary",
		archive.display()
	)
}

#[cfg(windows)]
fn extract_binary(archive: &Path, staging: &Path, binary_name: &str) -> Result<()> {
	let file = File::open(archive)
		.with_context(|| format!("extract_binary: failed to open: {}", archive.display()))?;
	let mut zip = zip::ZipArchive::new(file)
		.with_context(|| format!("extract_binary: invalid archive: {}", archive.display()))?;
	let mut entry = match zip.by_name(binary_name) {
		Ok(entry) => entry,
		Err(_) => bail!(
			"update: archive {} has no {binary_name} binary",
			archive.display()
		),
	};
	let mut out = File::create(staging)
		.with_context(|| format!("extract_binary: failed to create: {}", staging.display()))?;

	io::copy(&mut entry, &mut out)
		.with_context(|| format!("extract_binary: failed to extract: {}", staging.display()))?;

	Ok(())
}

#[cfg(not(windows))]
fn fs_set_executable(path: &Path) -> Result<()> {
	use std::fs;

	fs::set_permissions(path, fs::Permissions::from_mode(0o755))
		.with_context(|| format!("update: failed to mark executable: {}", path.display()))
}

fn verify_staged(staging: &Path, expected: &Version) -> Result<()> {
	let output = Command::new(staging)
		.arg("--version")
		.output()
		.with_context(|| {
			format!(
				"update: failed to run downloaded binary: {}",
				staging.display()
			)
		})?;

	if !output.status.success() {
		bail!("update: downloaded binary failed its --version check");
	}

	let text = String::from_utf8_lossy(&output.stdout);
	let token = text.split_whitespace().next_back().unwrap_or("");
	let actual = parse_version(token).with_context(|| {
		format!(
			"update: downloaded binary reports an unreadable version: {}",
			token.trim()
		)
	})?;

	if actual != *expected {
		bail!(
			"update: downloaded binary reports {}, expected {}",
			token.trim(),
			version_core(expected)
		);
	}

	Ok(())
}

#[cfg(not(windows))]
fn replace_exe(staging: &Path, exe: &Path) -> Result<()> {
	std::fs::rename(staging, exe).with_context(|| {
		format!(
			"update: failed to replace {} (check directory permissions)",
			exe.display()
		)
	})
}

#[cfg(windows)]
fn replace_exe(staging: &Path, exe: &Path) -> Result<()> {
	let backup = backup_path(exe, process_id());
	let _ = std::fs::remove_file(&backup);

	std::fs::rename(exe, &backup).context(format!(
		"update: failed to move current executable aside: {}",
		exe.display()
	))?;

	if let Err(error) = std::fs::rename(staging, exe) {
		if let Err(rollback) = std::fs::rename(&backup, exe) {
			bail!(
				"update: failed to install the new binary ({error}) and failed to restore the previous executable from {} ({rollback})",
				backup.display()
			);
		}

		return Err(error)
			.context("update: failed to install the new binary (previous executable restored)");
	}

	if let Err(error) = std::fs::remove_file(&backup) {
		eprintln!(
			"update: warning: could not remove backup {}: {error}",
			backup.display()
		);
	}

	Ok(())
}

#[cfg(windows)]
fn backup_path(exe: &Path, pid: u32) -> PathBuf {
	let dir = exe.parent().unwrap_or_else(|| Path::new("."));
	let name = exe.file_name().map_or_else(
		|| "jpak.exe".to_string(),
		|n| n.to_string_lossy().into_owned(),
	);

	dir.join(format!("{name}.bak-{pid}"))
}

struct Cleanup(Vec<PathBuf>);

impl Drop for Cleanup {
	fn drop(&mut self) {
		for path in &self.0 {
			let _ = std::fs::remove_file(path);
		}
	}
}

#[cfg(test)]
mod tests {
	use std::io::Cursor;

	use super::*;

	fn version(major: u64, minor: u64, patch: u64) -> Version {
		Version {
			major,
			minor,
			patch,
			prerelease: false,
		}
	}

	fn temp_dir(name: &str) -> PathBuf {
		let dir = env::temp_dir().join(format!("jpak-update-test-{}-{name}", process_id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		dir
	}

	#[test]
	fn parses_versions() {
		assert_eq!(parse_version("v0.0.4").unwrap(), version(0, 0, 4));
		assert_eq!(parse_version("0.1.2").unwrap(), version(0, 1, 2));
		assert_eq!(parse_version("1.2.3+build").unwrap(), version(1, 2, 3));

		let prerelease = parse_version("0.1.0-rc.1").unwrap();
		assert!(prerelease.prerelease);
		assert!(prerelease < version(0, 1, 0));
	}

	#[test]
	fn rejects_malformed_versions() {
		for raw in [
			"", "v", "1", "1.2", "1.2.3.4", "a.b.c", "1..3", "1.2.x", "1.2.3-",
		] {
			assert!(
				parse_version(raw).is_err(),
				"expected {raw:?} to be rejected"
			);
		}
	}

	#[test]
	fn parses_and_dedupes_targets() {
		let inputs = vec![
			"com.example:a".to_string(),
			"org.example:b".to_string(),
			"com.example:a".to_string(),
		];
		let targets = parse_targets(&inputs).unwrap();

		assert_eq!(targets.len(), 2);
		assert_eq!(targets[0].key(), "com.example:a");
		assert_eq!(targets[1].key(), "org.example:b");
		assert!(targets.iter().all(|target| target.version.is_none()));
		assert!(parse_targets(&[]).unwrap().is_empty());
	}

	#[test]
	fn rejects_versioned_and_malformed_targets_together() {
		let inputs = vec!["com.example:a:1.2".to_string(), "nocolon".to_string()];
		let error = parse_targets(&inputs).unwrap_err().to_string();

		assert!(error.contains("com.example:a:1.2"), "{error}");
		assert!(error.contains("expected group:artifact"), "{error}");
		assert!(error.contains("nocolon"), "{error}");
	}

	#[test]
	fn validates_targets_against_project_deps() {
		let dir = temp_dir("targets");
		std::fs::write(
			dir.join("project.toml"),
			"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[deps]\n\"com.example:a\" = \"1.0\"\n",
		)
		.unwrap();
		let project = Project::load(&dir).unwrap();
		let known = parse_targets(&["com.example:a".to_string()]).unwrap();
		let unknown = parse_targets(&["com.example:missing".to_string()]).unwrap();

		validate_targets(&project, &known).unwrap();
		let error = validate_targets(&project, &unknown)
			.unwrap_err()
			.to_string();
		assert!(error.contains("com.example:missing"), "{error}");

		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn rejects_no_deps_with_targets() {
		let error = run(
			Path::new("."),
			UpdateOptions {
				targets: vec!["com.example:a".to_string()],
				no_deps: true,
				..UpdateOptions::default()
			},
		)
		.unwrap_err()
		.to_string();

		assert!(error.contains("--no-deps"), "{error}");
		assert!(error.contains("com.example:a"), "{error}");
	}

	#[test]
	fn plans_only_changed_candidates() {
		let deps = BTreeMap::from([
			("com.example:a".to_string(), "1.0".to_string()),
			("com.example:b".to_string(), "1.0".to_string()),
			("com.example:c".to_string(), "1.0".to_string()),
		]);
		let candidates = vec!["com.example:a".to_string(), "com.example:b".to_string()];
		let mut latest = |coord: &Coordinate| match coord.artifact.as_str() {
			"a" => Ok("2.0".to_string()),
			_ => Ok("1.0".to_string()),
		};

		let plan = plan_updates(&deps, &candidates, &mut latest).unwrap();

		assert_eq!(
			plan,
			[DepUpdate {
				key: "com.example:a".to_string(),
				current: "1.0".to_string(),
				latest: "2.0".to_string(),
			}]
		);
	}

	#[test]
	fn plan_collects_latest_failures() {
		let deps = BTreeMap::from([
			("com.example:a".to_string(), "1.0".to_string()),
			("com.example:c".to_string(), "1.0".to_string()),
		]);
		let candidates = deps.keys().cloned().collect::<Vec<_>>();
		let mut latest = |coord: &Coordinate| match coord.artifact.as_str() {
			"a" => Ok("2.0".to_string()),
			artifact => Err(anyhow::anyhow!("boom {artifact}")),
		};

		let error = plan_updates(&deps, &candidates, &mut latest)
			.unwrap_err()
			.to_string();

		assert!(error.contains("com.example:c"), "{error}");
		assert!(error.contains("boom c"), "{error}");
	}

	#[test]
	fn plan_with_no_candidates_is_empty() {
		let mut latest = |_: &Coordinate| Ok("2.0".to_string());

		assert!(
			plan_updates(&BTreeMap::new(), &[], &mut latest)
				.unwrap()
				.is_empty()
		);
	}

	#[test]
	fn compares_versions() {
		assert!(parse_version("v0.0.4").unwrap() > parse_version("0.0.3").unwrap());
		assert_eq!(
			parse_version("v0.0.4").unwrap(),
			parse_version("0.0.4").unwrap()
		);
		assert!(parse_version("0.0.5").unwrap() > parse_version("v0.0.4").unwrap());
	}

	#[test]
	fn maps_supported_targets() {
		assert_eq!(
			target_asset("x86_64", "linux"),
			Some(("x86_64-unknown-linux-gnu", "tar.gz"))
		);
		assert_eq!(
			target_asset("aarch64", "macos"),
			Some(("aarch64-apple-darwin", "tar.gz"))
		);
		assert_eq!(
			target_asset("x86_64", "windows"),
			Some(("x86_64-pc-windows-msvc", "zip"))
		);
	}

	#[test]
	fn rejects_unsupported_targets() {
		for (arch, os) in [
			("x86_64", "macos"),
			("aarch64", "linux"),
			("aarch64", "windows"),
			("x86", "linux"),
			("riscv64", "linux"),
		] {
			assert_eq!(
				target_asset(arch, os),
				None,
				"{arch}-{os} should be unsupported"
			);
		}
	}

	#[test]
	fn selects_assets_from_release_json() {
		let release: Release = serde_json::from_str(
			r#"{
				"tag_name": "v0.0.4",
				"id": 123,
				"draft": false,
				"prerelease": false,
				"assets": [
					{"name": "jpak-x86_64-unknown-linux-gnu.tar.gz", "browser_download_url": "https://example.invalid/linux.tar.gz", "size": 10},
					{"name": "SHA256SUMS", "browser_download_url": "https://example.invalid/SHA256SUMS", "size": 3}
				]
			}"#,
		)
		.unwrap();

		let asset = find_asset(&release, "jpak-x86_64-unknown-linux-gnu.tar.gz").unwrap();
		assert_eq!(
			asset.browser_download_url,
			"https://example.invalid/linux.tar.gz"
		);
		assert_eq!(asset.size, Some(10));
		assert!(find_asset(&release, "jpak-aarch64-apple-darwin.tar.gz").is_err());
	}

	#[test]
	fn finds_checksums_by_exact_name() {
		let sums = "\
\n\
lonelytoken\n\
aaaa1111  jpak-x86_64-unknown-linux-gnu.tar.gz\n\
BBBB2222 *jpak-aarch64-apple-darwin.tar.gz\n\
cccc3333  jpak-x86_64-unknown-linux-gnu.tar.gz.sig\n";

		assert_eq!(
			checksum_for(sums, "jpak-x86_64-unknown-linux-gnu.tar.gz").as_deref(),
			Some("aaaa1111")
		);
		assert_eq!(
			checksum_for(sums, "jpak-aarch64-apple-darwin.tar.gz").as_deref(),
			Some("BBBB2222")
		);
		assert_eq!(checksum_for(sums, "missing.tar.gz"), None);
	}

	#[test]
	fn parses_confirmation_answers() {
		for (input, expected) in [
			("y\n", true),
			("yes\n", true),
			("Y\n", true),
			("\n", false),
			("n\n", false),
			("", false),
		] {
			let mut reader = Cursor::new(input.as_bytes());
			let mut output = Cursor::new(Vec::new());

			assert_eq!(
				confirm(&mut reader, &mut output, "0.0.3", "0.0.4").unwrap(),
				expected,
				"{input:?}"
			);
		}
	}

	#[test]
	fn validates_binary_paths() {
		assert!(is_plain_binary_path(Path::new("jpak"), "jpak"));
		assert!(is_plain_binary_path(Path::new("./jpak"), "jpak"));
		assert!(!is_plain_binary_path(Path::new("../jpak"), "jpak"));
		assert!(!is_plain_binary_path(Path::new("/jpak"), "jpak"));
		assert!(!is_plain_binary_path(Path::new("sub/jpak"), "jpak"));
		assert!(!is_plain_binary_path(Path::new("jpak.exe"), "jpak"));
		assert!(is_plain_binary_path(Path::new("jpak.exe"), "jpak.exe"));
	}

	#[test]
	fn stages_next_to_executable() {
		let staging = staging_path(Path::new("/some/dir/jpak"), 4242).unwrap();
		let name = staging.file_name().unwrap().to_string_lossy();

		assert!(name.starts_with(".jpak-update-4242"), "{name}");
		assert_eq!(staging.parent(), Some(Path::new("/some/dir")));

		if cfg!(windows) {
			assert!(name.ends_with(".exe"), "{name}");
		}
	}

	#[cfg(not(windows))]
	#[test]
	fn extracts_binary_from_tar_gz_and_ignores_other_entries() {
		let dir = temp_dir("tar");
		let archive = dir.join("jpak.tar.gz");
		let staging = dir.join("staging");

		{
			let file = File::create(&archive).unwrap();
			let gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
			let mut builder = tar::Builder::new(gz);

			let mut nested = tar::Header::new_gnu();
			nested.set_size(b"nested".len() as u64);
			builder
				.append_data(&mut nested, "sub/jpak", &b"nested"[..])
				.unwrap();

			let mut other = tar::Header::new_gnu();
			other.set_size(b"other".len() as u64);
			builder
				.append_data(&mut other, "other.txt", &b"other"[..])
				.unwrap();

			let mut header = tar::Header::new_gnu();
			header.set_size(b"fake-binary".len() as u64);
			header.set_mode(0o755);
			builder
				.append_data(&mut header, "jpak", &b"fake-binary"[..])
				.unwrap();

			let gz = builder.into_inner().unwrap();
			gz.finish().unwrap();
		}

		extract_binary(&archive, &staging, "jpak").unwrap();

		assert_eq!(std::fs::read(&staging).unwrap(), b"fake-binary");
		assert!(!dir.join("sub").exists());
		assert!(!dir.join("other.txt").exists());

		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			let mode = std::fs::metadata(&staging).unwrap().permissions().mode();
			assert_eq!(mode & 0o777, 0o755);
		}

		let _ = std::fs::remove_dir_all(&dir);
	}

	#[cfg(not(windows))]
	#[test]
	fn verifies_staged_binary_version() {
		let dir = temp_dir("verify");
		let staging = dir.join("staging");

		std::fs::write(&staging, "#!/bin/sh\necho 'jpak 9.9.9'\n").unwrap();
		fs_set_executable(&staging).unwrap();

		verify_staged(&staging, &version(9, 9, 9)).unwrap();
		assert!(verify_staged(&staging, &version(1, 2, 3)).is_err());

		let _ = std::fs::remove_dir_all(&dir);
	}

	#[cfg(windows)]
	#[test]
	fn extracts_binary_from_zip() {
		let dir = temp_dir("zip");
		let archive = dir.join("jpak.zip");
		let staging = dir.join("staging.exe");

		{
			let file = File::create(&archive).unwrap();
			let mut zip = zip::ZipWriter::new(file);
			let options = zip::write::SimpleFileOptions::default()
				.compression_method(zip::CompressionMethod::Stored);
			zip.start_file("jpak.exe", options).unwrap();
			zip.write_all(b"fake-binary").unwrap();
			zip.finish().unwrap();
		}

		extract_binary(&archive, &staging, "jpak.exe").unwrap();
		assert_eq!(std::fs::read(&staging).unwrap(), b"fake-binary");

		let _ = std::fs::remove_dir_all(&dir);
	}

	#[cfg(not(windows))]
	#[test]
	fn replaces_executable_on_unix() {
		let dir = temp_dir("replace-unix");
		let exe = dir.join("jpak");
		let staging = dir.join("staging");

		std::fs::write(&exe, b"old").unwrap();
		std::fs::write(&staging, b"new").unwrap();

		replace_exe(&staging, &exe).unwrap();

		assert_eq!(std::fs::read(&exe).unwrap(), b"new");
		assert!(!staging.exists());

		let _ = std::fs::remove_dir_all(&dir);
	}

	#[cfg(windows)]
	#[test]
	fn replaces_executable_on_windows() {
		let dir = temp_dir("replace-windows");
		let exe = dir.join("jpak.exe");
		let staging = dir.join("staging.exe");

		std::fs::write(&exe, b"old").unwrap();
		std::fs::write(&staging, b"new").unwrap();

		replace_exe(&staging, &exe).unwrap();

		assert_eq!(std::fs::read(&exe).unwrap(), b"new");
		assert!(!staging.exists());

		let _ = std::fs::remove_dir_all(&dir);
	}
}
