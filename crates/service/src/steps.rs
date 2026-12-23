//! Where a test ends the process: after each thing the node does for a bot from the app.

use std::sync::Arc;

/// Told after each write, rename and removal the node makes for a bot from the app, and after each
/// change it asks of the engine.
#[derive(Clone, Default)]
pub struct Steps(Option<Arc<dyn Fn() + Send + Sync>>);

impl Steps {
    pub fn new(told: impl Fn() + Send + Sync + 'static) -> Steps {
        Steps(Some(Arc::new(told)))
    }

    pub(crate) fn done(&self) {
        if let Some(told) = &self.0 {
            told();
        }
    }
}

impl std::fmt::Debug for Steps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Steps(..)")
    }
}
