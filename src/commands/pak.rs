use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::commands::build;
use crate::deps::resolver::Resolver;
use crate::lang::command;
use crate::lang::descriptor::{self, LanguageDescriptor, PakDescriptor};
use crate::lang::toolchain;
use crate::project::{PROJECT_CONFIG, Project};
use crate::utils::fs::{clean_dir, normalize};

const DEFAULT_PAK_OUTPUT: &str = "{build}/package";
const DEFAULT_PAK_TYPE: &str = "app-image";
const PAK_INPUT: &str = "package-input";

#[derive(Debug, Default, Clone)]
pub struct PakOptions {
	pub kind: Option<String>,
	pub name: Option<String>,
	pub output: Option<String>,
	pub args: Vec<String>,
}

pub fn run(start: &Path, options: PakOptions) -> Result<()> {
	let project = Project::discover(start)?;
	pak(&project, &options)
}

pub fn pak(project: &Project, options: &PakOptions) -> Result<()> {
	let lang = &project.config().lang;
	let desc = descriptor::find(&project.config().project.lang)?;
	let pak = desc.as_ref().map(|desc| &desc.pak);
	let cmds = desc.as_ref().map(|desc| &desc.cmds);

	let kind = options
		.kind
		.clone()
		.filter(|kind| !kind.trim().is_empty())
		.or_else(|| lang.pak_type.clone())
		.or_else(|| pak.and_then(|pak| pak.kind.clone()))
		.filter(|kind| !kind.trim().is_empty())
		.unwrap_or_else(|| DEFAULT_PAK_TYPE.to_string());
	let native = kind == "native-image";

	let Some(template) = (if native {
		lang.pak_native
			.as_deref()
			.or_else(|| cmds.and_then(|cmds| cmds.get("pak-native").map(Vec::as_slice)))
	} else {
		lang.pak
			.as_deref()
			.or_else(|| cmds.and_then(|cmds| cmds.get("pak").map(Vec::as_slice)))
	}) else {
		bail!("pak: packaging not configured: {}", PROJECT_CONFIG);
	};

	let build_step = lang
		.pak_build
		.as_deref()
		.or_else(|| cmds.and_then(|cmds| cmds.get("pak-build").map(Vec::as_slice)));

	let native_exe = if native {
		let desc = desc.as_ref().with_context(|| {
			format!(
				"pak: native-image packaging requires a language descriptor: {}",
				PROJECT_CONFIG
			)
		})?;
		let switchable = desc
			.switchables
			.iter()
			.find(|switchable| switchable.tools.iter().any(|tool| tool == "native-image"))
			.with_context(|| {
				format!(
					"pak: native-image packaging is not configured for {} projects: {}",
					desc.id, PROJECT_CONFIG
				)
			})?;
		let (_, exe) = toolchain::native_image_for(project, desc, switchable)?;
		Some(exe)
	} else {
		None
	};

	let mut resolver = Resolver::new(project)?;
	let built = build::build(project, &mut resolver)?;
	let main = lang
		.main
		.clone()
		.or_else(|| desc.as_ref().and_then(|desc| desc.defaults.main.clone()))
		.filter(|main| !main.trim().is_empty());
	let output = pak_output(project, pak, options.output.as_deref())?;
	let name = options
		.name
		.clone()
		.filter(|name| !name.trim().is_empty())
		.or_else(|| lang.pak_name.clone())
		.filter(|name| !name.trim().is_empty())
		.unwrap_or_else(|| project.config().project.name.clone());
	let jar_name = format!("{}.jar", safe_name(&name));
	let input = project.build().join(PAK_INPUT);
	let jar = input.join(&jar_name);
	let input = normalize(&input);
	let output = normalize(&output);
	let classes = normalize(&built.dir);

	if output.starts_with(&input)
		|| input.starts_with(&output)
		|| output.starts_with(&classes)
		|| classes.starts_with(&output)
	{
		bail!(
			"pak: overlapping output and artifacts: {}",
			output.display()
		);
	}

	if !native {
		prepare_dir(project, &input)?;
		prepare_dir(project, &output)?;
		copy_artifacts(&built.artifacts, &input)?;
	}

	let sources = command::sources(project)?;
	let sources_file = command::write_sources(project, &sources)?;
	let mut vars = command::variables(project, &sources_file, &built.dir, &built.classpath)?;

	if let Some(main) = main {
		vars.insert("main".to_string(), main);
	}

	if let Some(exe) = &native_exe {
		prepare_dir(project, &output)?;
		let bin = output.join(safe_name(&name));

		for candidate in [bin.clone(), bin.with_extension("exe")] {
			if candidate.is_file() {
				fs::remove_file(&candidate)
					.with_context(|| format!("pak: failed to remove: {}", candidate.display()))?;
			}
		}

		vars.insert("native-image".to_string(), exe.display().to_string());
		vars.insert("native_bin".to_string(), bin.display().to_string());

		let mut argv = command::expand_argv(project, template, &vars, &sources)?;
		argv.extend(options.args.iter().cloned());
		command::execute(project, &argv)?;

		let produced = [bin.clone(), bin.with_extension("exe")]
			.into_iter()
			.find(|candidate| candidate.is_file())
			.with_context(|| format!("pak: unable to build: {}", bin.display()))?;

		println!("Packaged '{}' at {}", name, produced.display());
		return Ok(());
	}

	for key in ["archiver", "packager"] {
		if vars.contains_key(key) {
			continue;
		}

		if let Some(tool) = tool(project, desc.as_deref(), key)? {
			vars.insert(key.to_string(), tool);
		}
	}

	vars.insert("pak_input".to_string(), input.display().to_string());
	vars.insert("pak_output".to_string(), output.display().to_string());
	vars.insert("pak_type".to_string(), kind);
	vars.insert("pak_name".to_string(), name.clone());
	vars.insert("pak_main_jar".to_string(), jar.display().to_string());
	vars.insert("pak_main_jar_name".to_string(), jar_name);

	if let Some(template) = build_step {
		let mut argv = command::expand_argv(project, template, &vars, &sources)?;
		argv.extend(options.args.iter().cloned());
		command::execute(project, &argv)?;

		if !jar.is_file() {
			bail!("pak: unable to build: {}", jar.display());
		}
	}

	let mut argv = command::expand_argv(project, template, &vars, &sources)?;
	argv.extend(options.args.iter().cloned());
	command::execute(project, &argv)?;

	println!("Packaged '{}' at {}", name, output.display());
	Ok(())
}

