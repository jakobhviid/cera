//! What Cera's GNOME app needs from Linux, without GTK (Vox Nubis's `vox-linux`): the keyring and the folders.

pub mod keyring;
pub mod paths;

/// The app's ID: GNOME groups its windows, finds its `.desktop` file and its icon by it. A build of one's own runs as
/// `dev.hviid.Cera.Dev`, beside an installed Cera, with folders and keyring items of its own.
pub const APP_ID: &str = if cfg!(debug_assertions) { "dev.hviid.Cera.Dev" } else { "dev.hviid.Cera" };
