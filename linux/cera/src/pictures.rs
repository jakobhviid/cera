//! Sender pictures in avatars (DESIGN.md, "Sender pictures"): the core says which picture a sender gets; this draws
//! it in a libadwaita avatar, with the verified mark on its corner for Proton's logo, and keeps what it drew for the
//! process so a row scrolled back into view does not ask again. Initials show until a picture comes, and stay when
//! none is allowed. A sender's contact photo is the card's that names them, in whichever open account has one (the mail's
//! own account first), so one person looks the same on every row of a merged list. Each account's contacts are followed
//! ([`follow_contacts`]): when they change (a contact's event, the fill's cards or the pictures on the web it keeps),
//! every sender shown is asked for again from the store, so a contact's photo that arrives after its rows were drawn
//! shows at once.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::mail::MessageRow;
use cera_core::picture_contrast::{self, Colour, Ink, Plate};
use cera_core::senders::{Lookalike, SenderPicture};
use gtk::{gdk, glib};

use crate::tasks;

/// How long "no picture" holds before the core is asked again: it may have been offline, or the message not yet
/// in the store.
const NOTHING_LIFE: Duration = cera_core::running::NO_PICTURE_LIFE;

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

/// What an avatar sits on, to tell whether its picture stands out there.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    /// A message list's row, in the list's colour.
    List,
    /// A conversation's message card.
    Card,
}

thread_local! {
    static KEPT: RefCell<HashMap<String, State>> = RefCell::default();
    /// One texture for each picture, however many senders share it.
    static TEXTURES: RefCell<HashMap<u64, gdk::Texture>> = RefCell::default();
    /// What each texture's pixels come to, by the texture's address; the texture is kept with it, so the address is
    /// never another texture's.
    static INKS: RefCell<HashMap<usize, (gdk::Texture, Option<Ink>)>> = RefCell::default();
    /// A texture drawn on a plate, for each texture and plate.
    static PLATED: RefCell<HashMap<(usize, Plate), gdk::Texture>> = RefCell::default();
    /// Each avatar showing a sender, by its overlay, and how to ask for its picture again ([`refresh`]).
    static LIVE: RefCell<HashMap<usize, Live>> = RefCell::default();
    /// The accounts whose contacts are followed, by the open account's address in memory.
    static FOLLOWED: RefCell<std::collections::HashSet<usize>> = RefCell::default();
    /// A refresh is due a moment after the contacts ring, so a burst asks once.
    static DUE: Cell<bool> = const { Cell::new(false) };
    /// The avatars that asked for what is kept for an address ([`show_held`]) and found nothing: Go To's rows and the
    /// person card, which ask the core nothing and so wait for a list or a head to draw the sender.
    static WAITING: RefCell<Vec<(glib::WeakRef<gtk::Overlay>, String)>> = const { RefCell::new(Vec::new()) };
}

/// How long after an account's contacts ring the senders shown are asked for again: a burst of changes (the fill
/// keeping a page of cards, Proton's refresh) asks once.
const SETTLE: Duration = Duration::from_millis(400);

/// An avatar showing a sender: the row it shows, and how to show it again.
struct Live {
    overlay: glib::WeakRef<gtk::Overlay>,
    key: String,
    again: Rc<dyn Fn()>,
}

/// How many avatars are followed before the gone ones are let go.
const LIVE_MOST: usize = 512;

/// An avatar that can carry a sender's picture: the avatar, with the verified mark over its corner. It redraws its
/// picture when the style turns light or dark, its plate (DESIGN.md, "Sender pictures") chosen again.
pub fn avatar(size: i32, ground: Ground) -> gtk::Overlay {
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
    if ground == Ground::Card {
        overlay.add_css_class("cera-on-card");
    }
    let style = adw::StyleManager::default();
    let weak = overlay.downgrade();
    let handler = Rc::new(Cell::new(Some(style.connect_dark_notify(move |_| {
        // After the style's own colours have changed.
        let weak = weak.clone();
        glib::idle_add_local_once(move || {
            if let Some(overlay) = weak.upgrade() {
                restyle(&overlay);
            }
        });
    }))));
    overlay.connect_destroy(move |_| {
        if let Some(handler) = handler.take() {
            style.disconnect(handler);
        }
    });
    overlay
}

