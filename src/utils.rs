pub mod fs;
pub mod os;
pub mod xml;

use std::sync::atomic::{AtomicU8, Ordering};

static VERBOSITY: AtomicU8 = AtomicU8::new(0);

pub fn set_verbosity(verbosity: u8) {
	VERBOSITY.store(verbosity, Ordering::Relaxed);
}

pub fn verbosity() -> u8 {
	VERBOSITY.load(Ordering::Relaxed)
}
