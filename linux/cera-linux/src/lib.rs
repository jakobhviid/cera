//! What Cera's GNOME app needs from Linux, without GTK (Vox Nubis's `vox-linux`): the keyring, the folders, the tray, the portals a Flatpak needs, the system's calendar (`eds`), and whether WebKit may use the GPU.

pub mod app_icon;
pub mod autostart;
pub mod eds;
pub mod eds_calendars;
pub mod eds_contacts;
pub mod eds_tasks;
pub mod keyring;
pub mod paths;
pub mod portal;
pub mod tray;
pub mod webkit_gpu;

/// The app's ID: GNOME groups its windows, finds its `.desktop` file and its icon by it. A build of one's own runs as
/// `dev.hviid.Cera.Dev`, beside an installed Cera, with folders and keyring items of its own.
pub const APP_ID: &str = if cfg!(debug_assertions) { "dev.hviid.Cera.Dev" } else { "dev.hviid.Cera" };

/// The program's name, as the desktop file, the tarball's launcher and the Flatpak's `command` run it.
pub const PROGRAM: &str = "cera";

/// The app icon's name in the icon theme (DESIGN.md, "The icon"), the same in every build: the stem of the top bar's
/// symbolic and colour icons, which are the same whichever look is chosen, and what the autostart entry and a
/// notification name. The look chosen for the window, About and the launcher is `app_icon::icon_name`.
pub const ICON: &str = "dev.hviid.Cera";

/// The Dev build's icon name, and the stem of every look of its.
pub const ICON_DEV: &str = "dev.hviid.Cera.Dev";
