use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, id as process_id};

use jpak::config::manifest::Config;
use jpak::deps::lockfile::Lockfile;

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-update-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn pom(group: &str, artifact: &str, version: &str) -> String {
	format!(
		"<project><groupId>{group}</groupId><artifactId>{artifact}</artifactId><version>{version}</version></project>"
	)
}

fn seed(cache_root: &Path, artifact: &str, version: &str) {
	let dir = cache_root
		.join("maven2/com/example")
		.join(artifact)
		.join(version);
	fs::create_dir_all(&dir).unwrap();
	fs::write(
		dir.join(format!("{artifact}-{version}.pom")),
		pom("com.example", artifact, version),
	)
	.unwrap();
	fs::write(
		dir.join(format!("{artifact}-{version}.jar")),
		format!("jar:com.example:{artifact}:{version}"),
	)
	.unwrap();
}

fn serve_repo(latest: BTreeMap<String, String>) -> String {
	let listener = TcpListener::bind("127.0.0.1:0").unwrap();
	let port = listener.local_addr().unwrap().port();

	std::thread::spawn(move || {
		for stream in listener.incoming() {
			let Ok(mut stream) = stream else { continue };
			let latest = latest.clone();

			std::thread::spawn(move || {
				let mut buffer = [0u8; 8192];
				let Ok(read) = stream.read(&mut buffer) else {
					return;
				};
				let text = String::from_utf8_lossy(&buffer[..read]);
				let path = text
					.split_whitespace()
					.nth(1)
					.unwrap_or_default()
					.to_string();
				let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();

				let (status, body) = if path.ends_with("maven-metadata.xml") {
					let artifact = segments[segments.len() - 2];
					let version = latest.get(artifact).map_or("2.0", String::as_str);
					(
						"200 OK",
						format!(
							"<metadata><groupId>com.example</groupId><artifactId>{artifact}</artifactId><versioning><latest>{version}</latest><release>{version}</release><versions><version>1.0</version><version>{version}</version></versions></versioning></metadata>"
						),
					)
				} else if path.ends_with(".pom") && segments.len() >= 3 {
					let artifact = segments[segments.len() - 3];
					let version = segments[segments.len() - 2];
					("200 OK", pom("com.example", artifact, version))
				} else if path.ends_with(".jar") && segments.len() >= 3 {
					let artifact = segments[segments.len() - 3];
					let version = segments[segments.len() - 2];
					("200 OK", format!("jar:com.example:{artifact}:{version}"))
				} else {
					("404 Not Found", "missing".to_string())
				};

				let response = format!(
					"HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
					body.len()
				);
				let _ = stream.write_all(response.as_bytes());
				let _ = stream.flush();
			});
		}
	});

	format!("http://127.0.0.1:{port}/maven2")
}

fn write_project(root: &Path, repo: &str, deps: &[(&str, &str)]) -> PathBuf {
	fs::create_dir_all(root).unwrap();
	let mut text = format!(
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n[repos]\ncentral = \"{repo}\"\n\n[deps]\n"
	);

	for (key, version) in deps {
		text.push_str(&format!("\"{key}\" = \"{version}\"\n"));
	}

	let path = root.join("project.toml");
	fs::write(&path, text).unwrap();
	path
}

fn project_with_deps(name: &str) -> (PathBuf, PathBuf) {
	let base = temp_root(name);
	let project_root = base.join("project");
	let cache_root = base.join("cache");
	let latest = BTreeMap::from([
		("a".to_string(), "2.0".to_string()),
		("b".to_string(), "2.0".to_string()),
	]);
	let repo = serve_repo(latest);

	write_project(
		&project_root,
		&repo,
		&[("com.example:a", "1.0"), ("com.example:b", "1.0")],
	);
	seed(&cache_root, "a", "1.0");
	seed(&cache_root, "b", "1.0");

	(project_root, cache_root)
}

fn run_update(project_root: &Path, cache_root: &Path, args: &[&str]) -> Output {
	Command::new(env!("CARGO_BIN_EXE_jpak"))
		.args(args)
		.current_dir(project_root)
		.env("JPAK_CACHE", cache_root)
		.output()
		.unwrap()
}

