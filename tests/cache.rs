use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, id as process_id};
use std::sync::{Arc, Mutex};

use jpak::deps::cache::Cache;
use jpak::deps::coordinate::Coordinate;
use jpak::deps::lockfile::{LockedPackage, Lockfile};
use jpak::deps::resolver::Resolver;
use jpak::project::Project;

fn temp_root(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("jpak-cache-test-{}-{name}", process_id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(&root).unwrap();
	root
}

#[test]
fn sha256_matches_known_vectors() {
	let root = temp_root("sha256");

	let small = root.join("small.bin");
	fs::write(&small, b"hello jpak").unwrap();
	assert_eq!(
		Cache::sha256(&small).unwrap(),
		"0614daa6dcc69c675ac3aa76cc3ad87048c63238f41eeeb55218af0a5115c07e"
	);

	let large = root.join("large.bin");
	let bytes: Vec<u8> = (0..200_000).map(|i| ((i * 7) % 251) as u8).collect();
	fs::write(&large, &bytes).unwrap();
	assert_eq!(
		Cache::sha256(&large).unwrap(),
		"ff41b7e9cc397e9de1484b9ba8bd73b47c1bdfbc363d738bde401789cca5ef56"
	);

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn evict_removes_file_and_tolerates_missing() {
	let root = temp_root("evict");
	let cache = Cache::at(&root);
	let file = root.join("artifact.jar");
	fs::write(&file, b"data").unwrap();

	cache.evict(&file).unwrap();
	assert!(!file.exists());
	cache.evict(&file).unwrap();

	let _ = fs::remove_dir_all(&root);
}

fn serve_flaky_repo() -> (String, Arc<Mutex<BTreeMap<String, usize>>>) {
	let listener = TcpListener::bind("127.0.0.1:0").unwrap();
	let port = listener.local_addr().unwrap().port();
	let counts = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
	let thread_counts = Arc::clone(&counts);

	std::thread::spawn(move || {
		for stream in listener.incoming() {
			let Ok(mut stream) = stream else { continue };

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
			let count = {
				let mut counts = thread_counts.lock().unwrap();
				let count = counts.entry(path.clone()).or_insert(0);
				*count += 1;
				*count
			};

			let (status, body) = if path.ends_with(".jar") && count == 1 {
				("503 Service Unavailable", "try later".to_string())
			} else if path.ends_with(".jar.sha1") {
				(
					"200 OK",
					"04e2ebe8b7b182c63c2834f4984aae2901150df1  demo-art-1.0.jar\n".to_string(),
				)
			} else if path.ends_with(".jar") {
				("200 OK", "jar-bytes".to_string())
			} else {
				("404 Not Found", "missing".to_string())
			};

			let response = format!(
				"HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
				body.len()
			);
			let _ = stream.write_all(response.as_bytes());
			let _ = stream.flush();
		}
	});

	(format!("http://127.0.0.1:{port}"), counts)
}

#[test]
fn ensure_retries_transient_status_and_streams_to_cache() {
	let root = temp_root("ensure-retry");
	let cache = Cache::at(&root);
	let (repo, counts) = serve_flaky_repo();
	let coord = Coordinate::parse("com.example:demo-art:1.0").unwrap();

	let path = cache.ensure(&coord, "jar", &repo).unwrap();

	assert_eq!(fs::read(&path).unwrap(), b"jar-bytes");

	let counts = counts.lock().unwrap();
	let jar_requests = counts
		.iter()
		.filter(|(path, _)| path.ends_with(".jar"))
		.map(|(_, count)| *count)
		.sum::<usize>();
	assert_eq!(
		jar_requests, 2,
		"first jar request 503s and must be retried"
	);

	let parent = path.parent().unwrap();
	for entry in fs::read_dir(parent).unwrap() {
		let entry = entry.unwrap();
		assert!(
			!entry.file_name().to_string_lossy().contains("download-"),
			"leftover temp file: {:?}",
			entry.file_name()
		);
	}

	let _ = fs::remove_dir_all(&root);
}

#[test]
fn restore_evicts_corrupt_entry_and_attempts_refetch() {
	let base = temp_root("restore-evict");
	let project_root = base.join("project");
	let cache_root = base.join("cache");
	fs::create_dir_all(&project_root).unwrap();

	fs::write(
		project_root.join("project.toml"),
		"[project]\nname = \"demo\"\nlang = \"java\"\n\n\
		 [repos]\ncentral = \"http://127.0.0.1:1/maven2\"\n",
	)
	.unwrap();

	let artifact_dir = cache_root.join("maven2/com/example/demo-art/1.0");
	fs::create_dir_all(&artifact_dir).unwrap();
	fs::write(
		artifact_dir.join("demo-art-1.0.pom"),
		"<project><artifactId>demo-art</artifactId><version>1.0</version></project>",
	)
	.unwrap();
	let jar_path = artifact_dir.join("demo-art-1.0.jar");
	fs::write(&jar_path, b"corrupt").unwrap();

	let lockfile = Lockfile {
		version: 1,
		pkgs: vec![LockedPackage {
			name: "com.example:demo-art".to_string(),
			version: "1.0".to_string(),
			src: Some("central".to_string()),
			checksum: Some(
				"770e607624d689265ca6c44884d0807d9b054d23c473c106c72be9de08b7376c".to_string(),
			),
			deps: Vec::new(),
		}],
	};

	unsafe {
		std::env::set_var("JPAK_CACHE", &cache_root);
	}

	let project = Project::load(&project_root).unwrap();
	let mut resolver = Resolver::new(&project).unwrap();
	let error = resolver.restore(&lockfile).expect_err("restore must fail");

	unsafe {
		std::env::remove_var("JPAK_CACHE");
	}

	let message = format!("{error:#}");
	assert!(message.contains("failed to fetch"), "{message}");
	assert!(!jar_path.exists(), "corrupt entry must be evicted");

	let _ = fs::remove_dir_all(&base);
}

#[test]
fn cache_command_reports_and_cleans() {
	let root = temp_root("command");
	let cache_root = root.join("jpak-cache");
	fs::create_dir_all(cache_root.join("maven2/com/example/a/1.0")).unwrap();
	fs::write(
		cache_root.join("maven2/com/example/a/1.0/a-1.0.jar"),
		vec![0u8; 100],
	)
	.unwrap();
	fs::write(
		cache_root.join("maven2/com/example/a/1.0/a-1.0.pom"),
		vec![0u8; 23],
	)
	.unwrap();

	let run_cache = |clean: bool| {
		let mut command = Command::new(env!("CARGO_BIN_EXE_jpak"));
		command.arg("cache").env("JPAK_CACHE", &cache_root);
		if clean {
			command.arg("--clean");
		}
		let output = command.output().unwrap();
		assert!(
			output.status.success(),
			"{}",
			String::from_utf8_lossy(&output.stderr)
		);
		String::from_utf8_lossy(&output.stdout).into_owned()
	};

	let info = run_cache(false);
	assert!(info.contains("2 files"), "{info}");
	assert!(info.contains("123 B"), "{info}");
	assert!(info.contains(&cache_root.display().to_string()), "{info}");

	let cleaned = run_cache(true);
	assert!(cleaned.contains("Removed cache"), "{cleaned}");
	assert!(!cache_root.exists());

	let again = run_cache(true);
	assert!(again.contains("already empty"), "{again}");

	let _ = fs::remove_dir_all(&root);
}
