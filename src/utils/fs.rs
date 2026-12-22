use std::io::{ErrorKind, Write};
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, path::PathBuf};

use anyhow::{Context, Result};

/// Cleans the directory at the given path
pub fn clean_dir(path: &Path) -> Result<()> {
	match fs::symlink_metadata(path) {
		Ok(meta) if meta.file_type().is_symlink() => {
			fs::remove_file(path)
				.with_context(|| format!("clean_dir: failed to remove: {}", path.display()))?;
		}
		Ok(meta) if meta.is_dir() => {
			fs::remove_dir_all(path)
				.with_context(|| format!("clean_dir: failed to remove: {}", path.display()))?;
		}
		Ok(_) => {
			fs::remove_file(path)
				.with_context(|| format!("clean_dir: failed to remove: {}", path.display()))?;
		}
		Err(error) if error.kind() == ErrorKind::NotFound => {}
		Err(error) => {
			return Err(error)
				.with_context(|| format!("clean_dir: failed to inspect: {}", path.display()));
		}
	}

	fs::create_dir_all(path)
		.with_context(|| format!("clean_dir: failed to create: {}", path.display()))
}

static WRITE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Atomically writes the information in path using a .tmp file
pub fn write(path: &Path, bytes: Vec<u8>) -> Result<()> {
	let temp = temp_path(path);

	let result = (|| {
		let mut file = fs::File::create(&temp)
			.with_context(|| format!("write: failed to write: {}", temp.display()))?;
		file.write_all(&bytes)
			.with_context(|| format!("write: failed to write: {}", temp.display()))?;
		file.sync_all()
			.with_context(|| format!("write: failed to sync: {}", temp.display()))?;
		drop(file);

		fs::rename(&temp, path).with_context(|| {
			format!(
				"write: failed to move: {} -> {}",
				temp.display(),
				path.display()
			)
		})?;

		Ok(())
	})();

	if result.is_err() {
		let _ = fs::remove_file(&temp);
	}

	result
}

fn temp_path(path: &Path) -> PathBuf {
	let pid = std::process::id();
	let counter = WRITE_COUNTER.fetch_add(1, Ordering::Relaxed);
	let name = path
		.file_name()
		.map(|name| name.to_string_lossy())
		.unwrap_or_default();
	let temp_name = format!(".{name}.jpak-{pid}-{counter}.tmp");

	match path.parent() {
		Some(parent) => parent.join(temp_name),
		None => PathBuf::from(temp_name),
	}
}

/// Returns the relative version of the path, stripping the root from prefix
pub fn relative(root: &Path, path: &Path) -> PathBuf {
	path.strip_prefix(root).unwrap_or(path).to_path_buf()
}

// Returns the normalization of the given path
pub fn normalize(path: &Path) -> PathBuf {
	let mut out = PathBuf::new();

	for comp in path.components() {
		match comp {
			Component::CurDir => {}
			Component::ParentDir => {
				if !out.pop() && !out.has_root() {
					out.push(comp.as_os_str());
				}
			}
			_ => out.push(comp.as_os_str()),
		}
	}

	out
}
