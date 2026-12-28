//! What Cera's GNOME app needs from Linux, without GTK (Vox Nubis's `vox-linux`): the keyring, the folders, the tray, the portals a Flatpak needs, and whether WebKit may use the GPU.

pub mod autostart;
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

/// The app icon's name in the icon theme (DESIGN.md, "The icon"), the same in every build: the Dev build has no
/// drawing of its own yet (ROADMAP.md, "Priority: the app icon"), so it shows the release's.
pub const ICON: &str = "dev.hviid.Cera";
