//! Spelling in the composer (DESIGN.md, "The composer"; ARCHITECTURE.md, "Linux"): libspelling, GNOME's spell
//! checker, over a GtkSourceView, the text view it needs; copied from Vox Nubis (`linux/vox-nubis/src/spelling.rs`),
//! its settings left out until Cera's Settings window. Misspelt words are underlined, and the text view's menu has
//! the corrections, Add to Dictionary, Ignore, the languages and Check Spelling, in libspelling's own words. The
//! language follows the system's until one is chosen in the menu, which is then kept (`keep_language`).
//!
//! Both libraries are looked up when the first composer is made (`dlopen`), not linked: the release tarball then runs
//! where the system lacks them (KDE Plasma without GNOME's text editor, say), with GTK's own text view and no spell
//! checking. The Flatpak would carry libspelling beside its runtime's GtkSourceView.

use gtk::glib::translate::{from_glib, from_glib_full, from_glib_none, ToGlibPtr};
use gtk::glib::{self, gobject_ffi};
use gtk::prelude::*;
use gtk::{gio, gio::ffi as gio_ffi};
use std::ffi::CStr;
use std::sync::OnceLock;

/// The tag libspelling leaves alone (GtkSourceView's name for its languages' `no-spell-check` class): the composer
/// puts its kept blocks under it, as the person did not write them.
pub const UNCHECKED_TAG: &str = "gtksourceview:context-classes:no-spell-check";
/// libspelling's library by its soname: 0.4 (GNOME 47 on) is `.so.2`, older releases `.so.1`, with the calls used here.
const SONAMES: [&CStr; 2] = [c"libspelling-1.so.2", c"libspelling-1.so.1"];

type Object = *mut gobject_ffi::GObject;

/// The calls used from libspelling and GtkSourceView, found in the loaded library.
struct Library {
    view: glib::Type,
    default_checker: unsafe extern "C" fn() -> Object,
    adapter_new: unsafe extern "C" fn(Object, Object) -> Object,
    set_enabled: unsafe extern "C" fn(Object, glib::ffi::gboolean),
    menu_model: unsafe extern "C" fn(Object) -> *mut gio_ffi::GMenuModel,
    update_corrections: unsafe extern "C" fn(Object),
    /// Whether the system has a dictionary for a language (`spelling_provider_supports_language` of the default
    /// provider); none in a libspelling that lacks the calls, where a language kept is taken as it is.
    supports: Option<Supports>,
}

/// The default provider's `supports_language`, with the provider.
struct Supports {
    provider: unsafe extern "C" fn() -> Object,
    supports: unsafe extern "C" fn(Object, *const libc::c_char) -> glib::ffi::gboolean,
}

static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();

fn library() -> Option<&'static Library> {
    LIBRARY.get_or_init(load).as_ref()
}

fn load() -> Option<Library> {
    // SAFETY: the library is loaded once and never unloaded; each symbol is cast to its signature in libspelling's
    // and GtkSourceView's headers, and looked up in the library and those it loaded.
    unsafe {
        let handle = SONAMES.iter().map(|name| libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL)).find(|handle| !handle.is_null())?;
        let symbol = |name: &CStr| {
            let found = libc::dlsym(handle, name.as_ptr());
            (!found.is_null()).then_some(found)
        };
        let source_init = symbol(c"gtk_source_init")?;
        let spelling_init = symbol(c"spelling_init");
        let view_type = symbol(c"gtk_source_view_get_type")?;
        let library = Library {
            view: glib::Type::INVALID,
            default_checker: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn() -> Object>(symbol(c"spelling_checker_get_default")?),
            adapter_new: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(Object, Object) -> Object>(symbol(c"spelling_text_buffer_adapter_new")?),
            set_enabled: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(Object, glib::ffi::gboolean)>(symbol(c"spelling_text_buffer_adapter_set_enabled")?),
            menu_model: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(Object) -> *mut gio_ffi::GMenuModel>(symbol(c"spelling_text_buffer_adapter_get_menu_model")?),
            update_corrections: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(Object)>(symbol(c"spelling_text_buffer_adapter_update_corrections")?),
            supports: symbol(c"spelling_provider_get_default").zip(symbol(c"spelling_provider_supports_language")).map(|(provider, supports)| Supports {
                provider: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn() -> Object>(provider),
                supports: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(Object, *const libc::c_char) -> glib::ffi::gboolean>(supports),
            }),
        };
        std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn()>(source_init)();
        if let Some(spelling_init) = spelling_init {
            std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn()>(spelling_init)();
        }
        let view: glib::Type = from_glib(std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn() -> glib::ffi::GType>(view_type)());
        view.is_a(gtk::TextView::static_type()).then_some(Library { view, ..library })
    }
}

/// A text view to check: a GtkSourceView where libspelling is there, set up as plain text (no colour scheme,
/// no brackets lit, Tab never indenting), else GTK's own text view.
pub fn text_view() -> gtk::TextView {
    let Some(library) = library() else { return gtk::TextView::new() };
    let view = glib::Object::with_type(library.view).downcast::<gtk::TextView>().expect("a GtkSourceView is a GtkTextView");
    view.set_property("indent-on-tab", false);
    let buffer = view.buffer();
    buffer.set_property("highlight-syntax", false);
    buffer.set_property("highlight-matching-brackets", false);
    // No colour scheme: the text view's colours stay libadwaita's, light and dark.
    if let Some(scheme) = buffer.find_property("style-scheme") {
        buffer.set_property_from_value("style-scheme", &glib::Value::from_type(scheme.value_type()));
    }
    view
}

