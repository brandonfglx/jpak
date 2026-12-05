use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use sha1::{Digest, Sha1};
use sha2::Sha256;

use crate::deps::coordinate::Coordinate;

pub struct Cache {
	root: PathBuf,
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
		Self { root: root.into() }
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
		let bytes = fetch_bytes(&url)?;

		if let Some(exp) = fetch_optional_text(&format!("{url}.sha1"))? {
			let exp = exp.split_whitespace().next().unwrap_or("");
			let actual = hex::encode(Sha1::digest(&bytes));

			if !exp.is_empty() && !actual.eq_ignore_ascii_case(exp) {
				bail!("ensure: sha1 mismatch: {}", url);
			}
		}

		if let Some(parent) = path.parent() {
			fs::create_dir_all(parent)
				.with_context(|| format!("ensure: failed to create: {}", parent.display()))?;
		}

		let temp = path.with_extension(format!("{ext}.temp-{}", std::process::id()));

		fs::write(&temp, bytes)
			.with_context(|| format!("ensure: failed to write: {}", temp.display()))?;
		fs::rename(&temp, &path)
			.with_context(|| format!("ensure: failed to move: {}", path.display()))?;

		Ok(path)
	}

	pub fn sha256(path: &Path) -> Result<String> {
		let bytes = fs::read(path)
			.with_context(|| format!("sha256: failed to read: {}", path.display()))?;
		Ok(hex::encode(Sha256::digest(&bytes)))
	}

	pub fn fetch_text(url: &str) -> Result<String> {
		let bytes = fetch_bytes(url)?;
		String::from_utf8(bytes).with_context(|| format!("fetch_text: non-UTF-8 response: {}", url))
	}
}

fn fetch_bytes(url: &str) -> Result<Vec<u8>> {
	let mut resp = ureq::get(url)
		.call()
		.with_context(|| format!("fetch_bytes: failed to fetch: {}", url))?;

	Ok(resp.body_mut().read_to_vec()?)
}

fn fetch_optional_text(url: &str) -> Result<Option<String>> {
	match ureq::get(url).call() {
		Ok(response) => {
			let mut reader = response.into_body().into_reader();
			let mut text = String::new();

			reader.read_to_string(&mut text).with_context(|| {
				format!("fetch_optional_text: failed to read response: {}", url)
			})?;

			Ok(Some(text))
		}
		Err(ureq::Error::StatusCode(404)) => Ok(None),
		Err(error) => Err::<Option<String>, _>(error)
			.with_context(|| format!("fetch_optional_text: failed to fetch: {}", url)),
	}
}
