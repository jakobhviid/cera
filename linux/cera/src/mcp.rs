//! Cera for AI agents on GNOME (ARCHITECTURE.md, "Cera for AI agents"; the protocol, the tools, the server and the
//! pump are the core's, `cera_core::mcp`). While Preferences, AI Agents, has Allow AI Agents on, the application's
//! primary instance serves on a socket of its own, only the user's (`cera_linux::paths::mcp_socket`); turned off, the
//! server stops and every agent's connection ends. `cera --mcp` is the stdio server an agent starts ([`serve_stdio`]).
//! This module gives the core what only the app knows ([`LinuxHost`]): the accounts an agent sees, chosen per account
//! under the switch (`cera_core::mcp::accounts`), and the Interface group's answers from the windows.
//!
//! Flatpak impact: none beyond the socket's place, the app's own runtime folder, which `flatpak run dev.hviid.Cera
//! --mcp` reaches from its own sandbox; there `--mcp` starts no Cera, which would run in the command's sandbox and end
//! with it, and asks for Cera to be opened first. Nothing listens on a network port, so no permission is added.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_core::agents::Gate;
use cera_core::mcp::accounts::{AgentAccounts, FILE, Seen};
use cera_core::mcp::server::{Host, Server};
use cera_core::mcp::state::{WindowShown, state};
use cera_core::mcp::{Answer, Tool};
use gtk::{gio, glib};
use serde_json::{Value, json};

use crate::model::Model;

thread_local! {
    static SERVER: RefCell<Option<Server>> = const { RefCell::new(None) };
    static MODEL: RefCell<Weak<Model>> = const { RefCell::new(Weak::new()) };
    /// What the AI Agents page shows of the agents connected, told each time one comes or goes.
    static WATCHER: RefCell<Option<Watcher>> = const { RefCell::new(None) };
}

/// What follows the count of agents connected.
type Watcher = Box<dyn Fn(usize)>;

/// The agents' budget, per account, for the whole run: turning the switch off and on does not refill it.
static GATE: LazyLock<Arc<Mutex<Gate>>> = LazyLock::new(|| Arc::new(Mutex::new(Gate::default())));

/// How long an agent's call waits for the accounts to open, as a `cera --mcp` that has just started Cera may ask
/// before they have.
const OPENING_WAIT: Duration = Duration::from_secs(15);

fn accounts_file() -> Option<PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join(FILE))
}

/// Which accounts an agent sees, as kept now.
pub fn agent_accounts() -> AgentAccounts {
    accounts_file().map(|path| AgentAccounts::load(&path)).unwrap_or_default()
}

/// Lets an agent see the account `user_id`, or not (the page's row for it).
pub fn set_seen(user_id: &str, seen: bool) {
    let Some(path) = accounts_file() else { return };
    let mut chosen = AgentAccounts::load(&path);
    chosen.set(user_id, seen);
    if let Err(error) = chosen.save(&path) {
        glib::g_warning!("cera", "Cera could not keep which accounts an AI agent sees: {error}");
    }
}

/// An account signed out: signed in again, an agent does not see it until the person says so.
pub fn forget_account(user_id: &str) {
    let Some(path) = accounts_file() else { return };
    let mut chosen = AgentAccounts::load(&path);
    if chosen.sees(user_id) {
        chosen.forget(user_id);
        let _ = chosen.save(&path);
    }
}

/// At the application's start: serve while the switch is on.
pub fn follow() {
    sync();
}

/// The core is open: the accounts an agent may see come from it.
pub fn start(model: &Rc<Model>) {
    MODEL.with(|slot| slot.replace(Rc::downgrade(model)));
}

/// Allow AI Agents changed (`settings::change`): start or stop the server.
pub fn settings_changed(before: &cera_core::preferences::Preferences, after: &cera_core::preferences::Preferences) {
    if before.ai_agents != after.ai_agents {
        sync();
    }
}

/// Serve while Allow AI Agents is on, and stop once it is off.
fn sync() {
    let on = crate::settings::get().ai_agents;
    let running = SERVER.with(|server| server.borrow().is_some());
    if on && !running {
        let Some((path, own_folder)) = cera_linux::paths::mcp_socket() else {
            glib::g_warning!("cera", "Cera's server for AI agents has no runtime folder to serve in");
            return;
        };
        let host = Arc::new(LinuxHost { started: Instant::now() });
        match Server::start(&path, own_folder, host, Arc::clone(&GATE), crate::tasks::runtime().handle()) {
            Ok(server) => SERVER.with(|slot| slot.replace(Some(server))),
            Err(error) => {
                glib::g_warning!("cera", "Cera's server for AI agents did not start: {error}");
                None
            }
        };
    } else if !on && running {
        SERVER.with(|slot| slot.take());
    }
    tell_watcher(connected());
}

/// At the application's end: the socket goes with it.
pub fn shut_down() {
    SERVER.with(|slot| slot.take());
}