fn stdout(output: &Output) -> String {
	String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
	String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn update_no_self_updates_all_deps() {
	let (project_root, cache_root) = project_with_deps("all");

	let output = run_update(&project_root, &cache_root, &["update", "--no-self"]);

	assert!(output.status.success(), "{}", stderr(&output));
	assert!(
		stdout(&output).contains("Updated com.example:a 1.0 -> 2.0"),
		"{}",
		stdout(&output)
	);
	assert!(
		stdout(&output).contains("Updated com.example:b 1.0 -> 2.0"),
		"{}",
		stdout(&output)
	);

	let config = Config::load(&project_root.join("project.toml")).unwrap();
	assert_eq!(config.deps["com.example:a"], "2.0");
	assert_eq!(config.deps["com.example:b"], "2.0");

	let lockfile = Lockfile::load(&project_root.join("project.lock")).unwrap();
	for artifact in ["a", "b"] {
		let pkg = lockfile
			.pkgs
			.iter()
			.find(|pkg| pkg.name == format!("com.example:{artifact}"))
			.expect("updated dep must be locked");
		assert_eq!(pkg.version, "2.0");
	}

	let _ = fs::remove_dir_all(project_root.parent().unwrap());
}

#[test]
fn update_no_self_with_target_updates_only_that_dep() {
	let (project_root, cache_root) = project_with_deps("target");

	let output = run_update(
		&project_root,
		&cache_root,
		&["update", "com.example:a", "--no-self"],
	);

	assert!(output.status.success(), "{}", stderr(&output));
	assert!(
		stdout(&output).contains("Updated com.example:a 1.0 -> 2.0"),
		"{}",
		stdout(&output)
	);
	assert!(!stdout(&output).contains("Updated com.example:b"));

	let config = Config::load(&project_root.join("project.toml")).unwrap();
	assert_eq!(config.deps["com.example:a"], "2.0");
	assert_eq!(config.deps["com.example:b"], "1.0");

	let _ = fs::remove_dir_all(project_root.parent().unwrap());
}

#[test]
fn update_check_reports_without_writing() {
	let (project_root, cache_root) = project_with_deps("check");

	let output = run_update(
		&project_root,
		&cache_root,
		&["update", "--check", "--no-self"],
	);

	assert!(output.status.success(), "{}", stderr(&output));
	assert!(
		stdout(&output).contains("Update available: com.example:a 1.0 -> 2.0"),
		"{}",
		stdout(&output)
	);
	assert!(
		stdout(&output).contains("Update available: com.example:b 1.0 -> 2.0"),
		"{}",
		stdout(&output)
	);

	let config = Config::load(&project_root.join("project.toml")).unwrap();
	assert_eq!(config.deps["com.example:a"], "1.0");
	assert_eq!(config.deps["com.example:b"], "1.0");
	assert!(!project_root.join("project.lock").exists());

	let _ = fs::remove_dir_all(project_root.parent().unwrap());
}

#[test]
fn update_no_self_outside_project_skips_deps() {
	let base = temp_root("outside");
	let empty = base.join("empty");
	fs::create_dir_all(&empty).unwrap();

	let output = run_update(&empty, &base.join("cache"), &["update", "--no-self"]);

	assert!(output.status.success(), "{}", stderr(&output));
	assert!(
		stdout(&output).contains("skipping dependency update"),
		"{}",
		stdout(&output)
	);

	let _ = fs::remove_dir_all(&base);
}

#[test]
fn update_unknown_target_fails_without_changes() {
	let (project_root, cache_root) = project_with_deps("unknown");
	let before = fs::read_to_string(project_root.join("project.toml")).unwrap();

	let output = run_update(
		&project_root,
		&cache_root,
		&["update", "com.example:missing", "--no-self"],
	);

	assert!(!output.status.success());
	assert!(
		stderr(&output).contains("not dependencies of this project"),
		"{}",
		stderr(&output)
	);
	assert_eq!(
		fs::read_to_string(project_root.join("project.toml")).unwrap(),
		before
	);
	assert!(!project_root.join("project.lock").exists());

	let _ = fs::remove_dir_all(project_root.parent().unwrap());
}
