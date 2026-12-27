//! The window switcher: three linked icon toggles, Mail, Calendar and Contacts, as the title of each sidebar's header
//! bar (DESIGN.md, "Moving between the windows"). The current window's toggle is on and inert; another's raises that
//! window, or opens it, through the application's action. It reads nothing from Proton.

use adw::prelude::*;

/// One of the three windows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Window {
    Mail,
    Calendar,
    Contacts,
}

impl Window {
    const ALL: [Window; 3] = [Window::Mail, Window::Calendar, Window::Contacts];

    fn title(self) -> &'static str {
        match self {
            Window::Mail => "Mail",
            Window::Calendar => "Calendar",
            Window::Contacts => "Contacts",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Window::Mail => "mail-unread-symbolic",
            Window::Calendar => "x-office-calendar-symbolic",
            Window::Contacts => "system-users-symbolic",
        }
    }

    /// The application action that raises or opens the window.
    fn action(self) -> &'static str {
        match self {
            Window::Mail => "app.mail",
            Window::Calendar => "app.calendar",
            Window::Contacts => "app.contacts",
        }
    }

    /// The command in the core's tables whose key the tooltip shows.
    fn tooltip(self) -> String {
        match self {
            Window::Mail => crate::tooltips::contacts("mail-window", self.title()),
            Window::Calendar => crate::tooltips::mail("calendar-window", self.title()),
            Window::Contacts => crate::tooltips::mail("contacts-window", self.title()),
        }
    }
}

/// The switcher for the window `current`: a new widget each call, since a widget has one parent.
pub fn new(current: Window) -> gtk::Box {
    let group = gtk::Box::builder().css_classes(["linked"]).valign(gtk::Align::Center).build();
    for window in Window::ALL {
        let here = window == current;
        let tooltip = window.tooltip();
        let button = gtk::ToggleButton::builder().icon_name(window.icon()).active(here).tooltip_text(&tooltip).build();
        let name = if here { format!("{tooltip}, current window") } else { tooltip };
        button.update_property(&[gtk::accessible::Property::Label(&name)]);
        button.connect_clicked(move |button| {
            if here {
                // Inert: the toggle stays on.
                button.set_active(true);
                return;
            }
            // A click's own event carries GNOME's permission to raise a window (the activation token), so the
            // action is activated from within it and the other window comes forward, with no "Cera is ready".
            button.set_active(false);
            let _ = button.activate_action(window.action(), None);
        });
        group.append(&button);
    }
    group
}
