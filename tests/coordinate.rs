use jpak::deps::coordinate::Coordinate;

#[test]
fn valid_coordinates_parse() {
	for input in [
		"org.slf4j:slf4j-api:2.0.16",
		"org.junit.platform:junit-platform-console-standalone:1.11.4",
		"g:a",
		"g:a:1.0-SNAPSHOT",
		"g:a:1.0+build",
		"g_1:a-b_c.d:2",
	] {
		assert!(Coordinate::parse(input).is_ok(), "{input}");
	}

	let coord = Coordinate::parse("org.slf4j:slf4j-api:2.0.16").unwrap();
	assert_eq!(coord.key(), "org.slf4j:slf4j-api");
	assert_eq!(coord.relative_dir().unwrap(), "org/slf4j/slf4j-api/2.0.16");
	assert_eq!(coord.file_name("jar").unwrap(), "slf4j-api-2.0.16.jar");
}

#[test]
fn path_traversal_and_malformed_coordinates_are_rejected() {
	for input in [
		"../evil:art:1.0",
		"a/../b:art:1.0",
		"org..slf4j:art:1.0",
		".org:art:1.0",
		"org.:art:1.0",
		"org:art/../x:1.0",
		"org:..:1.0",
		"org:art:..",
		"org:art:1/2",
		"org:art:1\\2",
		"org:art:1 2",
		"org:art:",
		":art:1.0",
		"org::1.0",
		"org:art:1.0:extra",
	] {
		let error = Coordinate::parse(input).expect_err(input);
		let message = format!("{error:#}");
		assert!(
			message.contains("invalid")
				|| message.contains("empty")
				|| message.contains("expected"),
			"{input}: {message}"
		);
	}
}

#[test]
fn directly_constructed_coordinates_are_validated_at_path_boundary() {
	let evil = Coordinate {
		group: "com.example".to_string(),
		artifact: "../evil".to_string(),
		version: Some("1.0".to_string()),
	};
	assert!(evil.relative_dir().is_err());
	assert!(evil.file_name("jar").is_err());

	let evil_group = Coordinate {
		group: "..".to_string(),
		artifact: "art".to_string(),
		version: Some("1.0".to_string()),
	};
	assert!(evil_group.relative_dir().is_err());
}
