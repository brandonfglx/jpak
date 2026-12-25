use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};

use crate::deps::cache::Cache;
use crate::deps::coordinate::Coordinate;
use crate::deps::lockfile::{LockedPackage, Lockfile, VERSION_DEFAULT};
use crate::deps::maven::metadata;
use crate::deps::maven::pom::{Dependency, Exclusion, Pom, interpolate, resolve_properties};
use crate::project::Project;
use crate::utils::os::join_paths;

#[derive(Debug, Clone)]
struct Repository {
	name: String,
	url: String,
}

#[derive(Debug, Clone)]
struct EffectivePom {
	group_id: String,
	version: String,
	pkg: String,
	properties: BTreeMap<String, String>,
	dep_management: BTreeMap<String, ManagedDependency>,
	deps: Vec<Dependency>,
}

#[derive(Debug, Clone, Default)]
struct ManagedDependency {
	version: Option<String>,
	scope: Option<String>,
	dep_type: Option<String>,
	classifier: Option<String>,
	exclusions: Vec<Exclusion>,
}

#[derive(Debug, Clone)]
struct Request {
	coord: Coordinate,
	exclusions: Vec<Exclusion>,
}

#[derive(Debug, Clone)]
struct Selected {
	coord: Coordinate,
	effective: Arc<EffectivePom>,
	deps: Vec<String>,
}

struct DownloadJob {
	coord: Coordinate,
	ext: &'static str,
	deps: Vec<String>,
}

struct Downloaded {
	path: PathBuf,
	src: String,
	checksum: String,
}

struct RestoreItem {
	coord: Coordinate,
	ext: &'static str,
	src: Option<String>,
	expected: String,
	path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Resolution {
	pub lockfile: Lockfile,
	pub artifacts: Vec<PathBuf>,
}

impl Resolution {
	pub fn classpath(&self) -> String {
		join_paths(&self.artifacts)
	}
}

pub struct Resolver {
	cache: Cache,
	repos: Vec<Repository>,
	poms: BTreeMap<String, Arc<Pom>>,
	effective: BTreeMap<String, Arc<EffectivePom>>,
	metadata: BTreeMap<String, String>,
}

impl Resolver {
	pub fn new(project: &Project) -> Result<Self> {
		Self::with_cache(project, Cache::new()?)
	}

	pub fn with_cache(project: &Project, cache: Cache) -> Result<Self> {
		let mut repos = Vec::new();

		for (name, url) in &project.config().repos {
			repos.push(Repository {
				name: name.clone(),
				url: url.clone(),
			});
		}

		if repos.is_empty() {
			repos.push(Repository {
				name: "central".to_string(),
				url: "https://repo1.maven.org/maven2".to_string(),
			});
		}

		Ok(Self {
			cache,
			repos,
			poms: BTreeMap::new(),
			effective: BTreeMap::new(),
			metadata: BTreeMap::new(),
		})
	}

	pub fn latest(&mut self, coord: &Coordinate) -> Result<String> {
		let key = coord.key();

		if let Some(ver) = self.metadata.get(&key) {
			return Ok(ver.clone());
		}

		let rel = format!(
			"{}/{}/maven-metadata.xml",
			coord.group.replace('.', "/"),
			coord.artifact
		);
		let mut errors = Vec::new();

		for index in 0..self.repos.len() {
			let (repo_name, repo_url) = {
				let repo = &self.repos[index];
				(repo.name.clone(), repo.url.clone())
			};
			let url = format!("{}/{}", repo_url.trim_end_matches('/'), rel);

			match self.cache.fetch_text(&url) {
				Ok(xml) => match metadata::latest(&xml) {
					Ok(ver) => {
						self.metadata.insert(key.clone(), ver.clone());
						return Ok(ver);
					}
					Err(error) => errors.push(format!("{}: {error:#}", repo_name)),
				},
				Err(error) => errors.push(format!("{}: {error:#}", repo_name)),
			}
		}

		bail!(
			"latest: failed to fetch metadata: {} -> {}",
			key,
			errors.join("; ")
		)
	}