/// How many agents are connected.
pub fn connected() -> usize {
    SERVER.with(|server| server.borrow().as_ref().map_or(0, Server::connected))
}

/// The AI Agents page follows the agents connected while it shows.
pub fn watch(watcher: impl Fn(usize) + 'static) {
    WATCHER.with(|slot| slot.replace(Some(Box::new(watcher))));
}

fn tell_watcher(count: usize) {
    WATCHER.with(|slot| {
        if let Some(watcher) = slot.borrow().as_ref() {
            watcher(count);
        }
    });
}

/// The command an agent runs to reach this Cera, as it is installed: the Flatpak's, `cera` where it is on the path
/// (a release build), else this program's own path (a build of one's own, whose socket is its own).
pub fn command() -> String {
    if cera_linux::portal::sandboxed() {
        return format!("flatpak run {} --mcp", std::env::var("FLATPAK_ID").unwrap_or_else(|_| cera_linux::APP_ID.to_owned()));
    }
    if !cfg!(debug_assertions)
        && let Some(found) = glib::find_program_in_path(cera_linux::PROGRAM)
        && std::env::current_exe().ok().and_then(|own| own.canonicalize().ok()) == found.canonicalize().ok()
    {
        return format!("{} --mcp", cera_linux::PROGRAM);
    }
    let program = std::env::current_exe().map(|path| path.to_string_lossy().into_owned()).unwrap_or_else(|_| cera_linux::PROGRAM.to_owned());
    format!("{} --mcp", glib::shell_quote(program).to_string_lossy())
}

/// Runs `work` on the main loop, where the windows and the model live, and gives its result.
async fn on_main<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    glib::MainContext::default().invoke(move || {
        let _ = sender.send(work());
    });
    receiver.await.ok()
}

/// The open accounts an agent sees and how many others are open; none until the core is open.
fn seen_now() -> Option<(Vec<Seen>, usize)> {
    let model = MODEL.with(|slot| slot.borrow().upgrade())?;
    let chosen = agent_accounts();
    let open = model.open_accounts();
    let total = open.len();
    let seen: Vec<Seen> = open
        .into_iter()
        .filter(|(account, _)| chosen.sees(&account.user_id))
        .map(|(account, open)| Seen { label: crate::model::label(&account), address: account.address.clone(), open })
        .collect();
    let others = total - seen.len();
    Some((seen, others))
}

/// The app's side of the core's server.
struct LinuxHost {
    started: Instant,
}

#[async_trait::async_trait]
impl Host for LinuxHost {
    async fn accounts(&self) -> (Vec<Seen>, usize) {
        loop {
            match on_main(seen_now).await {
                Some(Some(found)) => return found,
                Some(None) if self.started.elapsed() < OPENING_WAIT => tokio::time::sleep(Duration::from_millis(250)).await,
                _ => return (Vec::new(), 0),
            }
        }
    }

    async fn interface(&self, tool: &'static Tool, arguments: Value, seen: &[Seen], others: usize) -> Answer {
        let ids: Vec<String> = seen.iter().map(|seen| seen.user_id().to_owned()).collect();
        match tool.name {
            "get_state" => match on_main(move || windows_now(&ids)).await {
                Some(windows) => Answer::own(state(&platform(), seen, others, &windows)),
                None => Answer::failed("Cera's windows could not be read."),
            },
            "screenshot" => {
                let window = arguments.get("window").and_then(Value::as_str).unwrap_or("front").to_owned();
                on_main(move || screenshot(&window)).await.unwrap_or_else(|| Answer::failed("Cera's windows could not be read."))
            }
            other => Answer::failed(format!("{other} is not one of Cera's tools for its windows.")),
        }
    }

    fn connected(&self, count: usize) {
        glib::MainContext::default().invoke(move || tell_watcher(count));
    }
}

fn platform() -> String {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let sandbox = if cera_linux::portal::sandboxed() { ", Flatpak" } else { "" };
    if desktop.is_empty() { format!("linux{sandbox}") } else { format!("linux ({desktop}{sandbox})") }
}

/// Which of Cera's windows `window` is, and what it shows, naming only the accounts `seen`.
fn what_it_is(window: &gtk::Window, seen: &[String]) -> (&'static str, Value) {
    if let Some(mail) = crate::application::mail()
        && mail.window().upcast_ref::<gtk::Window>() == window
    {
        let mut shows = json!({
            "place": mail.kind().map(cera_core::mcp::read::kind_name),
            "searching": mail.searching(),
        });
        if let Some((account, message)) = mail.shown_message()
            && seen.contains(&account.user_id)
        {
            shows["message"] = json!({ "account": account.user_id, "id": message });
        }
        return ("mail", shows);
    }
    if let Some(calendar) = crate::calendar::open_window()
        && calendar.window().upcast_ref::<gtk::Window>() == window
    {
        let period = calendar.period();
        let view = format!("{:?}", calendar.view()).to_lowercase();
        return ("calendar", json!({ "view": view, "first": period.first.to_string(), "days": period.days, "day": period.anchor.to_string() }));
    }
    if let Some(contacts) = crate::contacts::open_window()
        && contacts.window().upcast_ref::<gtk::Window>() == window
    {
        return ("contacts", json!({}));
    }
    if window.title().as_deref() == Some("Preferences") {
        return ("preferences", json!({}));
    }
    ("other", json!({}))
}

