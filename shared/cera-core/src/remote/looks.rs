//! An AI agent looking at the apps' windows (ARCHITECTURE.md, "Cera for AI agents", Interface): the core asks an app
//! what its windows show, or for a picture of one, and the app answers on its own connection. The server is the
//! core's and the windows are the apps', so the question crosses the wire ([`FromCore::Look`]) and the answer comes
//! back ([`ToCore::Shown`], [`ToCore::Drawn`] with the PNG in the frame's tail). Nothing here asks Proton.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use cera_wire::frame::Frame;
use cera_wire::hello::App;
use cera_wire::messages::{Ask, Drawn, FromCore, Look, Window};
use tokio::sync::oneshot;

use super::Inner;

/// How long an app has to answer a look: a window drawn is a frame's work, so an app that has not answered in this
/// long is taken to have none to show.
pub const PATIENCE: Duration = Duration::from_secs(5);

/// What an app answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Looked {
    /// Its windows.
    Windows(Vec<Window>),
    /// A window drawn (the PNG), or why not.
    Drawn(Drawn, Vec<u8>),
}

/// The looks waiting for an answer, by the connection asked and the ask: only the connection a look was sent to can
/// answer it.
#[derive(Default)]
pub(super) struct Looks {
    waiting: Mutex<HashMap<(u64, Ask), oneshot::Sender<Looked>>>,
    next: AtomicU64,
}

impl Looks {
    fn waiting(&self) -> std::sync::MutexGuard<'_, HashMap<(u64, Ask), oneshot::Sender<Looked>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An answer from `connection` to the look `ask`; one nobody waits for is dropped.
    pub(super) fn answered(&self, connection: u64, ask: Ask, looked: Looked) {
        if let Some(waiting) = self.waiting().remove(&(connection, ask)) {
            let _ = waiting.send(looked);
        }
    }

    /// A connection ended: the looks it was to answer end unanswered.
    pub(super) fn left(&self, connection: u64) {
        self.waiting().retain(|(of, _), _| *of != connection);
    }
}

impl Inner {
    /// Which of `app`'s connections there are: none while it is not running.
    pub(super) fn running(&self, app: App) -> bool {
        self.routes().open.iter().any(|(_, of, _)| *of == app)
    }

    /// Asks every connection of `app` `look`, and gives the answers that came in time.
    pub(crate) async fn look(&self, app: App, look: Look) -> Vec<Looked> {
        let open: Vec<(u64, tokio::sync::mpsc::Sender<Frame>)> =
            self.routes().open.iter().filter(|(_, of, _)| *of == app).map(|(connection, _, sender)| (*connection, sender.clone())).collect();
        let mut asked = Vec::new();
        for (connection, sender) in open {
            let ask = self.looks.next.fetch_add(1, Ordering::SeqCst) + 1;
            let (answer, answered) = oneshot::channel();
            self.looks.waiting().insert((connection, ask), answer);
            let sent = match Frame::of(&FromCore::Look { ask, look: look.clone() }) {
                Ok(frame) => sender.send(frame).await.is_ok(),
                Err(_) => false,
            };
            if sent {
                asked.push((connection, ask, answered));
            } else {
                self.looks.waiting().remove(&(connection, ask));
            }
        }
        let mut looked = Vec::new();
        for (connection, ask, answered) in asked {
            match tokio::time::timeout(PATIENCE, answered).await {
                Ok(Ok(answer)) => looked.push(answer),
                _ => {
                    self.looks.waiting().remove(&(connection, ask));
                    tracing::warn!(?app, "an app did not answer an AI agent's look in time");
                }
            }
        }
        looked
    }
}
