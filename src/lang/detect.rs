use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use regex::Regex;

use crate::lang::descriptor::{LanguageDescriptor, ToolDescriptor};

#[derive(Debug, Clone)]
pub struct Detection {
	pub key: String,
	pub invoc: String,
	pub path: Option<PathBuf>,
	pub version: Option<String>,
	pub version_key: Option<String>,
	pub required: bool,
}

pub struct Candidate {
	path: PathBuf,
	invoc: String,
}

pub fn detect_all(desc: &LanguageDescriptor) -> Result<Vec<Detection>> {
	desc.tools.iter().map(detect_tool).collect()
}

pub fn detect_tool(tool: &ToolDescriptor) -> Result<Detection> {
	if tool.names.is_empty() {
		bail!("detect_tool: tool {} has no name", tool.key);
	}

	if let Some(candidate) = candidates(tool).into_iter().next() {
		let version = read_version(&candidate.path, tool)?;

		return Ok(Detection {
			key: tool.key.clone(),
			invoc: candidate.invoc,
			path: Some(candidate.path),
			version,
			version_key: tool.version_key.clone(),
			required: tool.required,
		});
	}

	Ok(Detection {
		key: tool.key.clone(),
		invoc: tool.names[0].clone(),
		path: None,
		version: None,
		version_key: tool.version_key.clone(),
		required: tool.required,
	})
}

pub fn candidates(tool: &ToolDescriptor) -> Vec<Candidate> {
	let mut candidates = Vec::new();

	for env in &tool.env {
		let Some(val) = env::var_os(env) else {
			continue;
		};

		let val = PathBuf::from(val);

		if is_exe(&val) {
			candidates.push(Candidate {
				invoc: val.to_string_lossy().into_owned(),
				path: val,
			});
			continue;
		}

		if val.is_dir() {
			for name in &tool.names {
				if let Some(path) = env_dir_candidate(&val, tool.env_subdir.as_deref(), name) {
					candidates.push(Candidate {
						invoc: path.to_string_lossy().into_owned(),
						path,
					});
				}
			}
		}
	}

	for name in &tool.names {
		if let Some(path) = find_on_path(name) {
			candidates.push(Candidate {
				invoc: name.clone(),
				path,
			});
		}
	}

	candidates
}

fn env_dir_candidate(dir: &Path, subdir: Option<&str>, name: &str) -> Option<PathBuf> {
	let mut path = dir.to_path_buf();

	if let Some(subdir) = subdir {
		path.push(subdir);
	}

	path.push(name);
	resolve_exe(path)
}

fn find_on_path(name: &str) -> Option<PathBuf> {
	let path = env::var_os("PATH")?;

	for dir in env::split_paths(&path) {
		if let Some(path) = resolve_exe(dir.join(name)) {
			return Some(path);
		}
	}

	None
}

fn resolve_exe(path: PathBuf) -> Option<PathBuf> {
	if is_exe(&path) {
		return Some(path);
	}

	#[cfg(windows)]
	{
		let path = path.with_extension("exe");

		if is_exe(&path) {
			return Some(path);
		}
	}

	None
}

fn is_exe(path: &Path) -> bool {
	if !path.is_file() {
		return false;
	}

	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;

		return path
			.metadata()
			.map(|md| md.permissions().mode() & 0o111 != 0)
			.unwrap_or(false);
	}

	#[cfg(not(unix))]
	{
		true
	}
}

fn read_version(path: &Path, tool: &ToolDescriptor) -> Result<Option<String>> {
	if tool.version_args.is_empty() {
		return Ok(None);
	}

	let Ok(output) = Command::new(path).args(&tool.version_args).output() else {
		return Ok(None);
	};

	let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
	text.push_str(&String::from_utf8_lossy(&output.stderr));

	let Some(pattern) = &tool.version_regex else {
		return Ok(None);
	};

	let regex = Regex::new(pattern)
		.with_context(|| format!("read_version: invalid version regex: {}", pattern))?;

	let Some(captures) = regex.captures(&text) else {
		return Ok(None);
	};

	let Some(capture) = captures.get(1) else {
		return Ok(None);
	};

	let mut version = capture.as_str().to_string();

	if tool.version_major {
		version = version.split('.').next().unwrap_or_default().to_string();
	}

	Ok(Some(version))
}