	pub fn resolve(&mut self, direct: &BTreeMap<String, String>) -> Result<Resolution> {
		let mut queue = VecDeque::new();

		for (key, ver) in direct {
			let coord = Coordinate::parse(&format!("{}:{}", key, ver))?;
			queue.push_back(Request {
				coord,
				exclusions: Vec::new(),
			});
		}

		let mut selected: BTreeMap<String, Selected> = BTreeMap::new();
		let mut warned_conflicts: BTreeSet<(String, String, String)> = BTreeSet::new();

		while let Some(request) = queue.pop_front() {
			if is_excluded(&request.coord, &request.exclusions) {
				continue;
			}

			let key = request.coord.key();

			if let Some(existing) = selected.get(&key) {
				if let (Some(requested), Some(chosen)) = (
					request.coord.version.as_deref(),
					existing.coord.version.as_deref(),
				) && requested != chosen
					&& warned_conflicts.insert((
						key.clone(),
						requested.to_string(),
						chosen.to_string(),
					)) {
					eprintln!(
						"resolve: warning: conflicting version for {key}: requested {requested}, using {chosen} (first resolved)"
					);
				}

				continue;
			}

			let coord = match &request.coord.version {
				Some(_) => request.coord.clone(),
				None => request.coord.with_version(self.latest(&request.coord)?),
			};

			let eff = self.effective(&coord)?;
			let mut deps = Vec::new();

			for dep in &eff.deps {
				if dep.optional {
					continue;
				}

				let scope = dep.scope.as_deref().unwrap_or("compile");

				if !matches!(scope, "compile" | "runtime") {
					continue;
				}

				if dep.dep_type.as_deref() == Some("pom") {
					continue;
				}

				if dep.classifier.is_some() {
					bail!(
						"resolve: classifier dependencies are not supported: {} -> {}",
						dep.key(),
						coord
					);
				}

				if dep.group_id.contains("${") || dep.artifact_id.contains("${") {
					bail!(
						"resolve: unresolved dependency: {} -> {}:{}",
						coord,
						dep.group_id,
						dep.artifact_id
					);
				}

				let Some(version) = &dep.version else {
					bail!("resolve: missing version: {} -> {}", dep.key(), coord);
				};

				let dep_coord = Coordinate {
					group: dep.group_id.clone(),
					artifact: dep.artifact_id.clone(),
					version: Some(version.clone()),
				};

				if is_excluded(&dep_coord, &request.exclusions) {
					continue;
				}

				deps.push(dep_coord.key());

				let mut exclusions = request.exclusions.clone();
				exclusions.extend(dep.exclusions.iter().cloned());

				queue.push_back(Request {
					coord: dep_coord,
					exclusions,
				});
			}

			selected.insert(
				key,
				Selected {
					coord,
					effective: eff,
					deps,
				},
			);
		}

		let keys: Vec<String> = selected.keys().cloned().collect();
		let mut jobs = Vec::with_capacity(keys.len());

		for key in &keys {
			let selected = selected.get(key).expect("resolve: selected key");
			jobs.push(DownloadJob {
				coord: selected.coord.clone(),
				ext: if selected.effective.pkg == "pom" {
					"pom"
				} else {
					"jar"
				},
				deps: selected.deps.clone(),
			});
		}

		let downloaded = parallel_map(&jobs, |job| {
			let (path, src) = self.ensure(&job.coord, job.ext)?;
			let checksum = Cache::sha256(&path)?;
			Ok(Downloaded {
				path,
				src,
				checksum,
			})
		})?;

		let mut artifacts = Vec::new();
		let mut pkgs = Vec::new();

		for (job, downloaded) in jobs.iter().zip(downloaded) {
			if job.ext == "jar" {
				artifacts.push(downloaded.path.clone());
			}

			let mut deps = job.deps.clone();
			deps.sort();
			deps.dedup();

			pkgs.push(LockedPackage {
				name: job.coord.key(),
				version: job.coord.require_version()?.to_string(),
				src: Some(downloaded.src),
				checksum: Some(downloaded.checksum),
				deps,
			});
		}

		let mut lockfile = Lockfile {
			version: VERSION_DEFAULT,
			pkgs,
		};

		lockfile.sort();

		Ok(Resolution {
			lockfile,
			artifacts,
		})
	}

