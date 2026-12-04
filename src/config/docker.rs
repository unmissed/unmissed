use std::path::Path;
use std::sync::LazyLock;

use laravel::config::Section;

static HAS_DOCKERENV: LazyLock<bool> = LazyLock::new(|| Path::new("/.dockerenv").exists());

#[derive(Debug, Clone, Section)]
pub struct Docker {
    /// Overrides detection, for containers without `/.dockerenv` and for tests.
    #[env("UNMISSED_IN_DOCKER")]
    pub in_docker: Option<bool>,
}

impl Docker {
    /// Inside a container, `localhost` is Unmissed itself rather than the user's machine.
    pub fn is_running(&self) -> bool {
        self.in_docker.unwrap_or(*HAS_DOCKERENV)
    }
}
