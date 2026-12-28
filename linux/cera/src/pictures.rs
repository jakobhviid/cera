//! Sender pictures in avatars (DESIGN.md, "Sender pictures"): the core says which picture a sender gets; this draws
//! it in a libadwaita avatar, with the verified mark on its corner for Proton's logo, and keeps what it drew for the
//! process so a row scrolled back into view does not ask again. Initials show until a picture comes, and stay when
//! none is allowed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::mail::MessageRow;
use cera_core::senders::{Lookalike, SenderPicture};
use gtk::{gdk, glib};

use crate::tasks;

/// How long "no picture" holds before the core is asked again: it may have been offline, or the message not yet
/// in the store.
const NOTHING_LIFE: Duration = Duration::from_secs(10 * 60);

/// What an avatar shows of a sender.
#[derive(Clone)]
pub struct Shown {
    pub texture: Option<gdk::Texture>,
    pub verified: bool,
    /// The known domain the sender's passes itself off as, and how (rule 3).
    pub lookalike: Option<Lookalike>,
}

/// What puts a picture in an avatar, once it comes.
type Waiting = Box<dyn FnOnce(&Shown)>;

enum State {
    Asking(Vec<Waiting>),
    Done(Shown, Instant),
}

/// What a look-up does next: put in what is kept, wait for the look-up under way, or ask the core.
enum Next {
    Now(Shown, Waiting),
    Wait,
    Ask,
}

thread_local! {
    static KEPT: RefCell<HashMap<String, State>> = RefCell::default();
    /// One texture for each picture, however many senders share it.
    static TEXTURES: RefCell<HashMap<u64, gdk::Texture>> = RefCell::default();
}

/// An avatar that can carry a sender's picture: the avatar, with the verified mark over its corner.
pub fn avatar(size: i32) -> gtk::Overlay {
    let avatar = adw::Avatar::builder().size(size).show_initials(true).build();
    let mark = gtk::Image::builder()
        .icon_name("object-select-symbolic")
        .pixel_size(10)
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .visible(false)
        .tooltip_text("Verified by Proton")
        .build();
    mark.add_css_class("cera-verified");
    mark.update_property(&[gtk::accessible::Property::Label("Verified by Proton")]);
    let overlay = gtk::Overlay::builder().child(&avatar).valign(gtk::Align::Center).build();
    overlay.add_overlay(&mark);
    overlay
}

/// Gives an [`avatar`] another size, its verified mark grown with it (12 at 40, 10 at 32).
pub fn set_size(overlay: &gtk::Overlay, size: i32) {
    let Some((avatar, mark)) = parts(overlay) else { return };
    avatar.set_size(size);
    mark.set_pixel_size(if size >= 40 { 12 } else { 10 });
}

/// The avatar and the mark of an [`avatar`].
fn parts(overlay: &gtk::Overlay) -> Option<(adw::Avatar, gtk::Image)> {
    let avatar = overlay.child()?.downcast::<adw::Avatar>().ok()?;
    let mark = overlay.last_child()?.downcast::<gtk::Image>().ok()?;
    Some((avatar, mark))
}

/// Shows only `name`'s initials in `overlay`.
pub fn initials(overlay: &gtk::Overlay, name: &str) {
    let Some((avatar, mark)) = parts(overlay) else { return };
    overlay.set_widget_name("");
    avatar.set_text(Some(name));
    avatar.set_custom_image(None::<&gdk::Texture>);
    mark.set_visible(false);
}