	pub fn restore(&mut self, lockfile: &Lockfile) -> Result<Resolution> {
		let mut items = Vec::with_capacity(lockfile.pkgs.len());

		for pkg in &lockfile.pkgs {
			let coord = Coordinate::parse(&format!("{}:{}", pkg.name, pkg.version))?;
			let pom = self.pom(&coord)?;
			let ext = if pom.pkg.as_deref() == Some("pom") {
				"pom"
			} else {
				"jar"
			};
			let expected = pkg
				.checksum
				.as_deref()
				.context("restore: missing checksum")?
				.to_string();
			let path = self.locate(&coord, ext, pkg.src.as_deref())?;

			items.push(RestoreItem {
				coord,
				ext,
				src: pkg.src.clone(),
				expected,
				path,
			});
		}

		let actuals = parallel_map(&items, |item| Cache::sha256(&item.path))?;

		let mut artifacts = Vec::new();

		for (item, actual) in items.iter().zip(&actuals) {
			let path = if actual.eq_ignore_ascii_case(&item.expected) {
				item.path.clone()
			} else {
				self.locate_verified(&item.coord, item.ext, item.src.as_deref(), &item.expected)?
			};

			if item.ext == "jar" {
				artifacts.push(path);
			}
		}

		Ok(Resolution {
			lockfile: lockfile.clone(),
			artifacts,
		})
	}

	fn locate_verified(
		&self,
		coord: &Coordinate,
		ext: &str,
		src: Option<&str>,
		expected: &str,
	) -> Result<PathBuf> {
		let path = self.locate(coord, ext, src)?;

		if Cache::sha256(&path)?.eq_ignore_ascii_case(expected) {
			return Ok(path);
		}

		eprintln!(
			"restore: warning: checksum mismatch for {coord} at {}; evicting and re-downloading",
			path.display()
		);
		self.cache.evict(&path)?;

		let path = self.locate(coord, ext, src)?;

		if Cache::sha256(&path)?.eq_ignore_ascii_case(expected) {
			return Ok(path);
		}

		let _ = self.cache.evict(&path);
		bail!(
			"restore: checksum mismatch after re-download: {} ({})",
			coord,
			path.display()
		)
	}

	fn locate(&self, coord: &Coordinate, ext: &str, src: Option<&str>) -> Result<PathBuf> {
		let path = self.cache.artifact_path(coord, ext)?;

		if path.is_file() {
			return Ok(path);
		}

		let repos = match src {
			Some(name) => {
				let matched: Vec<&Repository> =
					self.repos.iter().filter(|repo| repo.name == name).collect();

				if matched.is_empty() {
					self.repos.iter().collect()
				} else {
					matched
				}
			}
			None => self.repos.iter().collect(),
		};

		let mut errors = Vec::new();

		for repo in repos {
			match self.cache.ensure(coord, ext, &repo.url) {
				Ok(path) => return Ok(path),
				Err(error) => errors.push(format!("{}: {error:#}", repo.name)),
			}
		}

		bail!("locate: failed to fetch: {} ({})", coord, errors.join("; "))
	}

	fn effective(&mut self, coord: &Coordinate) -> Result<Arc<EffectivePom>> {
		let mut stack = Vec::new();
		self.effective_cached(coord, &mut stack)
	}

	fn effective_cached(
		&mut self,
		coord: &Coordinate,
		stack: &mut Vec<String>,
	) -> Result<Arc<EffectivePom>> {
		let key = coord.to_string();

		if let Some(eff) = self.effective.get(&key) {
			return Ok(Arc::clone(eff));
		}

		let eff = Arc::new(self.effective_inner(coord, stack)?);

		self.effective.insert(key, eff.clone());

		Ok(eff)
	}

