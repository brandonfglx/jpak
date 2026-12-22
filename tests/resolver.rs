use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, id as process_id};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jpak::deps::lockfile::Lockfile;
use jpak::deps::resolver::Resolver;
use jpak::project::Project;

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-resolver-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

fn seed(cache_root: &Path, group: &str, artifact: &str, version: &str, pom: &str) {
	let dir = cache_root
		.join("maven2")
		.join(group.replace('.', "/"))
		.join(artifact)
		.join(version);
	fs::create_dir_all(&dir).unwrap();
	fs::write(dir.join(format!("{artifact}-{version}.pom")), pom).unwrap();
	fs::write(
		dir.join(format!("{artifact}-{version}.jar")),
		format!("jar:{group}:{artifact}:{version}"),
	)
	.unwrap();
}

fn pom(group: &str, artifact: &str, version: &str, extra: &str) -> String {
	format!(
		"<project><groupId>{group}</groupId><artifactId>{artifact}</artifactId><version>{version}</version>{extra}</project>"
	)
}

fn dependency(group: &str, artifact: &str, version: &str) -> String {
	format!(
		"<dependency><groupId>{group}</groupId><artifactId>{artifact}</artifactId><version>{version}</version></dependency>"
	)
}

fn dependency_no_version(group: &str, artifact: &str) -> String {
	format!(
		"<dependency><groupId>{group}</groupId><artifactId>{artifact}</artifactId></dependency>"
	)
}

#[test]
fn parent_and_bom_managed_versions_resolve_from_cache() {
	let base = temp_root("parent-bom");
	let project_root = base.join("project");
	let cache_root = base.join("cache");
	fs::create_dir_all(&project_root).unwrap();
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"custom\"\n\n\
		 [repos]\ncentral = \"http://127.0.0.1:1/maven2\"\n",
	)
	.unwrap();

	seed(
		&cache_root,
		"com.example",
		"parent",
		"1.0",
		&pom(
			"com.example",
			"parent",
			"1.0",
			&format!(
				"<packaging>pom</packaging><dependencyManagement><dependencies>{}</dependencies></dependencyManagement>",
				dependency("com.example", "shared", "1.0")
			),
		),
	);
	seed(
		&cache_root,
		"com.example",
		"bom",
		"1.0",
		&pom(
			"com.example",
			"bom",
			"1.0",
			&format!(
				"<packaging>pom</packaging><dependencyManagement><dependencies>{}</dependencies></dependencyManagement>",
				dependency("com.example", "other", "1.5")
			),
		),
	);
	seed(
		&cache_root,
		"com.example",
		"a",
		"1.0",
		&pom(
			"com.example",
			"a",
			"1.0",
			&format!(
				"<parent><groupId>com.example</groupId><artifactId>parent</artifactId><version>1.0</version></parent>\
				 <dependencyManagement><dependencies><dependency><groupId>com.example</groupId><artifactId>bom</artifactId><version>1.0</version><scope>import</scope><type>pom</type></dependency></dependencies></dependencyManagement>\
				 <dependencies>{}{}</dependencies>",
				dependency_no_version("com.example", "shared"),
				dependency_no_version("com.example", "other")
			),
		),
	);
	seed(
		&cache_root,
		"com.example",
		"shared",
		"1.0",
		&pom("com.example", "shared", "1.0", ""),
	);
	seed(
		&cache_root,
		"com.example",
		"other",
		"1.5",
		&pom("com.example", "other", "1.5", ""),
	);

	let project = Project::load(&project_root).unwrap();

	unsafe {
		std::env::set_var("JPAK_CACHE", &cache_root);
	}
	let mut resolver = Resolver::new(&project).unwrap();
	unsafe {
		std::env::remove_var("JPAK_CACHE");
	}

	let direct = BTreeMap::from([("com.example:a".to_string(), "1.0".to_string())]);
	let resolution = resolver.resolve(&direct).unwrap();

	let names: Vec<String> = resolution
		.artifacts
		.iter()
		.filter_map(|path| path.file_name())
		.map(|name| name.to_string_lossy().into_owned())
		.collect();
	assert!(names.contains(&"shared-1.0.jar".to_string()), "{names:?}");
	assert!(names.contains(&"other-1.5.jar".to_string()), "{names:?}");

	let lockfile = &resolution.lockfile;
	let shared = lockfile
		.pkgs
		.iter()
		.find(|pkg| pkg.name == "com.example:shared")
		.unwrap();
	assert_eq!(shared.version, "1.0");
	let other = lockfile
		.pkgs
		.iter()
		.find(|pkg| pkg.name == "com.example:other")
		.unwrap();
	assert_eq!(other.version, "1.5");

	let _ = fs::remove_dir_all(&base);
}

