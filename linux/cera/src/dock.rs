//! Each window under its own icon in the dock, the overview and the window switcher (DESIGN.md, "The three windows";
//! ARCHITECTURE.md, "Linux"). Every window belongs to the one application `APP_ID`, which is what GTK tells the
//! desktop each window is, so the desktop would draw one Cera. Calendar and Contacts have launchers of their own
//! (`dev.hviid.Cera.Calendar.desktop`, `.Contacts.desktop`): each of those windows says it is that launcher's app,
//! and the desktop draws it under that launcher's icon, with its own running dot and pin. Mail, the messages opened in
//! windows of their own, the composers and Preferences stay on `APP_ID`. The dialogs of a window are in the window
//! (`adw::Dialog`), and a file chooser is transient for it, so they follow their window. Each of those windows shows its
//! launcher's look of the app icon, as its entry names it.
//!
//! On Wayland the window's `xdg_toplevel` app ID (`gdk_wayland_toplevel_set_application_id`, which `gdk4-wayland`
//! does not wrap, hence declared here as `quit_on_signals` declares GLib's); on X11 the `_GTK_APPLICATION_ID` property
//! GNOME Shell looks for before the window's `WM_CLASS`, which GDK writes once for the program and cannot say per
//! window. KDE Plasma's task manager matches the app ID to the desktop file's name.

use std::ffi::{CStr, CString, c_char};

use cera_core::app_icon::Launcher;
use gtk::prelude::*;
use gtk::{gdk, glib};

/// The windows that are an app of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Calendar,
    Contacts,
}

impl Own {
    /// The app ID of this window: its launcher's name, which begins with the app's ID as a Flatpak asks of every
    /// exported file, so the Dev build's is `dev.hviid.Cera.Dev.Calendar`.
    pub fn app_id(self) -> String {
        format!("{}.{}", cera_linux::APP_ID, self.name())
    }

    /// The launcher this window is the app of, whose look of the app icon it shows.
    pub fn launcher(self) -> Launcher {
        match self {
            Own::Calendar => Launcher::Calendar,
            Own::Contacts => Launcher::Contacts,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Own::Calendar => "Calendar",
            Own::Contacts => "Contacts",
        }
    }
}

unsafe extern "C" {
    fn gdk_wayland_toplevel_set_application_id(toplevel: *mut gdk::ffi::GdkToplevel, application_id: *const c_char);
    fn gdk_x11_surface_set_utf8_property(surface: *mut gdk::ffi::GdkSurface, name: *const c_char, value: *const c_char);
}

/// Makes `window` the app `own` for the desktop: set once its surface exists, and again as it is shown, since a
/// compositor reads the ID where the window maps; and gives it its launcher's look of the app icon (App Icon sets all
/// three launchers at once: `crate::icons`).
pub fn group(window: &impl IsA<gtk::Window>, own: Own) {
    let id = own.app_id();
    let window = window.as_ref();
    crate::icons::show_in_window(window, own.launcher());
    let apply = {
        let id = id.clone();
        move |window: &gtk::Window| apply_to(window, &id)
    };
    if window.is_realized() {
        apply(window);
    }
    window.connect_realize(apply.clone());
    window.connect_map(apply);
}

fn apply_to(window: &gtk::Window, id: &str) {
    let Some(surface) = window.surface() else { return };
    let Ok(value) = CString::new(id) else { return };
    let display = surface.display().type_().name();
    if display == "GdkWaylandDisplay" {
        // The toplevel is the surface: GdkWaylandToplevel, which is a GdkToplevel.
        use glib::translate::ToGlibPtr;
        let Some(toplevel) = surface.dynamic_cast_ref::<gdk::Toplevel>() else { return };
        let pointer: *mut gdk::ffi::GdkToplevel = toplevel.to_glib_none().0;
        // SAFETY: GTK's own call on a live GdkWaylandToplevel, with a NUL-terminated string it copies.
        unsafe { gdk_wayland_toplevel_set_application_id(pointer, value.as_ptr()) };
    } else if display == "GdkX11Display" {
        use glib::translate::ToGlibPtr;
        let pointer: *mut gdk::ffi::GdkSurface = surface.to_glib_none().0;
        let name: &CStr = c"_GTK_APPLICATION_ID";
        // SAFETY: GTK's own call on a live X11 surface, with two NUL-terminated strings it copies.
        unsafe { gdk_x11_surface_set_utf8_property(pointer, name.as_ptr(), value.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_id_is_its_launchers_name() {
        assert_eq!(Own::Calendar.app_id(), format!("{}.Calendar", cera_linux::APP_ID));
        assert_eq!(Own::Contacts.app_id(), format!("{}.Contacts", cera_linux::APP_ID));
        // The launcher's file is `<id>.desktop` in a release.
        if !cfg!(debug_assertions) {
            assert_eq!(Own::Calendar.app_id(), "dev.hviid.Cera.Calendar");
        }
    }
}
