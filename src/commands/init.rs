pub mod render;

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::commands::sync_artifacts;
use crate::deps::resolver::Resolver;
use crate::ide;
use crate::lang::descriptor;
use crate::lang::descriptor::LanguageDescriptor;
use crate::lang::detect::{self, Detection};
use crate::project::PROJECT_CONFIG;
use crate::project::Project;
use crate::utils::fs::relative;

pub fn run(loc: &Path, lang: Option<String>, force: bool) -> Result<()> {
	let root = std::path::absolute(loc)
		.with_context(|| format!("init: failed to resolve: {}", loc.display()))?;

	if root.is_file() {
		bail!("init: target is a file: {}", root.display());
	}

	let config = root.join(PROJECT_CONFIG);

	if config.exists() && !force {
		bail!("init: already exists: {}", config.display());
	}

	let name = project_name(&root)
		.with_context(|| format!("init: invalid project name: {}", root.display()))?;

	let desc = match lang.as_deref() {
		Some(lang) => match descriptor::find(lang)? {
			Some(desc) => Some(desc),
			None if lang.eq_ignore_ascii_case("custom") => None,
			None => bail!(
				"init: unknown language '{}' (available: {}; use 'custom' for a generic project)",
				lang,
				available_languages()?
			),
		},
		None => None,
	};

	fs::create_dir_all(&root)
		.with_context(|| format!("init: failed to create: {}", root.display()))?;

	let src = desc
		.as_ref()
		.and_then(|desc| desc.defaults.src.as_deref())
		.unwrap_or("src");
	let tests = desc
		.as_ref()
		.and_then(|desc| desc.defaults.tests.as_deref())
		.unwrap_or("tests");

	fs::create_dir_all(root.join(src))
		.with_context(|| format!("init: failed to create: {}", root.join(src).display()))?;
	fs::create_dir_all(root.join(tests))
		.with_context(|| format!("init: failed to create: {}", root.join(tests).display()))?;

	let detects = match &desc {
		Some(desc) => detect::detect_all(desc)?,
		None => Vec::new(),
	};

	let contents = match &desc {
		Some(desc) => render::descriptor_config(&name, desc, &detects)?,
		None => render::empty_config(
			&name,
			render::DEFAULT_VERSION,
			lang.as_deref().unwrap_or("custom"),
		)?,
	};

	let gitignore_checked = render::ensure_gitignore(&root)?;

	let mut written = match &desc {
		Some(desc) => render::write_templates(&root, desc)?,
		None => render::WriteReport::default(),
	};

	render::write_config(&root, &contents)?;

	let mut ide_skipped = false;

	if desc.as_ref().is_some_and(|desc| desc.ide.is_some()) {
		match Project::load(root.clone()).and_then(|project| {
			let artifacts = match Resolver::new(&project)
				.and_then(|mut resolver| sync_artifacts(&project, &[], &mut resolver))
			{
				Ok(artifacts) => artifacts,
				Err(error) => {
					eprintln!("init: warning: failed to resolve test dependencies: {error:#}");
					Vec::new()
				}
			};

			ide::sync(&project, &artifacts, false, ide::Conflict::Skip)
		}) {
			Ok(report) if report.skipped => {
				ide_skipped = true;
			}
			Ok(report) => {
				written.created.extend(report.files);
				written.created.push(report.lib_dir);
			}
			Err(error) => eprintln!("init: warning: failed to link with IDE: {error:#}"),
		}
	}

	print_summary(
		&root,
		&name,
		lang.as_deref(),
		desc.as_deref(),
		&detects,
		&written,
		gitignore_checked,
	);

	if ide_skipped {
		println!(
			"\nWarning: IDE support may not function because .project or .classpath already exists and are not managed by jpak"
		);
		println!("\tTip: Run `jpak sync --force` to overwrite .project and .classpath");
	}

	Ok(())
}

fn available_languages() -> Result<String> {
	Ok(descriptor::embedded()?
		.iter()
		.map(|desc| desc.id.as_str())
		.collect::<Vec<_>>()
		.join(", "))
}

fn project_name(root: &Path) -> Option<String> {
	root.file_name()
		.and_then(|name| name.to_str())
		.filter(|name| !name.is_empty())
		.map(|name| name.to_string())
}

fn print_summary(
	root: &Path,
	name: &str,
	lang: Option<&str>,
	desc: Option<&LanguageDescriptor>,
	detects: &[Detection],
	written: &render::WriteReport,
	gitignore_created: bool,
) {
	println!("Created project '{name}' at {}", root.display());
	println!("\t{}", relative(root, &root.join(PROJECT_CONFIG)).display());

	if gitignore_created {
		println!("\t{}", relative(root, &root.join(".gitignore")).display());
	} else {
		println!("\t.gitignore (unchanged)");
	}

	for path in &written.created {
		println!("\t{}", relative(root, path).display());
	}

	for path in &written.skipped {
		println!("\t{} (skipped)", relative(root, path).display());
	}

	match desc {
		Some(desc) => {
			println!("Detected {} toolchain:", desc.display_name);

			if detects.is_empty() {
				println!("\t(none)");
			}

			for detect in detects {
				match &detect.version {
					Some(ver) => println!("\t{:<10} {:<28} ({})", detect.key, detect.invoc, ver),
					None => println!("\t{:<10} {}", detect.key, detect.invoc),
				}

				if detect.path.is_none() && detect.required {
					println!(
						"\t\tWARNING: '{}' was not found - set in project.toml",
						detect.key
					);
				}
			}
		}
		None => {
			match lang {
				Some(lang) => {
					println!(
						"\nNo language defined for '{}' - creating a generic project instead...",
						lang
					);
				}
				None => println!("\nNo language selected - creating a generic project instead..."),
			}

			println!("Edit language configurations in project.toml to describe your toolchain.");
		}
	}

	println!("\nNext:");
	println!("\tcd {}", root.display());
	println!("\tjpak run");
}
