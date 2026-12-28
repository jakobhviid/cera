//! Running with no window in a Flatpak (DESIGN.md, "The tray and the menu bar item"): the Background portal's leave,
//! and the status line under Cera in GNOME's Background Apps. Outside a sandbox the application's hold is all Run in
//! Background needs (`tray::keep_running`), and the portal refuses a program with no app ID, so nothing here runs.
//!
//! xdg-desktop-portal stops a sandboxed app that has no window and no leave, so the leave is asked before a window
//! could close: at the start (a login's `--background` start shows none), when Run in Background is turned on, and
//! again at each close of the last window, as Settings, Apps may have taken it away since. GNOME's portal gives it
//! without asking and answers at once what it answered before. Each request also says whether Cera opens at login,
//! since the portal keeps autostart in the same request (`cera_linux::portal::request_background`). Refused, Run in
//! Background turns off and says why: closing the last window then quits Cera, as with the setting off.

use std::time::{Duration, Instant};

use gtk::glib;

use crate::{settings, tasks};

/// Why Cera asks, as the portal shows it where it asks the person.
const REASON: &str = "Cera keeps checking your mail and calendar with its windows closed";

/// What Cera says when the desktop does not let it run with its windows closed.
pub const REFUSED: &str = "Closing the last window quits Cera: the desktop does not let it run in the background (Settings, Apps)";

/// Whether this is a Flatpak, where the leave is needed.
pub fn needed() -> bool {
    cera_linux::portal::sandboxed()
}

/// Asks for the leave, in a Flatpak with Run in Background on; refused, the setting turns off and the window in front
/// says why. Nothing outside a sandbox, nor with the setting off.
pub fn ask() {
    if !needed() || !settings::get().run_in_background {
        return;
    }
    let autostart = settings::get().open_at_login;
    tasks::run(async move { cera_linux::portal::request_background(autostart, REASON).await }, |answer| match answer {
        Ok(leave) if leave.background => {}
        Ok(_) => {
            glib::g_warning!("cera", "The desktop refused Cera's leave to run in the background");
            settings::change(|kept| kept.run_in_background = false);
            crate::application::toast_in_front(REFUSED);
        }
        // The portal could not be asked (none on this desktop): Cera goes on as it would outside a sandbox, and the
        // desktop decides.
        Err(problem) => glib::g_warning!("cera", "Cera could not ask the desktop to run in the background: {problem}"),
    });
}

thread_local! {
    /// The line last given to the portal, and when.
    static SENT: std::cell::RefCell<(String, Option<Instant>)> = const { std::cell::RefCell::new((String::new(), None)) };
    /// Whether a later send is waiting for the minute to pass.
    static WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How often the status line may change at most (DESIGN.md: once a minute).
const STATUS_EVERY: Duration = Duration::from_secs(60);

/// The status line under Cera in GNOME's Background Apps, in a Flatpak: the tray's own line (`Summary::status_line`),
/// given to the portal when it changed, at most once a minute (a change within the minute goes when it ends, the
/// newest then). Nothing outside a sandbox, where the portal refuses it and the tray's tooltip carries the line.
pub fn status(line: &str) {
    if !needed() {
        return;
    }
    let (same, since) = SENT.with(|sent| {
        let sent = sent.borrow();
        (sent.0 == line, sent.1.map(|at| at.elapsed()))
    });
    if same {
        return;
    }
    match since {
        Some(elapsed) if elapsed < STATUS_EVERY => {
            if !WAITING.with(|waiting| waiting.replace(true)) {
                glib::timeout_add_local_once(STATUS_EVERY - elapsed, || {
                    WAITING.with(|waiting| waiting.set(false));
                    status(&crate::tray::status_line());
                });
            }
        }
        _ => send(line.to_owned()),
    }
}

fn send(line: String) {
    SENT.with(|sent| *sent.borrow_mut() = (line.clone(), Some(Instant::now())));
    tasks::run(async move { cera_linux::portal::set_status(&line).await }, |result| {
        if let Err(problem) = result {
            glib::g_warning!("cera", "The desktop did not take Cera's status line: {problem}");
        }
    });
}