/// A text view a message is typed in (the composer, Scheduled Messages' editor): [`text_view`], wrapping at words,
/// Tab moving on, with `margin` pixels inside its edges.
pub fn message_view(margin: i32) -> gtk::TextView {
    let view = text_view();
    view.set_wrap_mode(gtk::WrapMode::WordChar);
    view.set_accepts_tab(false);
    view.set_top_margin(margin);
    view.set_bottom_margin(margin);
    view.set_left_margin(margin);
    view.set_right_margin(margin);
    view
}

/// libspelling's checker on a text view made by [`text_view`].
pub struct Spelling {
    adapter: glib::Object,
}

impl Spelling {
    /// The checker on `view`, with its menu and actions, on, in libspelling's choice of language. `None` where the
    /// view is GTK's own (no libspelling here).
    pub fn attach(view: &gtk::TextView) -> Option<Spelling> {
        let library = library()?;
        if !view.type_().is_a(library.view) {
            return None;
        }
        let buffer = view.buffer();
        if buffer.tag_table().lookup(UNCHECKED_TAG).is_none() {
            buffer.create_tag(Some(UNCHECKED_TAG), &[]);
        }
        // SAFETY: the buffer is a GtkSourceBuffer (a GtkSourceView's own); the default checker is libspelling's,
        // not owned here; the adapter comes back owned.
        let adapter: glib::Object = unsafe {
            let checker = (library.default_checker)();
            if checker.is_null() {
                return None;
            }
            let buffer_pointer: *mut gtk::ffi::GtkTextBuffer = buffer.to_glib_none().0;
            let adapter = (library.adapter_new)(buffer_pointer.cast(), checker);
            if adapter.is_null() {
                return None;
            }
            from_glib_full(adapter)
        };
        let spelling = Spelling { adapter };
        spelling.set_enabled(true);
        spelling.keep_language();
        // SAFETY: the adapter's menu, owned by it, which lives as long as the view holds its actions.
        let menu: gio::MenuModel = unsafe { from_glib_none((library.menu_model)(spelling.pointer())) };
        view.set_extra_menu(Some(&menu));
        if let Some(actions) = spelling.adapter.dynamic_cast_ref::<gio::ActionGroup>() {
            view.insert_action_group("spelling", Some(actions));
        }
        // A right click puts the caret on the word clicked, unless it is in the selection, so the menu's corrections
        // are that word's: GTK's text view opens its menu where the caret was, as GNOME's Text Editor does here too.
        let click = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_SECONDARY).propagation_phase(gtk::PropagationPhase::Capture).build();
        let adapter = spelling.adapter.downgrade();
        click.connect_pressed(move |click, presses, x, y| {
            let (Some(view), Some(adapter)) = (click.widget().and_downcast::<gtk::TextView>(), adapter.upgrade()) else { return };
            if presses != 1 {
                return;
            }
            let (buffer_x, buffer_y) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
            let Some(clicked) = view.iter_at_location(buffer_x, buffer_y) else { return };
            let buffer = view.buffer();
            let in_selection = buffer.selection_bounds().is_some_and(|(start, end)| clicked.in_range(&start, &end) || clicked == end);
            if !in_selection {
                buffer.place_cursor(&clicked);
            }
            Spelling { adapter }.update_corrections();
        });
        view.add_controller(click);
        Some(spelling)
    }

    /// The language chosen in the menu is kept for every composer and every run (the choice, not the system's: a
    /// language the person never changed follows the system's). A kept language the system has no dictionary for any
    /// more is dropped, and the system's is used.
    fn keep_language(&self) {
        // The menu's Languages sets the checker's language, which every composer shares: kept once for the run.
        thread_local! {
            static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        if DONE.replace(true) {
            return;
        }
        let Some(checker) = self.adapter.property::<Option<glib::Object>>("checker") else { return };
        if checker.find_property("language").is_none() {
            return;
        }
        let system: Option<String> = checker.property("language");
        if let Some(kept) = super::remembered().spelling_language {
            if self.has_dictionary(&kept) {
                checker.set_property("language", &kept);
            } else {
                super::remember(|remembered| remembered.spelling_language = None);
            }
        }
        // Changed in the menu from now on: kept unless it is the system's own.
        checker.connect_notify_local(Some("language"), move |checker, _| {
            let chosen: Option<String> = checker.property("language");
            if chosen.is_some() {
                super::remember(|remembered| remembered.spelling_language = cera_core::composer::remembered::spelling_kept(chosen.clone(), system.clone()));
            }
        });
    }

    /// Whether the system has a dictionary for `language`; yes where libspelling cannot say.
    fn has_dictionary(&self, language: &str) -> bool {
        let Some(supports) = library().and_then(|library| library.supports.as_ref()) else { return true };
        let Ok(code) = std::ffi::CString::new(language) else { return false };
        // SAFETY: the default provider is libspelling's, owned by it; the language is a NUL-ended string that lives
        // through the call.
        unsafe {
            let provider = (supports.provider)();
            provider.is_null() || (supports.supports)(provider, code.as_ptr()) != 0
        }
    }

    fn pointer(&self) -> Object {
        self.adapter.to_glib_none().0
    }

    /// The menu's corrections for the word at the caret, now rather than after libspelling's pause.
    fn update_corrections(&self) {
        if let Some(library) = library() {
            // SAFETY: the adapter is libspelling's, alive while `self` is.
            unsafe { (library.update_corrections)(self.pointer()) }
        }
    }

    /// Spelling checked, or not (Check Spelling in the menu).
    fn set_enabled(&self, enabled: bool) {
        if let Some(library) = library() {
            // SAFETY: the adapter is libspelling's, alive while `self` is.
            unsafe { (library.set_enabled)(self.pointer(), enabled.into()) }
        }
    }
}
