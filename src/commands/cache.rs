use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use walkdir::WalkDir;

use crate::deps::cache::Cache;
use crate::utils::fs::normalize;

pub fn run(clean: bool) -> Result<()> {
	let cache = Cache::new()?;
	let root = cache.root().to_path_buf();

	if clean {
		return clean_cache(cache, &root);
	}

	let (files, bytes) = cache_stats(&root);
	println!("Cache: {}", root.display());
	println!("Artifacts: {files} files, {}", format_bytes(bytes));

	Ok(())
}

fn clean_cache(cache: Cache, root: &Path) -> Result<()> {
	let (files, bytes) = cache_stats(root);

	if files == 0 && !root.exists() {
		println!("Cache: {} (already empty)", root.display());
		return Ok(());
	}

	ensure_safe_cache_root(root)?;

	match fs::symlink_metadata(root) {
		Ok(meta) if meta.is_dir() => fs::remove_dir_all(root)
			.with_context(|| format!("cache: failed to remove: {}", root.display()))?,
		Ok(_) => fs::remove_file(root)
			.with_context(|| format!("cache: failed to remove: {}", root.display()))?,
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
		Err(error) => {
			return Err(error)
				.with_context(|| format!("cache: failed to inspect: {}", root.display()));
		}
	}

	println!(
		"Removed cache at {} ({files} files, {})",
		root.display(),
		format_bytes(bytes)
	);

	let _ = cache;
	Ok(())
}

fn ensure_safe_cache_root(root: &Path) -> Result<()> {
	let normalized = normalize(root);

	if normalized.parent().is_none() || normalized.as_os_str() == "/" {
		bail!(
			"cache: refusing to remove unsafe cache directory: {}",
			root.display()
		);
	}

	if normalized.components().count() < 2 {
		bail!(
			"cache: refusing to remove unsafe cache directory: {}",
			root.display()
		);
	}

	Ok(())
}

fn cache_stats(root: &Path) -> (usize, u64) {
	if !root.is_dir() {
		return (0, 0);
	}

	let mut files = 0usize;
	let mut bytes = 0u64;

	for entry in WalkDir::new(root)
		.into_iter()
		.filter_map(|entry| entry.ok())
	{
		if entry.file_type().is_file() {
			files += 1;
			if let Ok(metadata) = entry.metadata() {
				bytes += metadata.len();
			}
		}
	}

	(files, bytes)
}

fn format_bytes(bytes: u64) -> String {
	const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
	let mut value = bytes as f64;
	let mut unit = 0;

	while value >= 1024.0 && unit < UNITS.len() - 1 {
		value /= 1024.0;
		unit += 1;
	}

	if unit == 0 {
		format!("{bytes} {}", UNITS[unit])
	} else {
		format!("{value:.1} {}", UNITS[unit])
	}
}
