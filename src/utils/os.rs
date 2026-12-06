/// Returns the current OS's PATH seperator
pub fn cp_sep() -> &'static str {
	if cfg!(windows) { ";" } else { ":" }
}
