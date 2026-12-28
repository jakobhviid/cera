//! Restarting as the newer version once an update is installed (ARCHITECTURE.md, "Restarting for an update"; the rules
//! are the core's, `cera_core::update_restart`). Homebrew's cask replaces the files while the old version runs on, and
//! its postflight runs the new `cera --restart-for-update`, which asks a running Cera over D-Bus to restart: the app's
//! action `restart-for-update`, with the program to start, the prefix's `bin/cera`, which is the new version's now.
//! The running app restarts at once, or when what it waits for is done (a message on its way, an editor open); it
//! closes its composers (their drafts saved, and opened again at the start), starts that program with `--replacing`
//! and its own process id, and `--background` where no window was shown (in a systemd scope of its own where systemd
//! runs, as a service's processes end with it), then quits as its Quit does, without asking about contacts being
//! synced (the rest is synced at the next start). The new one waits for the old to end before it takes the app's
//! name on the bus, or it would only hand its start to the old one. The windows come back as `windows.json` kept
//! them, as at any start.
//!
//! Ported from Vox Nubis's `restart.rs` (THIRD-PARTY-NOTICES.md), without its parts for a version from before the
//! action (Cera has no D-Bus service file the bus could start the new version from, so a running Cera of 1.1.0 or
//! older is told to be restarted by hand) and for the Flatpak (nothing runs after a Flatpak update; ARCHITECTURE.md,
//! "Restarting for an update").
//!
//! Homebrew runs the postflight in its sandbox, with its own empty home and its environment's names prefixed with
//! `HOMEBREW_`, so the session's bus is found from those, else at `/run/user/UID/bus`; processes started from there
//! would stay in the sandbox, which is why the running app starts the new one.

use std::cell::RefCell;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use cera_core::update_restart::{Answer, Busy, DraftRef, Mode, Reopen, UpdateRestart, Wait};
use gtk::{gio, glib};

/// The app's action, on the bus as `org.gtk.Actions` at the app's object path.
pub const ACTION: &str = "restart-for-update";
/// The action's state: what it answered, for `--restart-for-update` to say.
const RESTARTING: &str = "restarting";
const WAITING_FOR_SENDING: &str = "waiting-for-sending";
const WAITING_FOR_EDITOR: &str = "waiting-for-editor";
/// How long the new version waits for the old to end: quitting takes a moment, and the old waits for the composers'
/// drafts first ([`SAVE_WAIT`]).
const REPLACING_WAIT: Duration = Duration::from_secs(30);
/// How long the old version waits for the composers' drafts to be queued before it restarts anyway (a draft is in
/// the SDK's queue from the moment it is saved there, and nothing is lost by going on: only the composer is not
/// opened again).
const SAVE_WAIT: Duration = Duration::from_secs(8);

struct State {
    rule: UpdateRestart,
    /// The program to start, the new version's launcher.
    program: Option<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { rule: UpdateRestart::new(), program: None });
}

/// The action, on the app from its start (`startup`), so the bus has it as soon as the app has its name.
pub fn install(app: &adw::Application) {
    let action = gio::SimpleAction::new_stateful(ACTION, Some(glib::VariantTy::STRING), &"".to_variant());
    action.connect_activate(|action, parameter| {
        let Some(program) = parameter.and_then(|parameter| parameter.get::<String>()).filter(|program| !program.is_empty()) else { return };
        let state = match asked(program) {
            Answer::Waiting(Wait::Sending) => WAITING_FOR_SENDING,
            Answer::Waiting(Wait::Editing) => WAITING_FOR_EDITOR,
            Answer::Now(_) => RESTARTING,
        };
        action.set_state(&state.to_variant());
    });
    app.add_action(&action);
}

/// What holds a restart now: a message on its way, an editor open.
fn busy() -> Busy {
    Busy {
        sending: crate::sending::in_flight(),
        editing: crate::calendar::open_window().is_some_and(|window| window.is_editing()) || crate::contacts::open_window().is_some_and(|window| window.is_editing()),
    }
}

/// Whether a window is shown: what a restart brings back, or comes back with none (in the background).
fn window_shown() -> bool {
    gio::Application::default().and_downcast::<adw::Application>().is_some_and(|app| app.windows().iter().any(|window| window.is_visible()))
}

