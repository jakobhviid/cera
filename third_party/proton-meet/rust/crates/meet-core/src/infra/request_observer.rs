//! Cera: an observer asked before each request the core sends to Proton, so the app it runs in can count them, log
//! them and refuse one (Cera's request guard). Proton's apps set none.

use std::sync::{Arc, RwLock};

/// Asked with a request's method and path (`GET`, `core/v4/users`; `POST`, `/meet/api/v1/join`; `GET`, `v1/ws` for
/// the MLS WebSocket) before it is sent. An `Err` refuses it unsent, its words the error's.
pub type RequestObserver = Arc<dyn Fn(&str, &str) -> Result<(), String> + Send + Sync>;

/// Where a client keeps the observer, shared by its clones.
#[derive(Clone, Default)]
pub struct ObserverCell(Arc<RwLock<Option<RequestObserver>>>);

impl ObserverCell {
    pub fn set(&self, observer: Option<RequestObserver>) {
        if let Ok(mut cell) = self.0.write() {
            *cell = observer;
        }
    }

    /// Asks the observer, if there is one, about a request.
    pub fn ask(&self, method: &str, path: &str) -> Result<(), String> {
        let observer = self.0.read().ok().and_then(|cell| cell.clone());
        match observer {
            Some(observer) => observer(method, path),
            None => Ok(()),
        }
    }
}

impl std::fmt::Debug for ObserverCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ObserverCell(..)")
    }
}
