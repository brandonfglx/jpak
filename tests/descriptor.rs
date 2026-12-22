use std::sync::Arc;

use jpak::lang::descriptor;

#[test]
fn find_returns_shared_descriptor_for_id_and_aliases() {
	let by_id = descriptor::find("JAVA").unwrap().expect("java descriptor");
	let by_alias = descriptor::find("jdk").unwrap().expect("java descriptor");

	assert!(Arc::ptr_eq(&by_id, &by_alias));
	assert!(descriptor::find("no-such-language").unwrap().is_none());
}

#[test]
fn version_regexes_are_precompiled() {
	let desc = descriptor::find("java").unwrap().unwrap();

	for tool in &desc.tools {
		if tool.version_regex.is_some() {
			assert!(
				tool.version_regex_compiled.is_some(),
				"tool {} must have a compiled version regex",
				tool.key
			);
		}
	}
}