fn asked(program: String) -> Answer {
    let (busy, shown) = (busy(), window_shown());
    let answer = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.program = Some(program.clone());
        state.rule.asked(busy, shown)
    });
    tracing::info!("asked to restart for an update as {program}: {answer:?}");
    if let Answer::Now(mode) = answer {
        // Out of the action's own call, so its state is set before the app goes.
        glib::idle_add_local_once(move || restart(&program, mode));
    }
    answer
}

/// What a restart waits for may be done (a message landed, an editor closed): where it waits and nothing holds it
/// now, it goes. Cheap where no restart waits, which is nearly always.
pub fn changed() {
    if !STATE.with(|state| state.borrow().rule.is_waiting()) {
        return;
    }
    // Out of whatever called, which may hold a borrow of what the answer reads.
    glib::idle_add_local_once(|| {
        let (busy, shown) = (busy(), window_shown());
        let (mode, program) = STATE.with(|state| {
            let mut state = state.borrow_mut();
            (state.rule.changed(busy, shown), state.program.clone())
        });
        if let (Some(mode), Some(program)) = (mode, program) {
            tracing::info!("what the restart waited for is done: restarting for the update, {mode:?}");
            restart(&program, mode);
        }
    });
}

/// The time now, seconds since the Unix epoch.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or_default()
}

/// Where the drafts to open again are kept, in the data folder.
fn reopen_path() -> Option<std::path::PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join(cera_core::update_restart::FILE))
}

/// Closes the composers (their drafts saved, as closing does), keeps which to open again, starts `program` to replace
/// this process in `mode`, and quits. Where the new version cannot be started, the app runs on as the old one and says
/// so in the journal; the composers are closed then, their drafts in Drafts.
fn restart(program: &str, mode: Mode) {
    let program = program.to_owned();
    let (count, reports) = crate::composer::Composer::close_all_for_restart();
    glib::spawn_future_local(async move {
        let mut drafts: Vec<DraftRef> = Vec::new();
        let deadline = Instant::now() + SAVE_WAIT;
        for _ in 0..count {
            let left = deadline.saturating_duration_since(Instant::now());
            let heard = futures::future::select(Box::pin(reports.recv()), Box::pin(glib::timeout_future(left))).await;
            match heard {
                futures::future::Either::Left((Ok(Some(draft)), _)) => drafts.push(draft),
                futures::future::Either::Left((Ok(None), _)) => {}
                _ => {
                    tracing::warn!("a composer's draft was not queued in time; restarting anyway");
                    break;
                }
            }
        }
        // What the windows kept of their places is on disk before the new version reads it.
        crate::window_state::flush();
        if !drafts.is_empty()
            && let Some(path) = reopen_path()
            && let Err(error) = Reopen::new(now(), drafts).keep(&path)
        {
            tracing::warn!("could not keep the composers to open again: {error}");
        }
        restart_program(&program, mode);
    });
}

/// Starts `program` to replace this process, in `mode`, and quits as Quit does, without its question.
///
/// Under systemd it starts in a scope of its own (`systemd-run --user --scope`): started by the bus or at login, the
/// app is a systemd service, and the service's processes all end with it, a child in a session of its own too.
fn restart_program(program: &str, mode: Mode) {
    let mut arguments = Vec::new();
    if mode == Mode::Background {
        arguments.push("--background".to_string());
    }
    arguments.extend(["--replacing".to_string(), std::process::id().to_string()]);
    let started = if std::path::Path::new("/run/systemd/system").is_dir() { in_own_scope(program, &arguments) } else { None };
    let started = started.or_else(|| match spawn(std::process::Command::new(program).args(&arguments)) {
        Ok(child) => Some(child.id()),
        Err(error) => {
            tracing::warn!("could not start the new version, {program}: {error}; running on");
            None
        }
    });
    if let Some(pid) = started {
        tracing::info!("restarting as the new version, {program} ({pid}), {mode:?}");
        if let Some(app) = gio::Application::default() {
            app.quit();
        }
    }
}

