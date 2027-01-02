//! The delete actions drawn red (DESIGN.md, "Delete actions are red", maintainer, 2027-01-02, D-0135), as Discard Draft has
//! been since 2026-12-30: a button or icon of an act that deletes (Move to Trash, Delete, Delete Forever, Remove, Discard)
//! is grey at rest and libadwaita's destructive red on hover and keyboard focus. Which acts delete is the core's
//! (`cera_core::deleting`); this only draws it. The look is the style class `cera-discard` in `application.rs`.

use gtk::prelude::*;

/// The style class of a button that deletes.
pub const CLASS: &str = "cera-discard";

/// Draws `button` as a delete action where the core names the command or act `name` (`cmd:` prefix or none) as one.
pub fn mark(button: &impl IsA<gtk::Widget>, name: &str) {
    if cera_core::deleting::deletes(name) {
        button.add_css_class(CLASS);
    }
}

/// Draws `button` as a delete action: for a control the core's table does not name (a Remove beside a field), which is
/// a deleting act all the same.
pub fn always(button: &impl IsA<gtk::Widget>) {
    button.add_css_class(CLASS);
}
