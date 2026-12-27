use std::fs;
use std::path::PathBuf;
use std::process::{Command, id as process_id};

use clap::Parser;
use jpak::cli::{Cli, Command as CliCommand};

fn parse(args: &[&str]) -> Cli {
	Cli::try_parse_from(args).unwrap()
}

#[test]
fn init_defaults_to_current_directory() {
	let cli = parse(&["jpak", "init"]);

	match cli.command {
		CliCommand::Init { loc, lang, force } => {
			assert_eq!(loc, PathBuf::from("."));
			assert!(lang.is_none());
			assert!(!force);
		}
		other => panic!("expected init, got {other:?}"),
	}
}

#[test]
fn global_project_and_verbose_flags_parse() {
	let cli = parse(&["jpak", "-C", "some/dir", "-v", "-v", "build"]);
	assert_eq!(cli.project, Some(PathBuf::from("some/dir")));
	assert_eq!(cli.verbose, 2);

	let cli = parse(&["jpak", "build", "-C", "some/dir"]);
	assert_eq!(cli.project, Some(PathBuf::from("some/dir")));
	assert_eq!(cli.verbose, 0);
}

#[test]
fn pak_flags_parse() {
	let cli = parse(&[
		"jpak",
		"pak",
		"--type",
		"native-image",
		"--name",
		"Foo",
		"--output",
		"{build}/out",
	]);

	match cli.command {
		CliCommand::Pak {
			kind,
			name,
			output,
			args,
		} => {
			assert_eq!(kind.as_deref(), Some("native-image"));
			assert_eq!(name.as_deref(), Some("Foo"));
			assert_eq!(output.as_deref(), Some("{build}/out"));
			assert!(args.is_empty());
		}
		other => panic!("expected pak, got {other:?}"),
	}
}

#[test]
fn pak_args_after_dashes_parse() {
	let cli = parse(&["jpak", "pak", "--type", "app-image", "--", "--sign", "-v"]);

	match cli.command {
		CliCommand::Pak { args, .. } => {
			assert_eq!(args, ["--sign", "-v"]);
		}
		other => panic!("expected pak, got {other:?}"),
	}
}

#[test]
fn build_args_after_dashes_parse() {
	let cli = parse(&["jpak", "build", "--", "-Xcustom", "--flag=value"]);

	match cli.command {
		CliCommand::Build { args } => {
			assert_eq!(args, ["-Xcustom", "--flag=value"]);
		}
		other => panic!("expected build, got {other:?}"),
	}

	let cli = parse(&["jpak", "build"]);

	match cli.command {
		CliCommand::Build { args } => {
			assert!(args.is_empty());
		}
		other => panic!("expected build, got {other:?}"),
	}
}

#[test]
fn switch_attribute_is_optional() {
	let cli = parse(&["jpak", "switch"]);
	match cli.command {
		CliCommand::Switch { attribute, value } => {
			assert!(attribute.is_none());
			assert!(value.is_none());
		}
		other => panic!("expected switch, got {other:?}"),
	}

	let cli = parse(&["jpak", "switch", "jdk", "21"]);
	match cli.command {
		CliCommand::Switch { attribute, value } => {
			assert_eq!(attribute.as_deref(), Some("jdk"));
			assert_eq!(value.as_deref(), Some("21"));
		}
		other => panic!("expected switch, got {other:?}"),
	}
}

#[test]
fn update_defaults_to_all_deps_and_self() {
	let cli = parse(&["jpak", "update"]);

	match cli.command {
		CliCommand::Update {
			targets,
			yes,
			check,
			no_self,
			no_deps,
		} => {
			assert!(targets.is_empty());
			assert!(!yes);
			assert!(!check);
			assert!(!no_self);
			assert!(!no_deps);
		}
		other => panic!("expected update, got {other:?}"),
	}
}

#[test]
fn update_accepts_multiple_targets_and_flags() {
	let cli = parse(&[
		"jpak",
		"update",
		"com.example:a",
		"org.example:b",
		"-y",
		"--check",
		"--no-self",
	]);

	match cli.command {
		CliCommand::Update {
			targets,
			yes,
			check,
			no_self,
			no_deps,
		} => {
			assert_eq!(targets, ["com.example:a", "org.example:b"]);
			assert!(yes);
			assert!(check);
			assert!(no_self);
			assert!(!no_deps);
		}
		other => panic!("expected update, got {other:?}"),
	}
}

#[test]
fn update_rejects_no_self_with_no_deps() {
	let result = Cli::try_parse_from(["jpak", "update", "--no-self", "--no-deps"]);

	assert!(result.is_err());
}

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-cli-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

#[test]
fn binary_init_without_path_uses_current_directory() {
	let root = temp_root("init-default");
	let project_root = root.join("myapp");
	fs::create_dir_all(&project_root).unwrap();

	let output = Command::new(env!("CARGO_BIN_EXE_jpak"))
		.arg("init")
		.current_dir(&project_root)
		.output()
		.unwrap();

	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);

	let toml = fs::read_to_string(project_root.join("project.toml")).unwrap();
	assert!(toml.contains("name = \"myapp\""), "{toml}");
	assert!(toml.contains("lang = \"custom\""), "{toml}");

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn binary_rm_warns_on_version_mismatch_but_removes() {
	let root = temp_root("rm-warning");
	let project_root = root.join("project");
	let cache_root = root.join("cache");
	fs::create_dir_all(&project_root).unwrap();

	let artifact_dir = cache_root.join("maven2/com/example/a/1.0");
	fs::create_dir_all(&artifact_dir).unwrap();
	fs::write(
		artifact_dir.join("a-1.0.pom"),
		"<project><groupId>com.example</groupId><artifactId>a</artifactId><version>1.0</version></project>",
	)
	.unwrap();
	fs::write(artifact_dir.join("a-1.0.jar"), b"jar").unwrap();

	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[deps]\n\"com.example:a\" = \"1.0\"\n",
	)
	.unwrap();

	let output = Command::new(env!("CARGO_BIN_EXE_jpak"))
		.args(["rm", "com.example:a:2.0"])
		.current_dir(&project_root)
		.env("JPAK_CACHE", &cache_root)
		.output()
		.unwrap();

	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	let stderr = String::from_utf8_lossy(&output.stderr);
	assert!(stderr.contains("rm: warning"), "{stderr}");
	assert!(stderr.contains("requested version 2.0"), "{stderr}");
	assert!(stderr.contains("com.example:a 1.0"), "{stderr}");

	let toml = fs::read_to_string(project_root.join("project.toml")).unwrap();
	assert!(!toml.contains("com.example:a"), "{toml}");

	let _ = fs::remove_dir_all(&root);
}