	fn effective_inner(
		&mut self,
		coord: &Coordinate,
		stack: &mut Vec<String>,
	) -> Result<EffectivePom> {
		let key = coord.to_string();

		if stack.iter().any(|i| i == &key) {
			bail!(
				"effective_inner: possible cycle: {} -> {}",
				stack.join(" -> "),
				key
			);
		}

		stack.push(key);

		let pom = self.pom(coord)?;
		let parent = match &pom.parent {
			Some(parent) => {
				let parent_coord = Coordinate {
					group: parent.group_id.clone(),
					artifact: parent.artifact_id.clone(),
					version: Some(parent.version.clone()),
				};

				Some(self.effective_cached(&parent_coord, stack)?)
			}
			None => None,
		};

		let group_id = pom
			.group_id
			.clone()
			.or_else(|| parent.as_ref().map(|parent| parent.group_id.clone()))
			.context("effective_inner: missing groupId")?;
		let version = pom
			.version
			.clone()
			.or_else(|| parent.as_ref().map(|parent| parent.version.clone()))
			.context("effective_inner: missing version")?;
		let pkg = pom.pkg.clone().unwrap_or_else(|| "jar".to_string());

		let mut builtins = BTreeMap::new();

		insert_project(&mut builtins, &group_id, &pom.artifact_id, &version, &pkg);

		if let Some(parent) = &pom.parent {
			builtins.insert("parent.groupId".to_string(), parent.group_id.clone());
			builtins.insert("parent.artifactId".to_string(), parent.artifact_id.clone());
			builtins.insert("parent.version".to_string(), parent.version.clone());
			builtins.insert(
				"project.parent.groupId".to_string(),
				parent.group_id.clone(),
			);
			builtins.insert(
				"project.parent.artifactId".to_string(),
				parent.artifact_id.clone(),
			);
			builtins.insert("project.parent.version".to_string(), parent.version.clone());
		}

		let props = resolve_properties(
			&pom.properties,
			parent.as_ref().map(|parent| &parent.properties),
			&builtins,
		);

		let mut managed = parent
			.as_ref()
			.map(|parent| parent.dep_management.clone())
			.unwrap_or_default();
		let mut imports = Vec::new();
		let mut direct = Vec::new();

		for dep in &pom.dep_management {
			let dep = interpolate_dep(dep, &props);

			if dep.scope.as_deref() == Some("import") && dep.dep_type.as_deref() == Some("pom") {
				imports.push(dep);
			} else {
				direct.push(dep);
			}
		}

		for dep in imports {
			let version = dep
				.version
				.clone()
				.context("effective_inner: BOM import is missing version")?;
			let bom_coord = Coordinate {
				group: dep.group_id,
				artifact: dep.artifact_id,
				version: Some(version),
			};
			let bom = self.effective_cached(&bom_coord, stack)?;

			managed.extend(bom.dep_management.clone());
		}

		for dep in direct {
			managed.insert(dep.key(), ManagedDependency::from(&dep));
		}

		let mut deps = parent
			.as_ref()
			.map(|parent| parent.deps.clone())
			.unwrap_or_default();

		for dep in &pom.deps {
			let mut dep = interpolate_dep(dep, &props);

			if let Some(managed) = managed.get(&dep.key()) {
				managed.apply(&mut dep);
			}

			if let Some(existing) = deps.iter_mut().find(|existing| existing.key() == dep.key()) {
				*existing = dep;
			} else {
				deps.push(dep);
			}
		}

		stack.pop();

		Ok(EffectivePom {
			group_id,
			version,
			pkg,
			properties: props,
			dep_management: managed,
			deps,
		})
	}

	fn pom(&mut self, coord: &Coordinate) -> Result<Arc<Pom>> {
		let key = coord.to_string();

		if let Some(pom) = self.poms.get(&key) {
			return Ok(Arc::clone(pom));
		}

		let (path, _) = self.ensure(coord, "pom")?;
		let text = fs::read_to_string(&path)
			.with_context(|| format!("pom: failed to read: {}", path.display()))?;
		let pom = Arc::new(Pom::parse(&text)?);

		self.poms.insert(key, pom.clone());

		Ok(pom)
	}

