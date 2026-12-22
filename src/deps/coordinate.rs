use std::fmt;

use anyhow::{Result, bail};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Coordinate {
	pub group: String,
	pub artifact: String,
	pub version: Option<String>,
}

impl Coordinate {
	pub fn parse(input: &str) -> Result<Self> {
		let parts: Vec<&str> = input.split(':').collect();

		match parts.as_slice() {
			[group, artifact] => Self::new(group, artifact, None),
			[group, artifact, version] => Self::new(group, artifact, Some(version)),
			_ => bail!("parse: expected group:artifact[:version]: {}", input),
		}
	}

	pub fn with_version(&self, version: impl Into<String>) -> Self {
		Self {
			group: self.group.clone(),
			artifact: self.artifact.clone(),
			version: Some(version.into()),
		}
	}

	pub fn key(&self) -> String {
		format!("{}:{}", self.group, self.artifact)
	}

	pub fn require_version(&self) -> Result<&str> {
		self.version
			.as_deref()
			.ok_or_else(|| anyhow::anyhow!("require_version: missing version"))
	}

	pub fn validate(&self) -> Result<()> {
		if self.group.split('.').any(|part| part.is_empty()) {
			bail!("new: invalid group: {}", self.group);
		}

		for part in self.group.split('.') {
			validate_segment("group", part)?;
		}

		validate_segment("artifact", &self.artifact)?;

		if let Some(version) = &self.version {
			validate_segment("version", version)?;
		}

		Ok(())
	}

	pub fn relative_dir(&self) -> Result<String> {
		self.validate()?;

		Ok(format!(
			"{}/{}/{}",
			self.group.replace('.', "/"),
			self.artifact,
			self.require_version()?
		))
	}

	pub fn file_name(&self, ext: &str) -> Result<String> {
		self.validate()?;

		Ok(format!(
			"{}-{}.{}",
			self.artifact,
			self.require_version()?,
			ext
		))
	}

	fn new(group: &str, artifact: &str, version: Option<&str>) -> Result<Self> {
		let group = group.trim();
		let artifact = artifact.trim();

		if group.is_empty() {
			bail!("new: group is empty");
		}

		if artifact.is_empty() {
			bail!("new: artifact is empty");
		}

		let version = version.map(str::trim);

		if version.is_some_and(str::is_empty) {
			bail!("new: version cannot exist and empty");
		}

		let coordinate = Self {
			group: group.to_string(),
			artifact: artifact.to_string(),
			version: version.map(str::to_string),
		};
		coordinate.validate()?;

		Ok(coordinate)
	}
}

fn validate_segment(kind: &str, value: &str) -> Result<()> {
	let valid = value != "."
		&& value != ".."
		&& value
			.chars()
			.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '+'));

	if !valid {
		bail!("new: invalid {kind}: {value}");
	}

	Ok(())
}

impl fmt::Display for Coordinate {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}:{}", self.group, self.artifact)?;

		if let Some(version) = &self.version {
			write!(f, ":{version}")?;
		}

		Ok(())
	}
}
