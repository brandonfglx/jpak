use std::path::PathBuf;

/// Returns the current OS's PATH seperator
pub fn cp_sep() -> &'static str {
	if cfg!(windows) { ";" } else { ":" }
}

/// Joins string with the classpath seperator
pub fn join_classpath(parts: &[String]) -> String {
	parts
		.iter()
		.filter(|part| !part.is_empty())
		.map(String::as_str)
		.collect::<Vec<_>>()
		.join(cp_sep())
}

/// Joins paths into a classpath string
pub fn join_paths(paths: &[PathBuf]) -> String {
	let parts: Vec<String> = paths
		.iter()
		.map(|path| path.display().to_string())
		.collect();
	join_classpath(&parts)
}