/// Draws the picture `overlay` shows again, for the style it has now.
fn restyle(overlay: &gtk::Overlay) {
    let Some((avatar, _)) = parts(overlay) else { return };
    let key = overlay.widget_name();
    let texture = KEPT.with_borrow(|kept| match kept.get(key.as_str()) {
        Some(State::Done(shown, _)) => shown.texture.clone(),
        _ => None,
    });
    if let Some(texture) = texture {
        avatar.set_custom_image(Some(&fitted(&texture, ground(overlay))));
    }
}

/// The colour the avatar's picture must stand out on: its row's or card's ground at rest. A hovered or selected row
/// is not asked: a logo that stands out at rest keeps no plate in any state.
fn ground(overlay: &gtk::Overlay) -> Colour {
    #[allow(deprecated)]
    let named = |name: &str| overlay.style_context().lookup_color(name).map(|c| [f64::from(c.red()), f64::from(c.green()), f64::from(c.blue()), f64::from(c.alpha())]);
    let dark = adw::StyleManager::default().is_dark();
    let window = named("window_bg_color").unwrap_or(if dark { [0.14, 0.14, 0.14, 1.0] } else { [0.98, 0.98, 0.98, 1.0] });
    if overlay.has_css_class("cera-on-card") {
        // The card's colour is a veil over the window's.
        let card = named("card_bg_color").unwrap_or([window[0], window[1], window[2], 0.0]);
        mixed(window, card, card[3])
    } else {
        let list = named("sidebar_bg_color").unwrap_or(window);
        mixed(window, list, list[3])
    }
}

/// `under` with `over` at `amount` on top, as a colour.
fn mixed(under: [f64; 4], over: [f64; 4], amount: f64) -> Colour {
    [0, 1, 2].map(|i| under[i] * (1.0 - amount) + over[i] * amount)
}

/// `texture`, drawn on a plate when its logo would not stand out on the avatar's ground (3:1 at least, WCAG's floor
/// for what is not text): white behind a dark logo, dark behind a light one. `texture` itself when it stands out, or
/// brings a ground of its own. Reads only the picture, already kept.
fn fitted(texture: &gdk::Texture, ground: Colour) -> gdk::Texture {
    let id = texture.as_ptr() as usize;
    let ink = INKS.with_borrow_mut(|inks| {
        inks.entry(id).or_insert_with(|| (texture.clone(), pixels_of(texture).and_then(|(_, _, rgba)| Ink::of_rgba(&rgba)))).1
    });
    let Some(plate) = ink.and_then(|ink| picture_contrast::plate_for(ink, ground)) else { return texture.clone() };
    if let Some(done) = PLATED.with_borrow(|plated| plated.get(&(id, plate)).cloned()) {
        return done;
    }
    let Some((width, height, rgba)) = pixels_of(texture) else { return texture.clone() };
    let drawn = picture_contrast::on_plate(&rgba, plate);
    let made = gdk::MemoryTexture::new(width, height, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(drawn), width as usize * 4);
    let made: gdk::Texture = made.upcast();
    PLATED.with_borrow_mut(|plated| plated.insert((id, plate), made.clone()));
    made
}

/// A texture's width, height and pixels, four bytes each, not premultiplied, in rows with no padding.
fn pixels_of(texture: &gdk::Texture) -> Option<(i32, i32, Vec<u8>)> {
    let (width, height) = (texture.width(), texture.height());
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = downloader.download_bytes();
    let row = width as usize * 4;
    let mut rgba = Vec::with_capacity(row * height as usize);
    for y in 0..height as usize {
        rgba.extend_from_slice(bytes.get(y * stride..y * stride + row)?);
    }
    Some((width, height, rgba))
}

/// Gives an [`avatar`] another size, its verified mark sized by the core's `verified_mark_at` rule.
pub fn set_size(overlay: &gtk::Overlay, size: i32) {
    let Some((avatar, mark)) = parts(overlay) else { return };
    avatar.set_size(size);
    mark.set_pixel_size(cera_core::preferences::verified_mark_at(size));
}

/// The avatar and the mark of an [`avatar`].
fn parts(overlay: &gtk::Overlay) -> Option<(adw::Avatar, gtk::Image)> {
    let avatar = overlay.child()?.downcast::<adw::Avatar>().ok()?;
    let mark = overlay.last_child()?.downcast::<gtk::Image>().ok()?;
    Some((avatar, mark))
}