fn shown_windows() -> Vec<gtk::Window> {
    gio::Application::default()
        .and_downcast::<gtk::Application>()
        .map(|app| app.windows().into_iter().filter(|window| window.is_visible()).collect())
        .unwrap_or_default()
}

fn windows_now(seen: &[String]) -> Vec<WindowShown> {
    let front = gio::Application::default().and_downcast::<gtk::Application>().and_then(|app| app.active_window());
    shown_windows()
        .iter()
        .map(|window| {
            let (kind, shows) = what_it_is(window, seen);
            WindowShown { window: kind, width: window.width(), height: window.height(), front: front.as_ref() == Some(window), shows }
        })
        .collect()
}

/// A picture of the window `which` names (front, mail, calendar, contacts or preferences) as GTK draws it now.
fn screenshot(which: &str) -> Answer {
    let windows = shown_windows();
    let front = gio::Application::default().and_downcast::<gtk::Application>().and_then(|app| app.active_window());
    let chosen = match which {
        "front" => front.filter(|window| window.is_visible()).or_else(|| windows.first().cloned()),
        kind => windows.iter().find(|window| what_it_is(window, &[]).0 == kind).cloned(),
    };
    let Some(window) = chosen else {
        return Answer::failed(format!("Cera shows no {which} window now."));
    };
    match picture(window.upcast_ref()) {
        Some(png) => Answer::Picture(png, format!("Cera's {} window, {} by {} points.", what_it_is(&window, &[]).0, window.width(), window.height())),
        None => Answer::failed("The window could not be drawn."),
    }
}

/// A picture of `shown` as it is drawn now, as a PNG.
fn picture(shown: &gtk::Widget) -> Option<Vec<u8>> {
    let (width, height) = (shown.width(), shown.height());
    if width <= 0 || height <= 0 {
        return None;
    }
    let paintable = gtk::WidgetPaintable::new(Some(shown));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, f64::from(width), f64::from(height));
    let node = snapshot.to_node()?;
    let renderer = shown.native()?.renderer()?;
    let texture = renderer.render_texture(&node, Some(&gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32)));
    Some(texture.save_to_png_bytes().to_vec())
}

/// `cera --mcp`: the stdio server an agent starts. Each line from the agent goes to the running Cera's socket and each
/// line from it back. Where nothing serves and Allow AI Agents is on, Cera is started with no window (as at a login)
/// and waited for; in a Flatpak, or with the switch off, it says what to do instead.
pub fn serve_stdio() -> glib::ExitCode {
    let Some((path, _)) = cera_linux::paths::mcp_socket() else {
        eprintln!("Cera cannot find this session's runtime folder (XDG_RUNTIME_DIR), where it serves AI agents.");
        return glib::ExitCode::FAILURE;
    };
    let stream = match std::os::unix::net::UnixStream::connect(&path) {
        Ok(stream) => stream,
        Err(_) if !crate::settings::on_disk().ai_agents => {
            eprintln!("Cera's server for AI agents is off. Turn on Allow AI Agents in Cera's Preferences, AI Agents, choose the accounts an agent sees, then start this command again.");
            return glib::ExitCode::FAILURE;
        }
        Err(_) if cera_linux::portal::sandboxed() => {
            eprintln!("Cera is not running: open Cera first, then start this command again.");
            return glib::ExitCode::FAILURE;
        }
        Err(_) => match start_cera().then(|| cera_core::mcp::pump::connect_within(&path, Duration::from_secs(20))).flatten() {
            Some(stream) => stream,
            None => {
                eprintln!("Cera did not start serving AI agents within 20 seconds.");
                return glib::ExitCode::FAILURE;
            }
        },
    };
    match cera_core::mcp::pump::pump_over(stream, std::io::BufReader::new(std::io::stdin()), std::io::stdout()) {
        Ok(()) => glib::ExitCode::SUCCESS,
        Err(_) => glib::ExitCode::FAILURE,
    }
}

/// Starts Cera with no window, apart from this process, so it stays when the agent's ends.
fn start_cera() -> bool {
    use std::os::unix::process::CommandExt as _;
    let Ok(program) = std::env::current_exe() else { return false };
    std::process::Command::new(program)
        .arg("--background")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_names_this_cera() {
        let command = command();
        assert!(command.ends_with(" --mcp"), "{command}");
        // A build of one's own names itself: an installed Cera serves another socket.
        if cfg!(debug_assertions) && !cera_linux::portal::sandboxed() {
            assert!(command.contains(std::env::current_exe().expect("this program").to_string_lossy().as_ref()), "{command}");
        }
    }
}
