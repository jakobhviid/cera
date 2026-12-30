//! The AI agents' server in the Mac's core process (ARCHITECTURE.md, "Cera for AI agents"): `mcp::server` on `mcp.sock`
//! in the App Group's container while Allow AI Agents is on, with the platform's part ([`mcp::server::Host`]) given
//! here from what the core process holds: the accounts it serves, chosen per account (`mcp::accounts`), and the
//! Interface group's answers from the apps' windows, asked over the wire ([`super::looks`]) since the windows are the
//! apps'. Nothing here asks Proton: a window's state and its picture come from the apps.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use cera_wire::hello::App;
use cera_wire::messages::{Drawn, Look, Window};
use serde_json::Value;

use super::looks::Looked;
use super::{Inner, PeerCheck};
use crate::agents::Gate;
use crate::mcp::accounts::{AgentAccounts, FILE, Seen};
use crate::mcp::server::{Host, Server};
use crate::mcp::state::{WindowShown, state};
use crate::mcp::{Answer, Tool};

/// Where the AI agents' server serves, and who may reach it.
#[derive(Clone)]
pub struct Socket {
    pub path: PathBuf,
    pub own_folder: bool,
    /// The platform's check of the stdio tool's code beyond its user; none checks the user alone (a test).
    pub peer: Option<Arc<dyn PeerCheck>>,
}

/// The windows' kinds an agent may name, as `get_state` says them; any other an app says is `other`.
const KINDS: [&str; 6] = ["mail", "viewer", "calendar", "contacts", "preferences", "composer"];

fn known(kind: &str) -> &'static str {
    KINDS.iter().find(|known| **known == kind).copied().unwrap_or("other")
}

/// The core process's side of the server.
pub(super) struct ProcessHost {
    inner: Weak<Inner>,
    data: PathBuf,
}

/// The server started on `socket`, served from `inner`'s accounts and the apps connected to it.
pub(super) fn start(
    socket: &Socket,
    inner: &Arc<Inner>,
    data: &Path,
    gate: Arc<Mutex<Gate>>,
) -> std::io::Result<Server> {
    let host = Arc::new(ProcessHost { inner: Arc::downgrade(inner), data: data.to_owned() });
    Server::start_checked(&socket.path, socket.own_folder, host, gate, &tokio::runtime::Handle::current(), socket.peer.clone())
}

/// Lets an agent see every account served (a stand-in for the AI Agents page's switch per account, 9A), or none.
pub(super) fn see_every_account(inner: &Inner, data: &Path, on: bool) {
    let mut chosen = AgentAccounts::load(&data.join(FILE));
    for served in inner.accounts.borrow().iter() {
        chosen.set(&served.account.user_id, on);
    }
    if let Err(error) = chosen.save(&data.join(FILE)) {
        tracing::warn!(%error, "Cera could not keep which accounts an AI agent sees");
    }
}

#[async_trait::async_trait]
impl Host for ProcessHost {
    /// The AI Agents page says how many are connected.
    fn connected(&self, count: usize) {
        if let Some(inner) = self.inner.upgrade() {
            inner.agents_connected.send_replace(count);
        }
    }

    async fn accounts(&self) -> (Vec<Seen>, usize) {
        let Some(inner) = self.inner.upgrade() else { return (Vec::new(), 0) };
        let chosen = AgentAccounts::load(&self.data.join(FILE));
        let served = Arc::clone(&inner.accounts.borrow());
        let open: Vec<_> = served.iter().filter_map(|served| served.open.as_ref().map(|open| (served, open))).collect();
        let seen: Vec<Seen> = open
            .iter()
            .filter(|(served, _)| chosen.sees(&served.account.user_id))
            .map(|(served, open)| Seen { label: served.label.clone(), address: served.account.address.clone(), open: Arc::clone(open) })
            .collect();
        let others = open.len() - seen.len();
        (seen, others)
    }

    async fn interface(&self, tool: &'static Tool, arguments: Value, seen: &[Seen], others: usize) -> Answer {
        let Some(inner) = self.inner.upgrade() else { return Answer::failed("Cera's windows could not be read.") };
        match tool.name {
            "get_state" => {
                let ids: Vec<String> = seen.iter().map(|seen| seen.user_id().to_owned()).collect();
                let mut windows = Vec::new();
                for app in [App::Mail, App::Calendar, App::Contacts] {
                    for looked in inner.look(app, Look::Windows { seen: ids.clone() }).await {
                        if let Looked::Windows(said) = looked {
                            windows.extend(said.into_iter().map(shown));
                        }
                    }
                }
                Answer::own(state("macos", seen, others, &windows))
            }
            "screenshot" => {
                let which = arguments.get("window").and_then(Value::as_str).unwrap_or("front");
                picture(&inner, which).await
            }
            other => Answer::failed(format!("{other} is not one of Cera's tools for its windows.")),
        }
    }
}

fn shown(window: Window) -> WindowShown {
    WindowShown { window: known(&window.window), width: window.width, height: window.height, front: window.front, shows: window.shows }
}

/// The app that has the window `which` names, or the apps that may.
fn owners(which: &str) -> Vec<(App, &'static str)> {
    match which {
        "mail" | "viewer" | "composer" => vec![(App::Mail, "Cera Mail")],
        "calendar" => vec![(App::Calendar, "Cera Calendar")],
        "contacts" => vec![(App::Contacts, "Cera Contacts")],
        // The one in front, or Settings: any app may have it.
        _ => vec![(App::Mail, "Cera Mail"), (App::Calendar, "Cera Calendar"), (App::Contacts, "Cera Contacts")],
    }
}

/// A picture of the window `which` names, drawn by the app it belongs to. `front` is the window in front, where an app
/// is in front; where none is, the first window of the first app that has one, as GNOME's falls back to its first.
async fn picture(inner: &Inner, which: &str) -> Answer {
    let owners = owners(which);
    let running: Vec<App> = owners.iter().map(|(app, _)| *app).filter(|app| inner.running(*app)).collect();
    if running.is_empty() {
        return match owners.as_slice() {
            [(_, name)] => Answer::failed(format!("{name} is not running, so there is no {which} window.")),
            _ => Answer::failed("None of Cera's apps is running, so there is no window."),
        };
    }
    let asked = if which == "front" { vec!["front", "first"] } else { vec![which] };
    for window in asked {
        for app in &running {
            for looked in inner.look(*app, Look::Picture { window: window.to_owned() }).await {
                if let Looked::Drawn(Drawn::Picture { window, width, height }, png) = looked
                    && !png.is_empty()
                {
                    return Answer::Picture(png, format!("Cera's {} window, {width} by {height} points.", known(&window)));
                }
            }
        }
    }
    Answer::failed(format!("Cera shows no {which} window now."))
}