/// What an avatar with no one to name draws its colour from: libadwaita gives an avatar with no text a colour at
/// random each time, which would change as a list's rows are filled again.
const NO_ONE: &str = "no one";

/// Names the person in `avatar`: their initials, and the colour drawn from the name; with no name (a draft with no
/// recipient), the generic person picture in one steady colour, never initials of a placeholder.
fn name_avatar(avatar: &adw::Avatar, name: &str) {
    let name = cera_core::initials::avatar_name(name);
    let no_one = name.trim().is_empty();
    avatar.set_show_initials(!no_one);
    avatar.set_text(Some(if no_one { NO_ONE } else { &name }));
}

/// Shows only `name`'s initials in `overlay`.
pub fn initials(overlay: &gtk::Overlay, name: &str) {
    let Some((avatar, mark)) = parts(overlay) else { return };
    // Showing someone else (a row reused as a list scrolls): what it waited for is no longer its.
    WAITING.with_borrow_mut(|waiting| waiting.retain(|(waits, _)| waits.upgrade().is_some_and(|waits| waits != *overlay)));
    overlay.set_widget_name("");
    name_avatar(&avatar, name);
    avatar.set_custom_image(None::<&gdk::Texture>);
    mark.set_visible(false);
}

/// Names the person in `overlay` anew (a card renamed): the initials and the colour drawn from the name, the picture
/// shown kept.
pub fn rename(overlay: &gtk::Overlay, name: &str) {
    if let Some((avatar, _)) = parts(overlay) {
        name_avatar(&avatar, name);
    }
}

/// Shows `row`'s sender in `overlay`: `name`'s initials at once, the picture when the core gives one. `then` is told
/// what was shown, for a window to say a lookalike's warning beside it.
pub fn show(overlay: &gtk::Overlay, account: &Arc<OpenAccount>, row: &MessageRow, name: &str, then: impl Fn(&Shown) + 'static) {
    show_with(overlay, account, row, name, Rc::new(then));
}