/// `program` started through `systemd-run --user --scope`, once it is out of this process's control group: its id, or
/// none where systemd-run is missing or failed, for a plain start instead.
fn in_own_scope(program: &str, arguments: &[String]) -> Option<u32> {
    let unit = format!("app-{}-update{}.scope", cera_linux::APP_ID, glib::real_time());
    let mut command = std::process::Command::new("systemd-run");
    command.args(["--user", "--scope", "--collect", "--quiet", "--unit", &unit, "--", program]).args(arguments);
    let mut child = spawn(&mut command).ok()?;
    let own = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !matches!(child.try_wait(), Ok(None)) {
            tracing::warn!("systemd-run did not start the new version");
            return None;
        }
        if std::fs::read_to_string(format!("/proc/{}/cgroup", child.id())).is_ok_and(|group| !group.is_empty() && group != own) {
            return Some(child.id());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // Still starting: a plain start would make two.
    tracing::warn!("systemd-run is slow to start the new version; quitting anyway");
    Some(child.id())
}

/// Spawns `command` in a session of its own, so it does not end with this process's.
fn spawn(command: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    command.stdin(std::process::Stdio::null());
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent's.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    command.spawn()
}

/// `--replacing PID`: started by the version it replaces, waits for that process to end before going on.
pub fn wait_for(pid: i32) {
    let deadline = Instant::now() + REPLACING_WAIT;
    while Instant::now() < deadline && std::path::Path::new(&format!("/proc/{pid}")).exists() {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The composers a restart left to open again, taken from the file the old version kept (once: a later start opens
/// nothing), as the drafts' targets for `sending::open_draft`.
pub fn drafts_to_reopen() -> Vec<String> {
    let Some(path) = reopen_path() else { return Vec::new() };
    if !path.exists() {
        return Vec::new();
    }
    Reopen::take(&path, now()).drafts.into_iter().map(|draft| format!("{}:{}", draft.user_id, draft.id)).collect()
}

/// The program as it was started: the launcher's own path where the launcher ran it (`CERA_PROGRAM`, Homebrew's
/// `bin/cera`, which an update points at the new version), else this binary's.
pub fn program() -> String {
    std::env::var("CERA_PROGRAM")
        .ok()
        .filter(|program| program.starts_with('/'))
        .or_else(|| std::env::current_exe().ok().map(|path| path.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "cera".into())
}

/// `--restart-for-update`, the cask's postflight: asks a running Cera to restart as `program` (the new version), says
/// what happened, and ends. Not running, it says nothing and starts nothing. Always succeeds, so a failure here never
/// fails the install.
pub fn ask_running(program: &str) -> glib::ExitCode {
    let Some(bus) = session_bus() else { return glib::ExitCode::SUCCESS };
    if !has_owner(&bus) {
        return glib::ExitCode::SUCCESS;
    }
    let path = object_path();
    // The app's actions by name: `Describe` answers for one the app does not have too.
    let has_action = bus
        .call_sync(Some(cera_linux::APP_ID), &path, "org.gtk.Actions", "List", None, None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE)
        .ok()
        .and_then(|reply| reply.child_value(0).get::<Vec<String>>())
        .is_some_and(|names| names.iter().any(|name| name == ACTION));
    if !has_action {
        println!("Cera is running as the version before this one, which cannot restart itself. Quit it and open it again to use the new version.");
        return glib::ExitCode::SUCCESS;
    }
    let activated = bus.call_sync(
        Some(cera_linux::APP_ID),
        &path,
        "org.gtk.Actions",
        "Activate",
        Some(&activate_args(ACTION, Some(program.to_variant()))),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
    );
    if let Err(error) = activated {
        eprintln!("Cera could not be asked to restart: {error}");
        return glib::ExitCode::SUCCESS;
    }
    let state = bus
        .call_sync(Some(cera_linux::APP_ID), &path, "org.gtk.Actions", "Describe", Some(&(ACTION,).to_variant()), None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE)
        .ok()
        .and_then(|reply| reply.child_value(0).child_value(2).iter().next())
        .and_then(|state| state.as_variant().unwrap_or(state).get::<String>());
    println!("{}", said(state.as_deref()));
    glib::ExitCode::SUCCESS
}

/// What the postflight says for the state the action answered.
fn said(state: Option<&str>) -> &'static str {
    match state {
        Some(WAITING_FOR_SENDING) => "Cera restarts as the new version once the message being sent has gone.",
        Some(WAITING_FOR_EDITOR) => "Cera restarts as the new version once the event or contact being edited is closed.",
        _ => "Cera is restarting as the new version.",
    }
}

/// `org.gtk.Actions.Activate`'s `(sava{sv})`, built from its parts: a `Variant` in a Rust tuple is boxed, which makes
/// `(savv)`, and the app refuses that.
fn activate_args(action: &str, parameter: Option<glib::Variant>) -> glib::Variant {
    glib::Variant::tuple_from_iter([action.to_variant(), glib::Variant::array_from_iter_with_type(glib::VariantTy::VARIANT, parameter.map(|value| value.to_variant())), platform_data()])
}

/// An empty `a{sv}`, the platform data GApplication's calls carry.
fn platform_data() -> glib::Variant {
    glib::VariantDict::new(None).end()
}

/// The app's object path on the bus, as GApplication makes it from the app's ID.
fn object_path() -> String {
    format!("/{}", cera_linux::APP_ID.replace('.', "/"))
}

fn has_owner(bus: &gio::DBusConnection) -> bool {
    bus.call_sync(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", Some(&(cera_linux::APP_ID,).to_variant()), None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE)
        .ok()
        .and_then(|reply| reply.child_value(0).get::<bool>())
        .unwrap_or(false)
}

/// The session's bus: its address from the environment, Homebrew's prefixed copy of it, or the runtime folder's.
fn session_bus() -> Option<gio::DBusConnection> {
    // SAFETY: `getuid` takes no arguments and cannot fail.
    let address = session_bus_address(&|name| std::env::var(name).ok(), unsafe { libc::getuid() });
    gio::DBusConnection::for_address_sync(&address, gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION, None, gio::Cancellable::NONE).ok()
}

fn session_bus_address(variable: &dyn Fn(&str) -> Option<String>, uid: u32) -> String {
    let given = |name: &str| variable(name).filter(|value| !value.is_empty());
    if let Some(address) = given("DBUS_SESSION_BUS_ADDRESS").or_else(|| given("HOMEBREW_DBUS_SESSION_BUS_ADDRESS")) {
        return address;
    }
    let runtime = given("XDG_RUNTIME_DIR").or_else(|| given("HOMEBREW_XDG_RUNTIME_DIR")).unwrap_or_else(|| format!("/run/user/{uid}"));
    format!("unix:path={runtime}/bus")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bus_is_found_under_homebrews_names_too() {
        let none = |_: &str| None;
        assert_eq!(session_bus_address(&none, 1000), "unix:path=/run/user/1000/bus");
        let homebrew = |name: &str| (name == "HOMEBREW_DBUS_SESSION_BUS_ADDRESS").then(|| "unix:path=/run/user/1000/bus".to_string());
        assert_eq!(session_bus_address(&homebrew, 1), "unix:path=/run/user/1000/bus");
        let runtime = |name: &str| (name == "HOMEBREW_XDG_RUNTIME_DIR").then(|| "/run/user/42".to_string());
        assert_eq!(session_bus_address(&runtime, 1), "unix:path=/run/user/42/bus");
        let own = |name: &str| (name == "DBUS_SESSION_BUS_ADDRESS").then(|| "unix:abstract=x".to_string());
        assert_eq!(session_bus_address(&own, 1), "unix:abstract=x");
    }

    #[test]
    fn activate_carries_the_types_the_app_expects() {
        assert_eq!(activate_args("quit", None).type_().as_str(), "(sava{sv})");
        let restart = activate_args(ACTION, Some("/opt/cera/bin/cera".to_variant()));
        assert_eq!(restart.type_().as_str(), "(sava{sv})");
        assert_eq!(restart.child_value(1).child_value(0).as_variant().and_then(|value| value.get::<String>()).as_deref(), Some("/opt/cera/bin/cera"));
        assert_eq!(glib::Variant::tuple_from_iter([platform_data()]).type_().as_str(), "(a{sv})");
    }

    #[test]
    fn the_object_path_is_gapplications() {
        // A debug build is `dev.hviid.Cera.Dev` (cera_linux::APP_ID), a release `dev.hviid.Cera`.
        let path = object_path();
        assert!(path.starts_with("/dev/hviid/Cera"), "{path}");
        assert!(!path.contains('.'), "{path}");
    }

    #[test]
    fn each_wait_is_said_in_its_own_words() {
        assert!(said(Some(WAITING_FOR_SENDING)).contains("message"));
        assert!(said(Some(WAITING_FOR_EDITOR)).contains("edited"));
        assert!(said(Some(RESTARTING)).contains("is restarting"));
        assert!(said(None).contains("is restarting"));
    }
}
