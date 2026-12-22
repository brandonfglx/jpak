use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sha1::{Digest, Sha1};
use sha2::Sha256;

use crate::deps::coordinate::Coordinate;

const MAX_TEXT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ATTEMPTS: usize = 3;

pub struct Cache {
	root: PathBuf,
	agent: ureq::Agent,
}

impl Cache {
	pub fn new() -> Result<Self> {
		if let Some(root) = env::var_os("JPAK_CACHE") {
			return Ok(Self::at(root));
		}

		let root = dirs::cache_dir()
			.context("new: cannot find cache directory - set $JPAK_CACHE")?
			.join("jpak");

		Ok(Self::at(root))
	}

	pub fn at(root: impl Into<PathBuf>) -> Self {
		Self {
			root: root.into(),
			agent: agent(),
		}
	}

	pub fn root(&self) -> &Path {
		&self.root
	}

	pub fn artifact_path(&self, coord: &Coordinate, ext: &str) -> Result<PathBuf> {
		Ok(self
			.root
			.join("maven2")
			.join(coord.relative_dir()?)
			.join(coord.file_name(ext)?))
	}

	pub fn ensure(&self, coord: &Coordinate, ext: &str, repo: &str) -> Result<PathBuf> {
		let path = self.artifact_path(coord, ext)?;

		if path.is_file() && path.metadata().map(|meta| meta.len() > 0).unwrap_or(false) {
			return Ok(path);
		}

		let rel = format!("{}/{}", coord.relative_dir()?, coord.file_name(ext)?);
		let url = format!("{}/{}", repo.trim_end_matches('/'), rel);
		let expected_sha1 = self.fetch_optional_text(&format!("{url}.sha1"));

		if let Some(parent) = path.parent() {
			fs::create_dir_all(parent)
				.with_context(|| format!("ensure: failed to create: {}", parent.display()))?;
		}

		let temp_name = format!(
			".{}.download-{}.tmp",
			path.file_name()
				.map(|name| name.to_string_lossy())
				.unwrap_or_default(),
			std::process::id()
		);
		let temp = path.with_file_name(temp_name);

		let result = self.download(&url, &temp, expected_sha1.as_deref());

		if result.is_err() {
			let _ = fs::remove_file(&temp);
			return result.map(|_| path);
		}

		fs::rename(&temp, &path).with_context(|| {
			format!(
				"ensure: failed to move: {} -> {}",
				temp.display(),
				path.display()
			)
		})?;

		Ok(path)
	}

	pub fn evict(&self, path: &Path) -> Result<()> {
		match fs::remove_file(path) {
			Ok(()) => Ok(()),
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
			Err(error) => {
				Err(error).with_context(|| format!("evict: failed to remove: {}", path.display()))
			}
		}
	}

	fn download(&self, url: &str, temp: &Path, expected_sha1: Option<&str>) -> Result<()> {
		let mut response = get_with_retry(&self.agent, url)
			.with_context(|| format!("download: failed to fetch: {url}"))?;

		let expected_len = response
			.headers()
			.get("content-length")
			.and_then(|value| value.to_str().ok())
			.and_then(|value| value.trim().parse::<u64>().ok());

		let mut file = File::create(temp)
			.with_context(|| format!("download: failed to create: {}", temp.display()))?;
		let mut reader = response.body_mut().as_reader();
		let mut hasher = Sha1::new();
		let mut buffer = [0u8; 64 * 1024];
		let mut total: u64 = 0;

		loop {
			let read = reader
				.read(&mut buffer)
				.with_context(|| format!("download: failed to read: {url}"))?;

			if read == 0 {
				break;
			}

			file.write_all(&buffer[..read])
				.with_context(|| format!("download: failed to write: {}", temp.display()))?;
			hasher.update(&buffer[..read]);
			total += read as u64;
		}

		file.flush()
			.with_context(|| format!("download: failed to write: {}", temp.display()))?;

		if let Some(expected_len) = expected_len
			&& total != expected_len
		{
			bail!(
				"download: truncated download from {url}: expected {expected_len} bytes, got {total}"
			);
		}

		if total == 0 {
			bail!("download: empty download from {url}");
		}

		if let Some(expected) = expected_sha1 {
			let expected = expected.split_whitespace().next().unwrap_or("");

			if !expected.is_empty() {
				let actual = hex::encode(hasher.finalize());

				if !actual.eq_ignore_ascii_case(expected) {
					bail!("download: sha1 mismatch: {url}");
				}
			}
		}

		Ok(())
	}

	pub fn sha256(path: &Path) -> Result<String> {
		let mut file = File::open(path)
			.with_context(|| format!("sha256: failed to open: {}", path.display()))?;
		let mut hasher = Sha256::new();
		let mut buffer = [0u8; 64 * 1024];

		loop {
			let read = file
				.read(&mut buffer)
				.with_context(|| format!("sha256: failed to read: {}", path.display()))?;

			if read == 0 {
				break;
			}

			hasher.update(&buffer[..read]);
		}

		Ok(hex::encode(hasher.finalize()))
	}

	pub fn fetch_text(&self, url: &str) -> Result<String> {
		let mut response = get_with_retry(&self.agent, url)
			.with_context(|| format!("fetch_text: failed to fetch: {url}"))?;
		let mut bytes = Vec::new();

		response
			.body_mut()
			.as_reader()
			.take(MAX_TEXT_BYTES + 1)
			.read_to_end(&mut bytes)
			.with_context(|| format!("fetch_text: failed to read response: {url}"))?;

		if bytes.len() as u64 > MAX_TEXT_BYTES {
			bail!("fetch_text: response too large: {url}");
		}

		String::from_utf8(bytes).with_context(|| format!("fetch_text: non-UTF-8 response: {url}"))
	}

	fn fetch_optional_text(&self, url: &str) -> Option<String> {
		match get_with_retry(&self.agent, url) {
			Ok(mut response) => {
				let mut text = String::new();
				let mut reader = response.body_mut().as_reader();

				match reader.read_to_string(&mut text) {
					Ok(_) => Some(text),
					Err(error) => {
						eprintln!(
							"cache: warning: failed to read checksum response: {url} ({error})"
						);
						None
					}
				}
			}
			Err(ureq::Error::StatusCode(404)) => None,
			Err(error) => {
				eprintln!("cache: warning: failed to fetch checksum: {url} ({error})");
				None
			}
		}
	}
}

fn agent() -> ureq::Agent {
	ureq::Agent::config_builder()
		.user_agent(format!("jpak/{}", env!("CARGO_PKG_VERSION")))
		.timeout_connect(Some(Duration::from_secs(10)))
		.timeout_resolve(Some(Duration::from_secs(10)))
		.timeout_per_read(Some(Duration::from_secs(30)))
		.build()
		.new_agent()
}

fn get_with_retry(
	agent: &ureq::Agent,
	url: &str,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
	if crate::utils::verbosity() > 0 {
		eprintln!("fetch {url}");
	}

	let mut attempt = 0;

	loop {
		match agent.get(url).call() {
			Ok(response) => return Ok(response),
			Err(error) => {
				attempt += 1;

				if attempt >= MAX_ATTEMPTS || !is_transient(&error) {
					return Err(error);
				}

				std::thread::sleep(Duration::from_millis(200 << (attempt - 1)));
			}
		}
	}
}

fn is_transient(error: &ureq::Error) -> bool {
	match error {
		ureq::Error::StatusCode(code) => matches!(code, 408 | 429 | 500 | 502 | 503 | 504),
		ureq::Error::Io(_) | ureq::Error::Timeout(_) | ureq::Error::HostNotFound => true,
		_ => false,
	}
}