fn show_with(overlay: &gtk::Overlay, account: &Arc<OpenAccount>, row: &MessageRow, name: &str, then: Rc<dyn Fn(&Shown)>) {
    let Some((avatar, mark)) = parts(overlay) else { return };
    name_avatar(&avatar, name);
    let dark = adw::StyleManager::default().is_dark();
    let key = format!("{}/{}{}/{}/{dark}", account.user_id, if row.conversation { "c" } else { "m" }, row.id, row.from);
    // The overlay is reused for other rows as the list scrolls: a picture is put in only while it still shows this one.
    let same = overlay.widget_name() == key;
    overlay.set_widget_name(&key);
    follow(overlay, &key, account, row, name, &then);
    // The contacts of every open account: a card in another account gives the picture as it gives the name.
    let among = crate::card_names::accounts();
    follow_contacts(account);
    for other in &among {
        follow_contacts(other);
    }
    // Until the picture comes, the initials (a recycled avatar may still hold another sender's picture); the same
    // sender asked for again keeps what it shows until the answer, so nothing flickers.
    if !same {
        avatar.set_custom_image(None::<&gdk::Texture>);
        mark.set_visible(false);
    }
    let put: Waiting = {
        let (overlay, key) = (overlay.downgrade(), key.clone());
        Box::new(move |shown: &Shown| {
            let Some(overlay) = overlay.upgrade() else { return };
            if overlay.widget_name() != key {
                return;
            }
            avatar.set_custom_image(shown.texture.as_ref().map(|texture| fitted(texture, ground(&overlay))).as_ref());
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
            // The account chosen in Save Contacts In gives the card's photo before the one the mail came to.
            let save_in = crate::settings::get().save_contacts_in;
            tasks::run(async move { account.sender_picture_in(&row, dark, &among, save_in.as_deref()).await }, move |picture| {
                let shown = match picture {
                    Ok(Some(picture)) => shown_of(picture),
                    // Not in the store yet, or the store would not say: initials, asked again later.
                    Ok(None) | Err(_) => Shown { texture: None, verified: false, lookalike: None },
                };
                let waiting = KEPT.with_borrow_mut(|kept| match kept.insert(key.clone(), State::Done(shown.clone(), Instant::now())) {
                    Some(State::Asking(waiting)) => waiting,
                    _ => Vec::new(),
                });
                for put in waiting {
                    put(&shown);
                }
                if shown.texture.is_some() {
                    kept_for(&sender_of(&key));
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

/// The sender's address in the key of a kept picture (see [`show_with`]).
fn sender_of(key: &str) -> String {
    key.rsplit('/').nth(1).unwrap_or_default().to_owned()
}

/// Whether the key of a kept picture (account, message, sender, style: see [`show_with`]) is `address`'s in the style
/// `dark`.
fn key_is(key: &str, address: &str, dark: bool) -> bool {
    let mut parts = key.rsplitn(3, '/');
    let (Some(style), Some(from)) = (parts.next(), parts.next()) else { return false };
    style == dark.to_string() && !from.is_empty() && from.eq_ignore_ascii_case(address.trim())
}

/// The picture already kept for the sender `address` (the newest, in the style now): what a list or a head drew for
/// them, with a picture. Reads this process's memory alone and asks the core nothing, so a window that must not ask
/// (Go To's rows and its person card) shows a sender's logo or picture only once somewhere else has drawn it.
pub fn held(address: &str) -> Option<Shown> {
    let dark = adw::StyleManager::default().is_dark();
    KEPT.with_borrow(|kept| {
        kept.iter()
            .filter_map(|(key, state)| match state {
                State::Done(shown, at) if shown.texture.is_some() && key_is(key, address, dark) => Some((*at, shown)),
                _ => None,
            })
            .max_by_key(|(at, _)| *at)
            .map(|(_, shown)| shown.clone())
    })
}

/// Puts in `overlay` what is kept for `address` ([`held`]), asking nothing; whether there was a picture. The avatar
/// keeps its initials otherwise.
pub fn show_held(overlay: &gtk::Overlay, address: &str) -> bool {
    if put_held(overlay, address) {
        return true;
    }
    // None kept yet: the avatar shows its initials, and takes the picture the moment a list or a head keeps one for
    // the address ([`kept_for`]), so a row drawn before the picture was kept shows it once kept.
    WAITING.with_borrow_mut(|waiting| {
        waiting.retain(|(waits, _)| waits.upgrade().is_some_and(|waits| waits != *overlay));
        waiting.push((overlay.downgrade(), address.trim().to_lowercase()));
    });
    false
}

/// Puts in `overlay` the picture read by address from what the sender pictures keep (`cera_core::senders::kept_picture`,
/// D-0115): the contact's photo, else by the Mail list's rules the kept logo, website icon or Gravatar picture. The core
/// reads the stores and what is kept and asks Proton nothing, so a person looks the same in a recipient's or a
/// mention's row as in the list, whether or not the list drew them this run; the avatar keeps its initials where there
/// is none, and a picture put in meanwhile stays.
pub fn show_kept(overlay: &gtk::Overlay, address: &str) {
    let accounts = crate::one_list::open_accounts();
    if accounts.is_empty() || address.trim().is_empty() {
        return;
    }
    let save_in = crate::settings::get().save_contacts_in;
    let dark = adw::StyleManager::default().is_dark();
    let address = address.trim().to_lowercase();
    let weak = overlay.downgrade();
    tasks::run(
        async move { cera_core::senders::kept_picture(&accounts, &address, dark, save_in.as_deref()).await },
        move |bytes: Option<Vec<u8>>| {
            let (Some(overlay), Some(texture)) = (weak.upgrade(), bytes.as_deref().and_then(texture_of)) else { return };
            if let Some((avatar, _)) = parts(&overlay)
                && avatar.custom_image().is_none()
            {
                avatar.set_custom_image(Some(&fitted(&texture, ground(&overlay))));
            }
        },
    );
}

/// What [`show_held`] does once a picture is kept: puts it in `overlay`; whether there was one.
fn put_held(overlay: &gtk::Overlay, address: &str) -> bool {
    let (Some((avatar, mark)), Some(shown)) = (parts(overlay), held(address)) else { return false };
    let Some(texture) = &shown.texture else { return false };
    avatar.set_custom_image(Some(&fitted(texture, ground(overlay))));
    mark.set_visible(shown.verified);
    true
}

/// A picture was kept for the sender `address`: the avatars waiting for it ([`show_held`]) show it, unless they show a
/// picture already (a contact's photo put in meanwhile stays), and wait no more.
fn kept_for(address: &str) {
    let address = address.trim().to_lowercase();
    let due: Vec<gtk::Overlay> = WAITING.with_borrow_mut(|waiting| {
        waiting.retain(|(overlay, _)| overlay.upgrade().is_some());
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(waiting).into_iter().partition(|(_, waits)| *waits == address);
        *waiting = rest;
        due.into_iter().filter_map(|(overlay, _)| overlay.upgrade()).collect()
    });
    for overlay in due {
        if parts(&overlay).is_some_and(|(avatar, _)| avatar.custom_image().is_none()) {
            put_held(&overlay, &address);
        }
    }
}

/// Forgets the pictures shown, so each is asked of the core again: Show Sender Images changed (Preferences). A look-up
/// under way keeps its rows waiting.
pub fn forget() {
    KEPT.with_borrow_mut(|kept| kept.retain(|_, state| matches!(state, State::Asking(_))));
}

/// Follows `overlay` while it shows `key`, so [`refresh`] can show its sender again in place.
fn follow(overlay: &gtk::Overlay, key: &str, account: &Arc<OpenAccount>, row: &MessageRow, name: &str, then: &Rc<dyn Fn(&Shown)>) {
    let again: Rc<dyn Fn()> = {
        let (weak, account, row, name, then) = (overlay.downgrade(), Arc::clone(account), row.clone(), name.to_owned(), Rc::clone(then));
        Rc::new(move || {
            if let Some(overlay) = weak.upgrade() {
                show_with(&overlay, &account, &row, &name, Rc::clone(&then));
            }
        })
    };
    LIVE.with_borrow_mut(|live| {
        if live.len() >= LIVE_MOST {
            live.retain(|_, each| each.overlay.upgrade().is_some_and(|overlay| overlay.widget_name() == each.key));
        }
        let at = overlay.as_ptr() as usize;
        live.insert(at, Live { overlay: overlay.downgrade(), key: key.to_owned(), again });
    });
}

/// Asks the core again for every sender's picture shown now, and shows each in place: new pictures were kept (from
/// Gravatar and Libravatar), or turned off. Reads what the core keeps; the list is not listed again.
pub fn refresh() {
    forget();
    let again: Vec<Rc<dyn Fn()>> = LIVE.with_borrow_mut(|live| {
        live.retain(|_, each| each.overlay.upgrade().is_some_and(|overlay| overlay.widget_name() == each.key));
        live.values().map(|each| Rc::clone(&each.again)).collect()
    });
    for again in again {
        again();
    }
}

/// Follows `account`'s contacts, once for each open account: when they change, the core forgets what it read of them
/// and every sender shown is asked for again ([`refresh`]), from the store alone.
fn follow_contacts(account: &Arc<OpenAccount>) {
    let at = Arc::as_ptr(account) as usize;
    if !FOLLOWED.with_borrow_mut(|followed| followed.insert(at)) {
        return;
    }
    let (sender, receiver) = async_channel::unbounded::<()>();
    let watching = Arc::clone(account);
    tasks::runtime().spawn(async move {
        let Ok(mut watch) = watching.watch_contacts().await else { return };
        drop(watching);
        loop {
            if !watch.next().await || sender.send(()).await.is_err() {
                break;
            }
        }
    });
    let held = Arc::downgrade(account);
    glib::spawn_future_local(async move {
        while receiver.recv().await.is_ok() {
            let Some(account) = held.upgrade() else { break };
            account.contacts_changed();
            refresh_soon();
        }
        FOLLOWED.with_borrow_mut(|followed| followed.remove(&at));
    });
}

/// Asks again for every sender shown a moment from now, once for a burst.
pub(crate) fn refresh_soon() {
    if DUE.with(|due| due.replace(true)) {
        return;
    }
    glib::timeout_add_local_once(SETTLE, || {
        DUE.with(|due| due.set(false));
        refresh();
    });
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

    /// The letters a label inside `widget` shows, as libadwaita's avatar draws its initials in one.
    fn drawn(widget: &gtk::Widget) -> Option<String> {
        if let Some(label) = widget.downcast_ref::<gtk::Label>()
            && widget.is_visible()
            && !label.label().is_empty()
        {
            return Some(label.label().to_string());
        }
        std::iter::successors(widget.first_child(), |child| child.next_sibling()).find_map(|child| drawn(&child))
    }

    /// The list, the head, Contacts and the sidebar draw a person's initials by `cera_core::initials`: "Jakob Hviid,
    /// PhD" is "JH" in the head too, never its last word's "P" (seen 2026-12-29).
    #[test]
    fn an_avatar_draws_the_cores_initials() {
        crate::gtk_test::run("an_avatar_draws_the_cores_initials", || {
            for name in ["Jakob Hviid, PhD", "Jakob Hviid", "Dr. Jane Doe (Work)", "Proton"] {
                let overlay = avatar(40, Ground::Card);
                initials(&overlay, name);
                let shown = drawn(overlay.upcast_ref()).unwrap_or_default();
                assert_eq!(shown, cera_core::initials::initials(name), "{name}");
            }
        });
    }

    /// A kept picture is found by the sender's address in the style now, the key's account and message parts being
    /// anything (an account's ID may hold a slash), and never by another sender's or the other style's.
    #[test]
    fn a_kept_picture_is_found_by_its_senders_address() {
        assert!(key_is("user/m12/Anna@Example.org/false", "anna@example.org", false));
        assert!(key_is("us/er/c7/anna@example.org/true", " anna@example.org ", true));
        assert!(!key_is("user/m12/anna@example.org/true", "anna@example.org", false), "the other style");
        assert!(!key_is("user/m12/bo@example.org/false", "anna@example.org", false));
        assert!(!key_is("false", "", false));
    }

    /// Go To asks nothing: what it shows of a sender is what the lists kept, found by their address.
    #[test]
    fn the_kept_picture_for_an_address_is_shown_with_no_question() {
        crate::gtk_test::run("the_kept_picture_for_an_address_is_shown_with_no_question", || {
            let dark = adw::StyleManager::default().is_dark();
            let overlay = avatar(32, Ground::List);
            initials(&overlay, "Shop");
            assert!(!show_held(&overlay, "news@shop.dk"), "nothing kept: initials");
            let blue = logo([0x35, 0x84, 0xe4]);
            KEPT.with_borrow_mut(|kept| {
                kept.insert(format!("u/m1/news@shop.dk/{dark}"), State::Done(Shown { texture: Some(blue.clone()), verified: true, lookalike: None }, Instant::now()));
                kept.insert(format!("u/m2/none@shop.dk/{dark}"), State::Done(Shown { texture: None, verified: false, lookalike: None }, Instant::now()));
            });
            assert!(show_held(&overlay, "NEWS@shop.dk"));
            let (picture, mark) = parts(&overlay).expect("the avatar");
            assert!(picture.custom_image().is_some());
            assert!(mark.is_visible(), "Proton's mark goes with its logo");
            assert!(!show_held(&overlay, "none@shop.dk"), "a sender with no picture shows initials");
            KEPT.with_borrow_mut(|kept| kept.clear());
        });
    }

    /// A person's row or card drawn before a list kept the sender's picture shows it once kept, and a photo already in
    /// it stays.
    #[test]
    fn a_row_drawn_before_its_picture_was_kept_shows_it_once_kept() {
        crate::gtk_test::run("a_row_drawn_before_its_picture_was_kept_shows_it_once_kept", || {
            assert_eq!(sender_of("us/er/m12/Anna@Example.org/false"), "Anna@Example.org");
            let dark = adw::StyleManager::default().is_dark();
            let waiting = avatar(32, Ground::List);
            let (has_photo, other) = (avatar(32, Ground::List), avatar(32, Ground::List));
            for overlay in [&waiting, &has_photo, &other] {
                initials(overlay, "Shop");
            }
            assert!(!show_held(&waiting, "News@shop.dk"));
            assert!(!show_held(&has_photo, "news@shop.dk"));
            assert!(!show_held(&other, "other@shop.dk"));
            let photo = logo([0xe0, 0x1b, 0x24]);
            parts(&has_photo).expect("the avatar").0.set_custom_image(Some(&photo));
            let blue = logo([0x35, 0x84, 0xe4]);
            KEPT.with_borrow_mut(|kept| {
                kept.insert(format!("u/m1/news@shop.dk/{dark}"), State::Done(Shown { texture: Some(blue.clone()), verified: false, lookalike: None }, Instant::now()));
            });
            kept_for("news@shop.dk");
            assert!(parts(&waiting).expect("the avatar").0.custom_image().is_some(), "the picture shows once kept");
            assert_eq!(parts(&has_photo).expect("the avatar").0.custom_image(), Some(photo.upcast()), "a photo put in meanwhile stays");
            assert!(parts(&other).expect("the avatar").0.custom_image().is_none(), "another sender's picture is not its");
            // Shown for someone else, a row waits for nothing more.
            initials(&other, "Other");
            assert!(WAITING.with_borrow(|waiting| waiting.iter().all(|(waits, _)| waits.upgrade().is_none_or(|waits| waits != other))));
            KEPT.with_borrow_mut(|kept| kept.clear());
        });
    }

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

    /// A 10 by 10 picture: a 4 by 10 mark in `colour`, solid, on nothing.
    fn logo(colour: [u8; 3]) -> gdk::Texture {
        let pixels: Vec<u8> = (0..100).flat_map(|i| if i % 10 < 4 { [colour[0], colour[1], colour[2], 255] } else { [0, 0, 0, 0] }).collect();
        gdk::MemoryTexture::new(10, 10, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(pixels), 40).upcast()
    }

    /// The pixel at the left (`0`) or the right (`9`) of the top row.
    fn pixel(texture: &gdk::Texture, x: usize) -> [u8; 4] {
        let (_, _, rgba) = pixels_of(texture).expect("pixels");
        [rgba[x * 4], rgba[x * 4 + 1], rgba[x * 4 + 2], rgba[x * 4 + 3]]
    }

    #[test]
    fn a_black_logo_on_a_dark_ground_is_drawn_on_white_and_a_white_one_on_a_light_ground_on_dark() {
        crate::gtk_test::run("a_transparent_logo_gets_a_plate_where_it_would_vanish", || {
            let dark = [0.14, 0.14, 0.14];
            let light = [0.98, 0.98, 0.98];
            let black = logo([0, 0, 0]);
            let on_white = fitted(&black, dark);
            assert_eq!(pixel(&on_white, 0), [0, 0, 0, 255], "the logo stays");
            assert_eq!(pixel(&on_white, 9), [255, 255, 255, 255], "the plate where it is clear");
            // The same picture on a light ground stands out already: the very texture, untouched.
            assert_eq!(fitted(&black, light), black);
            let white = logo([255, 255, 255]);
            let on_dark = fitted(&white, light);
            assert_eq!(pixel(&on_dark, 0), [255, 255, 255, 255]);
            assert_eq!(pixel(&on_dark, 9), [0x30, 0x30, 0x30, 255]);
            assert_eq!(fitted(&white, dark), white);
            // A colour with enough contrast on both is never plated, and the plated texture is made once.
            let blue = logo([0x35, 0x84, 0xe4]);
            assert_eq!(fitted(&blue, dark), blue);
            assert_eq!(fitted(&blue, light), blue);
            assert_eq!(fitted(&black, dark), on_white);
        });
    }

    #[test]
    fn the_ground_follows_the_style_and_the_avatar_redraws_when_it_changes() {
        crate::gtk_test::run("the_plate_is_chosen_again_when_the_style_changes", || {
            let style = adw::StyleManager::default();
            let overlay = avatar(32, Ground::List);
            let black = logo([0, 0, 0]);
            let (picture, _) = parts(&overlay).expect("the avatar");
            overlay.set_widget_name("a-row");
            KEPT.with_borrow_mut(|kept| {
                kept.insert("a-row".into(), State::Done(Shown { texture: Some(black.clone()), verified: false, lookalike: None }, Instant::now()));
            });
            let blue = logo([0x35, 0x84, 0xe4]);
            style.set_color_scheme(adw::ColorScheme::ForceDark);
            assert!(style.is_dark());
            assert_eq!(fitted(&blue, ground(&overlay)), blue, "the accent blue stands out on the dark list");
            picture.set_custom_image(Some(&fitted(&black, ground(&overlay))));
            let plated = picture.custom_image().expect("a picture");
            assert_ne!(plated, black, "black on the dark style sits on a plate");
            style.set_color_scheme(adw::ColorScheme::ForceLight);
            assert_eq!(fitted(&blue, ground(&overlay)), blue, "and on the light list");
            restyle(&overlay);
            assert_eq!(picture.custom_image().expect("a picture"), black, "black on the light style needs none");
            style.set_color_scheme(adw::ColorScheme::Default);
        });
    }
}
