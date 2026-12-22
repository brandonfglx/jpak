pub mod command;
pub mod descriptor;
pub mod detect;
pub mod toolchain;

pub const EMBEDDED_LANGUAGES: &[&str] = &[include_str!("../assets/languages/java.toml")];

pub const EMPTY_TEMPLATE: &str = include_str!("../assets/templates/empty-project.toml");