#[test]
fn conflicting_transitive_version_warns_and_keeps_first_resolved() {
	let base = temp_root("conflict");
	let project_root = base.join("project");
	let cache_root = base.join("cache");
	fs::create_dir_all(project_root.join("src")).unwrap();
	fs::write(
		project_root.join("src/Main.java"),
		"public class Main { public static void main(String[] args) {} }\n",
	)
	.unwrap();
	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"java\"\n\n\
		 [deps]\n\"com.example:a\" = \"1.0\"\n\"com.example:b\" = \"1.0\"\n",
	)
	.unwrap();

	for (artifact, shared_version) in [("a", "1.0"), ("b", "2.0")] {
		seed(
			&cache_root,
			"com.example",
			artifact,
			"1.0",
			&pom(
				"com.example",
				artifact,
				"1.0",
				&format!(
					"<dependencies>{}</dependencies>",
					dependency("com.example", "shared", shared_version)
				),
			),
		);
	}
	for version in ["1.0", "2.0"] {
		seed(
			&cache_root,
			"com.example",
			"shared",
			version,
			&pom("com.example", "shared", version, ""),
		);
	}

	let output = Command::new(env!("CARGO_BIN_EXE_jpak"))
		.arg("build")
		.current_dir(&project_root)
		.env("JPAK_CACHE", &cache_root)
		.output()
		.unwrap();
	let stderr = String::from_utf8_lossy(&output.stderr);

	assert!(
		stderr.contains("conflicting version for com.example:shared"),
		"{stderr}"
	);
	assert!(stderr.contains("requested 2.0"), "{stderr}");
	assert!(stderr.contains("using 1.0"), "{stderr}");

	let lockfile = Lockfile::load(&project_root.join("project.lock")).unwrap();
	let shared = lockfile
		.pkgs
		.iter()
		.find(|pkg| pkg.name == "com.example:shared")
		.expect("shared must be locked");
	assert_eq!(shared.version, "1.0");
	assert!(
		lockfile.pkgs.iter().all(|pkg| pkg.version != "2.0"),
		"losing version must not be locked: {:?}",
		lockfile.pkgs
	);

	let _ = fs::remove_dir_all(&base);
}

fn serve_slow_jars() -> (String, Arc<Mutex<usize>>) {
	let listener = TcpListener::bind("127.0.0.1:0").unwrap();
	let port = listener.local_addr().unwrap().port();
	let max_concurrent = Arc::new(Mutex::new(0usize));
	let current = Arc::new(Mutex::new(0usize));

	std::thread::spawn({
		let max_concurrent = Arc::clone(&max_concurrent);
		let current = Arc::clone(&current);

		move || {
			for stream in listener.incoming() {
				let Ok(mut stream) = stream else { continue };
				let max_concurrent = Arc::clone(&max_concurrent);
				let current = Arc::clone(&current);

				std::thread::spawn(move || {
					let mut request = Vec::new();
					let mut buffer = [0u8; 1024];
					loop {
						match stream.read(&mut buffer) {
							Ok(0) | Err(_) => break,
							Ok(read) => {
								request.extend_from_slice(&buffer[..read]);
								if request.windows(4).any(|window| window == b"\r\n\r\n") {
									break;
								}
							}
						}
					}

					let text = String::from_utf8_lossy(&request);
					let path = text
						.split_whitespace()
						.nth(1)
						.unwrap_or_default()
						.to_string();
					let segments: Vec<&str> =
						path.split('/').filter(|part| !part.is_empty()).collect();

					let (status, body) = if path.ends_with(".jar") {
						{
							let mut current = current.lock().unwrap();
							*current += 1;
							let mut max = max_concurrent.lock().unwrap();
							*max = (*max).max(*current);
						}
						std::thread::sleep(Duration::from_millis(250));
						*current.lock().unwrap() -= 1;

						("200 OK", "jar".to_string())
					} else if path.ends_with(".pom") && segments.len() >= 4 {
						let artifact = segments[segments.len() - 3];
						let version = segments[segments.len() - 2];
						(
							"200 OK",
							format!(
								"<project><groupId>com.example</groupId><artifactId>{artifact}</artifactId><version>{version}</version></project>"
							),
						)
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
		}
	});

	(format!("http://127.0.0.1:{port}"), max_concurrent)
}

#[test]
fn resolve_downloads_artifacts_concurrently() {
	let base = temp_root("parallel-downloads");
	let project_root = base.join("project");
	let cache_root = base.join("cache");
	fs::create_dir_all(&project_root).unwrap();

	let (repo, max_concurrent) = serve_slow_jars();
	fs::write(
		project_root.join("project.toml"),
		format!("[project]\nname = \"demo\"\nlang = \"custom\"\n\n[repos]\ncentral = \"{repo}\"\n"),
	)
	.unwrap();

	let project = Project::load(&project_root).unwrap();

	unsafe {
		std::env::set_var("JPAK_CACHE", &cache_root);
	}
	let mut resolver = Resolver::new(&project).unwrap();
	unsafe {
		std::env::remove_var("JPAK_CACHE");
	}

	let direct: BTreeMap<String, String> = (0..6)
		.map(|index| (format!("com.example:leaf{index}"), "1.0".to_string()))
		.collect();
	let resolution = resolver.resolve(&direct).unwrap();

	assert_eq!(resolution.artifacts.len(), 6);
	assert_eq!(resolution.lockfile.pkgs.len(), 6);
	assert!(
		resolution
			.lockfile
			.pkgs
			.iter()
			.all(|pkg| pkg.checksum.is_some())
	);

	let parallelism = std::thread::available_parallelism()
		.map(|count| count.get())
		.unwrap_or(1);
	if parallelism > 1 {
		assert!(
			*max_concurrent.lock().unwrap() >= 2,
			"jar downloads must overlap, max concurrent = {}",
			max_concurrent.lock().unwrap()
		);
	}

	let _ = fs::remove_dir_all(&base);
}
