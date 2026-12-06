use roxmltree::Node;

pub fn child_text(node: Node<'_, '_>, name: &str) -> Option<String> {
	child(node, name).and_then(text)
}

pub fn child<'a, 'inp>(node: Node<'a, 'inp>, name: &str) -> Option<Node<'a, 'inp>> {
	node.children()
		.find(|child| child.is_element() && child.tag_name().name() == name)
}

pub fn text(node: Node<'_, '_>) -> Option<String> {
	node.text()
		.map(str::trim)
		.filter(|text| !text.is_empty())
		.map(str::to_string)
}
