use std::sync::{Arc, atomic::AtomicBool};

/// Shared by all handlers.
#[derive(Clone)]
pub struct AppState {
    /// `/readyz` answers 200 while this is true.
    pub ready: Arc<AtomicBool>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            ready: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