/// Shows `row`'s sender in `overlay`: `name`'s initials at once, the picture when the core gives one. `then` is told
/// what was shown, for a window to say a lookalike's warning beside it.
pub fn show(overlay: &gtk::Overlay, account: &Arc<OpenAccount>, row: &MessageRow, name: &str, then: impl Fn(&Shown) + 'static) {
    let Some((avatar, mark)) = parts(overlay) else { return };
    avatar.set_text(Some(name));
    let dark = adw::StyleManager::default().is_dark();
    let key = format!("{}/{}{}/{}/{dark}", account.user_id, if row.conversation { "c" } else { "m" }, row.id, row.from);
    // The overlay is reused for other rows as the list scrolls: a picture is put in only while it still shows this one.
    overlay.set_widget_name(&key);
    // Until the picture comes, the initials (a recycled avatar may still hold another sender's picture).
    avatar.set_custom_image(None::<&gdk::Texture>);
    mark.set_visible(false);
    let put: Waiting = {
        let (overlay, key) = (overlay.downgrade(), key.clone());
        Box::new(move |shown: &Shown| {
            let Some(overlay) = overlay.upgrade() else { return };
            if overlay.widget_name() != key {
                return;
            }
            avatar.set_custom_image(shown.texture.as_ref());
            mark.set_visible(shown.verified);
            then(shown);
        })
    };
    let next = KEPT.with_borrow_mut(|kept| match kept.get_mut(&key) {
        Some(State::Done(shown, at)) if shown.texture.is_some() || at.elapsed() < NOTHING_LIFE => {
            Next::Now(shown.clone(), put)
        }
        Some(State::Asking(waiting)) => {
            waiting.push(put);
            Next::Wait
        }
        _ => {
            kept.insert(key.clone(), State::Asking(vec![put]));
            Next::Ask
        }
    });
    match next {
        Next::Now(shown, put) => put(&shown),
        Next::Wait => {}
        Next::Ask => {
            let (account, row) = (Arc::clone(account), row.clone());
            tasks::run(async move { account.sender_picture(&row, dark).await }, move |picture| {
                let shown = match picture {
                    Ok(Some(picture)) => shown_of(picture),
                    // Not in the store yet, or the store would not say: initials, asked again later.
                    Ok(None) | Err(_) => Shown { texture: None, verified: false, lookalike: None },
                };
                let waiting = KEPT.with_borrow_mut(|kept| match kept.insert(key, State::Done(shown.clone(), Instant::now())) {
                    Some(State::Asking(waiting)) => waiting,
                    _ => Vec::new(),
                });
                for put in waiting {
                    put(&shown);
                }
            });
        }
    }
}

fn shown_of(picture: SenderPicture) -> Shown {
    let verified = picture.verified();
    let texture = picture.image.as_deref().and_then(texture_of);
    Shown { verified: verified && texture.is_some(), texture, lookalike: picture.lookalike }
}

/// The picture's texture, made once for the same bytes; none for bytes no image loader reads.
pub(crate) fn texture_of(bytes: &[u8]) -> Option<gdk::Texture> {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    let hash = hasher.finish();
    if let Some(texture) = TEXTURES.with_borrow(|textures| textures.get(&hash).cloned()) {
        return Some(texture);
    }
    let texture = gdk::Texture::from_bytes(&glib::Bytes::from(bytes)).ok()?;
    TEXTURES.with_borrow_mut(|textures| textures.insert(hash, texture.clone()));
    Some(texture)
}

/// Forgets the pictures shown, so each is asked of the core again: Show Sender Images changed (Preferences). A look-up
/// under way keeps its rows waiting.
pub fn forget() {
    KEPT.with_borrow_mut(|kept| kept.retain(|_, state| matches!(state, State::Asking(_))));
}

/// The words for a lookalike's warning: the core's, which say why.
pub fn lookalike_words(found: &Lookalike) -> String {
    found.words()
}

/// Whether two shown pictures say the same, for tests.
#[cfg(test)]
fn same(a: &Shown, b: &Shown) -> bool {
    a.verified == b.verified && a.lookalike == b.lookalike && a.texture.is_some() == b.texture.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lookalike_is_named_plainly() {
        let found = Lookalike { like: "paypal.com".into(), how: cera_core::senders::Likeness::Letters };
        assert_eq!(lookalike_words(&found), "This looks like paypal.com, but is not. Some of its letters only look the same.");
    }

    #[test]
    fn the_mark_needs_a_picture_drawn() {
        let unreadable = SenderPicture {
            image: Some(b"not a picture".to_vec()),
            source: cera_core::senders::Source::Certified,
            lookalike: None,
        };
        let shown = shown_of(unreadable);
        assert!(same(&shown, &Shown { texture: None, verified: false, lookalike: None }));
    }
}