	fn ensure(&self, coord: &Coordinate, ext: &str) -> Result<(PathBuf, String)> {
		let version = coord.require_version()?;

		if version.starts_with('[') || version.starts_with('(') {
			bail!("ensure: version ranges are not supported: {}", coord);
		}

		if version.ends_with("-SNAPSHOT") {
			bail!("ensure: snapshots are not supported: {}", coord);
		}

		if version.contains("${") {
			bail!("ensure: unresolved version property: {}", coord);
		}

		let mut errors = Vec::new();

		for repo in &self.repos {
			match self.cache.ensure(coord, ext, &repo.url) {
				Ok(path) => return Ok((path, repo.name.clone())),
				Err(error) => errors.push(format!("{}: {error:#}", repo.name)),
			}
		}

		bail!("ensure: failed to fetch: {} ({})", coord, errors.join("; "))
	}
}

fn parallel_map<T: Sync, R: Send>(
	items: &[T],
	f: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
	if items.is_empty() {
		return Ok(Vec::new());
	}

	let workers = std::thread::available_parallelism()
		.map(|count| count.get())
		.unwrap_or(4)
		.clamp(1, 8);
	let mut results = Vec::with_capacity(items.len());

	for chunk in items.chunks(workers) {
		let chunk_results: Vec<Result<R>> = std::thread::scope(|scope| {
			let handles: Vec<_> = chunk.iter().map(|item| scope.spawn(|| f(item))).collect();

			handles
				.into_iter()
				.map(|handle| {
					handle
						.join()
						.unwrap_or_else(|_| Err(anyhow!("parallel worker panicked")))
				})
				.collect()
		});

		for result in chunk_results {
			results.push(result?);
		}
	}

	Ok(results)
}

impl From<&Dependency> for ManagedDependency {
	fn from(dep: &Dependency) -> Self {
		Self {
			version: dep.version.clone(),
			scope: dep.scope.clone(),
			dep_type: dep.dep_type.clone(),
			classifier: dep.classifier.clone(),
			exclusions: dep.exclusions.clone(),
		}
	}
}

impl ManagedDependency {
	fn apply(&self, dep: &mut Dependency) {
		if dep.version.is_none() {
			dep.version = self.version.clone();
		}

		if dep.scope.is_none() {
			dep.scope = self.scope.clone();
		}

		if dep.dep_type.is_none() {
			dep.dep_type = self.dep_type.clone();
		}

		if dep.classifier.is_none() {
			dep.classifier = self.classifier.clone();
		}

		if dep.exclusions.is_empty() {
			dep.exclusions = self.exclusions.clone();
		}
	}
}

fn interpolate_dep(dep: &Dependency, props: &BTreeMap<String, String>) -> Dependency {
	Dependency {
		group_id: interpolate(&dep.group_id, props),
		artifact_id: interpolate(&dep.artifact_id, props),
		version: dep.version.as_deref().map(|val| interpolate(val, props)),
		scope: dep.scope.as_deref().map(|val| interpolate(val, props)),
		dep_type: dep.dep_type.as_deref().map(|val| interpolate(val, props)),
		classifier: dep.classifier.as_deref().map(|val| interpolate(val, props)),
		optional: dep.optional,
		exclusions: dep
			.exclusions
			.iter()
			.map(|ex| Exclusion {
				group_id: interpolate(&ex.group_id, props),
				artifact_id: interpolate(&ex.artifact_id, props),
			})
			.collect(),
	}
}

fn insert_project(
	props: &mut BTreeMap<String, String>,
	group_id: &str,
	artifact_id: &str,
	version: &str,
	pkg: &str,
) {
	for prefix in ["project", "pom"] {
		props.insert(format!("{prefix}.groupId"), group_id.to_string());
		props.insert(format!("{prefix}.artifactId"), artifact_id.to_string());
		props.insert(format!("{prefix}.version"), version.to_string());
		props.insert(format!("{prefix}.packaging"), pkg.to_string());
	}

	props.insert("groupId".to_string(), group_id.to_string());
	props.insert("artifactId".to_string(), artifact_id.to_string());
	props.insert("version".to_string(), version.to_string());
	props.insert("packaging".to_string(), pkg.to_string());
}

fn is_excluded(coord: &Coordinate, exclusions: &[Exclusion]) -> bool {
	exclusions.iter().any(|ex| {
		(ex.group_id == "*" || ex.group_id == coord.group)
			&& (ex.artifact_id == "*" || ex.artifact_id == coord.artifact)
	})
}