fn pak_output(
	project: &Project,
	pak: Option<&PakDescriptor>,
	override_output: Option<&str>,
) -> Result<PathBuf> {
	let raw = override_output
		.filter(|val| !val.trim().is_empty())
		.or_else(|| project.config().lang.pak_output.as_deref())
		.or_else(|| pak.and_then(|pak| pak.output.as_deref()))
		.filter(|val| !val.trim().is_empty())
		.unwrap_or(DEFAULT_PAK_OUTPUT);

	command::resolve_path(project, raw)
}

fn tool(project: &Project, desc: Option<&LanguageDescriptor>, key: &str) -> Result<Option<String>> {
	if let Some(val) = project
		.config()
		.lang
		.vals
		.get(key)
		.and_then(|val| val.as_str())
	{
		let val = val.trim();

		if !val.is_empty() {
			return Ok(Some(val.to_string()));
		}
	}

	let Some(desc) = desc else {
		return Ok(None);
	};

	if let Some(switchable) = desc
		.switchables
		.iter()
		.find(|switchable| switchable.tools.iter().any(|tool| tool == key))
		&& let Some(installation) = toolchain::resolve_for_project(project, desc, switchable)?
	{
		if let Some(path) = installation.tools.get(key) {
			return Ok(Some(path.display().to_string()));
		}

		let name = desc
			.tools
			.iter()
			.find(|tool| tool.key == key)
			.and_then(|tool| tool.names.first())
			.map(String::as_str)
			.unwrap_or(key);

		bail!(
			"pak: selected {} {} has no '{}' ({})",
			switchable.id,
			installation.home.display(),
			name,
			key
		);
	}

	Ok(desc
		.tools
		.iter()
		.find(|tool| tool.key == key)
		.and_then(|tool| tool.names.first())
		.cloned())
}

fn copy_artifacts(artifacts: &[PathBuf], input: &Path) -> Result<()> {
	for artifact in artifacts {
		let name = artifact.file_name().with_context(|| {
			format!(
				"copy_artifacts: dependency has no name: {}",
				artifact.display()
			)
		})?;
		let target = input.join(name);

		fs::copy(artifact, &target).with_context(|| {
			format!(
				"copy_artifacts: failed to copy: {} -> {}",
				artifact.display(),
				target.display()
			)
		})?;
	}

	Ok(())
}

fn prepare_dir(project: &Project, path: &Path) -> Result<()> {
	let root = normalize(project.root());
	let build = normalize(&project.build());
	let src = normalize(&project.src());
	let tests = normalize(&project.tests());
	let path = normalize(path);

	if path == root || path == build || path == src || path == tests {
		bail!("pak: cannot clean protected directory: {}", path.display());
	}

	if !path.starts_with(&build) {
		bail!("pak: output must be inside build: {}", path.display());
	}

	clean_dir(&path)
}

fn safe_name(name: &str) -> String {
	let mut out = String::new();

	for ch in name.chars() {
		if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
			out.push(ch);
		} else {
			out.push('_');
		}
	}

	if out.is_empty() {
		"app".to_string()
	} else {
		out
	}
}
