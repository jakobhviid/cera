//! A video or a sound file played in the preview (DESIGN.md, "Attachments, built on GNOME"): its picture, and under it
//! play and pause, the timeline, the time and the volume, from the mouse and the keyboard. The player is
//! [`crate::preview_player`] (GStreamer, Vox Nubis's), over the file's bytes in memory; it is stopped and dropped when the
//! dialog closes. A codec the system lacks is said in words (which part, as GStreamer names it), with Open and Save in
//! the dialog's bar as for any file with no preview.
//!
//! Keys: Space plays or pauses (the button has the focus when it opens), Left and Right step five seconds, Up and Down
//! the volume; Escape closes the dialog. They are in `docs/shortcuts.md`, "Attachment preview".

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::preview::status;
use crate::preview_player::{Failure, Frame, FrameFormat, Pictures, Player, Source, Status};

/// How far Left and Right step.
const STEP: Duration = Duration::from_secs(5);
/// How far Up and Down move the volume.
const VOLUME_STEP: f64 = 0.05;

/// The player's parts that change.
struct Shown {
    name: String,
    stack: gtk::Stack,
    picture: gtk::Picture,
    /// Around the picture, at the shape it is shown at (its pixels are not always square).
    frame: gtk::AspectFrame,
    banner: adw::Banner,
    play: gtk::Button,
    position: gtk::Label,
    length: gtk::Label,
    timeline: gtk::Scale,
    volume: gtk::Scale,
    mute: gtk::ToggleButton,
    volume_button: gtk::MenuButton,
    player: RefCell<Option<Player>>,
    duration: Cell<Option<Duration>>,
    /// The player failed or lacks a part: the problem is shown in its place, and nothing more is read of it.
    problem: Cell<bool>,
}

/// `seconds` as the player says times: "1:05", "12:03", "1:02:03".
pub fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The volume's icon for its level.
fn volume_icon(volume: f64, muted: bool) -> &'static str {
    if muted || volume <= 0.0 {
        "audio-volume-muted-symbolic"
    } else if volume < 0.34 {
        "audio-volume-low-symbolic"
    } else if volume < 0.67 {
        "audio-volume-medium-symbolic"
    } else {
        "audio-volume-high-symbolic"
    }
}

/// The view of the file `data` as a video (`sound` false) or a sound, stopped and dropped with `dialog`, and the widget
/// that takes the focus once the view is in the dialog (the Play button, so that Space plays and pauses rather than
/// pressing Open, which has the focus first).
pub fn view(dialog: &adw::Dialog, name: &str, sound: bool, data: Vec<u8>) -> (gtk::Widget, Option<gtk::Widget>) {
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).hexpand(true).vexpand(true).build();
    picture.add_css_class("card");
    let frame = gtk::AspectFrame::builder().child(&picture).ratio(16.0 / 9.0).obey_child(false).hexpand(true).vexpand(true).build();
    let stage = gtk::Overlay::builder().child(&frame).vexpand(true).build();
    if sound {
        let icon = gtk::Image::builder().icon_name("audio-x-generic-symbolic").pixel_size(96).halign(gtk::Align::Center).valign(gtk::Align::Center).css_classes(["dim-label"]).build();
        stage.add_overlay(&icon);
    }

    let play = gtk::Button::builder().icon_name("media-playback-start-symbolic").tooltip_text("Play").css_classes(["flat", "circular"]).build();
    let position = gtk::Label::builder().label("0:00").css_classes(["numeric", "caption"]).build();
    let length = gtk::Label::builder().label("0:00").css_classes(["numeric", "caption", "dim-label"]).build();
    let timeline = gtk::Scale::builder().orientation(gtk::Orientation::Horizontal).hexpand(true).sensitive(false).draw_value(false).build();
    timeline.set_range(0.0, 1.0);
    timeline.update_property(&[gtk::accessible::Property::Label("Position")]);
    let volume = gtk::Scale::builder().orientation(gtk::Orientation::Horizontal).width_request(160).draw_value(false).build();
    volume.set_range(0.0, 1.0);
    volume.set_increments(VOLUME_STEP, 0.2);
    volume.set_value(1.0);
    volume.update_property(&[gtk::accessible::Property::Label("Volume")]);
    let mute = gtk::ToggleButton::builder().icon_name("audio-volume-muted-symbolic").tooltip_text("Mute").css_classes(["flat"]).build();
    let volume_box = gtk::Box::builder().spacing(6).margin_start(6).margin_end(6).margin_top(6).margin_bottom(6).build();
    volume_box.append(&mute);
    volume_box.append(&volume);
    let volume_button = gtk::MenuButton::builder()
        .icon_name(volume_icon(1.0, false))
        .tooltip_text("Volume")
        .css_classes(["flat", "circular"])
        .direction(gtk::ArrowType::Up)
        .popover(&gtk::Popover::builder().child(&volume_box).build())
        .build();
    let bar = gtk::Box::builder().spacing(6).css_classes(["toolbar"]).build();
    bar.append(&play);
    bar.append(&position);
    bar.append(&timeline);
    bar.append(&length);
    bar.append(&volume_button);
    let banner = adw::Banner::builder().revealed(false).build();

    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    column.append(&banner);
    column.append(&stage);
    column.append(&bar);
    let stack = gtk::Stack::new();
    stack.add_named(&column, Some("player"));

    let shown = Rc::new(Shown {
        name: name.to_owned(),
        stack: stack.clone(),
        picture: picture.clone(),
        frame,
        banner,
        play: play.clone(),
        position,
        length,
        timeline: timeline.clone(),
        volume: volume.clone(),
        mute: mute.clone(),
        volume_button,
        player: RefCell::new(None),
        duration: Cell::new(None),
        problem: Cell::new(false),
    });

    // A frame handed over wakes the window, which takes it: at most one is waiting.
    let (woken, wake) = async_channel::bounded::<()>(1);
    let opened = Player::open(Source::new(Arc::new(data)), if sound { Pictures::None } else { Pictures::Rgb }, None, move || {
        let _ = woken.try_send(());
    });
    match opened {
        Ok(player) => *shown.player.borrow_mut() = Some(player),
        Err(error) => {
            tracing::warn!("the preview's player did not start: {}", error.0);
            problem(&shown, &[]);
            return (stack.upcast(), None);
        }
    }
    {
        let shown = Rc::clone(&shown);
        glib::spawn_future_local(async move {
            while wake.recv().await.is_ok() {
                let frame = shown.player.borrow().as_ref().and_then(Player::take_frame);
                if let Some(frame) = frame {
                    // The shape as shown: its pixels' aspect (a widescreen DVD's are wider than tall) counted.
                    let ratio = (frame.width as f32 * frame.pixel_aspect.0 as f32) / (frame.height.max(1) as f32 * frame.pixel_aspect.1 as f32);
                    if (shown.frame.ratio() - ratio).abs() > 0.001 {
                        shown.frame.set_ratio(ratio);
                    }
                    shown.picture.set_paintable(Some(&texture(&frame)));
                }
            }
        });
    }

    // Where it is, and what happened, four times a second while the dialog is open.
    {
        let shown = Rc::clone(&shown);
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let status = match shown.player.borrow().as_ref() {
                Some(player) => player.status(),
                None => return glib::ControlFlow::Break,
            };
            refresh(&shown, &status);
            glib::ControlFlow::Continue
        });
    }

    {
        let shown = Rc::clone(&shown);
        play.connect_clicked(move |_| toggle(&shown));
    }
    {
        let clicked = gtk::GestureClick::new();
        let shown = Rc::clone(&shown);
        clicked.connect_released(move |_, _, _, _| toggle(&shown));
        picture.add_controller(clicked);
    }
    {
        let shown = Rc::clone(&shown);
        timeline.connect_change_value(move |_, _, value| {
            if let Some(player) = shown.player.borrow().as_ref() {
                player.seek(Duration::from_secs_f64(value.max(0.0)), true);
            }
            glib::Propagation::Proceed
        });
    }
    {
        let shown = Rc::clone(&shown);
        volume.connect_value_changed(move |volume| set_volume(&shown, volume.value(), shown.mute.is_active()));
    }
    {
        let shown = Rc::clone(&shown);
        mute.connect_toggled(move |mute| set_volume(&shown, shown.volume.value(), mute.is_active()));
    }
    // The keys: read before the focus moves on an arrow, left to a slider or a button where it has the focus.
    {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (shown, dialog_now) = (Rc::clone(&shown), dialog.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            let focus = dialog_now.focus();
            if focus.as_ref().is_some_and(|focus| focus.is::<gtk::Scale>() || focus.is::<gtk::Text>()) {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Left => step(&shown, false),
                gdk::Key::Right => step(&shown, true),
                gdk::Key::Up => set_volume(&shown, (shown.volume.value() + VOLUME_STEP).min(1.0), false),
                gdk::Key::Down => set_volume(&shown, (shown.volume.value() - VOLUME_STEP).max(0.0), false),
                // Space on a button is the button's; anywhere else it plays or pauses.
                gdk::Key::space if !focus.is_some_and(|focus| focus.is::<gtk::Button>() || focus.is::<gtk::ToggleButton>() || focus.is::<gtk::MenuButton>()) => toggle(&shown),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        dialog.add_controller(keys);
    }
    // Stopped and dropped with the dialog, which unloads the decoders.
    {
        let shown = Rc::clone(&shown);
        dialog.connect_closed(move |_| {
            shown.player.borrow_mut().take();
        });
    }
    (stack.upcast(), Some(play.upcast()))
}

/// A picture as a texture.
fn texture(frame: &Frame) -> gdk::Texture {
    let format = match frame.format {
        FrameFormat::Rgbx => gdk::MemoryFormat::R8g8b8x8,
        FrameFormat::Bgrx => gdk::MemoryFormat::B8g8r8x8,
    };
    gdk::MemoryTexture::new(frame.width as i32, frame.height as i32, format, &frame.bytes, frame.stride).upcast()
}

/// Plays or pauses; from the start again after the end.
fn toggle(shown: &Rc<Shown>) {
    let Some(player) = shown.player.borrow().as_ref().map(|player| player.status()) else { return };
    let playing = player.playing;
    if let Some(player) = shown.player.borrow().as_ref() {
        if playing {
            player.pause();
        } else {
            player.play();
        }
    }
    shown.play.set_icon_name(if playing { "media-playback-start-symbolic" } else { "media-playback-pause-symbolic" });
    shown.play.set_tooltip_text(Some(if playing { "Play" } else { "Pause" }));
}

/// Goes five seconds on or back.
fn step(shown: &Rc<Shown>, forward: bool) {
    let Some(player) = shown.player.borrow().as_ref().map(|player| player.status()) else { return };
    let to = if forward { player.position + STEP } else { player.position.saturating_sub(STEP) };
    let to = player.duration.map_or(to, |duration| to.min(duration));
    if let Some(player) = shown.player.borrow().as_ref() {
        player.seek(to, true);
    }
}

fn set_volume(shown: &Rc<Shown>, volume: f64, muted: bool) {
    if let Some(player) = shown.player.borrow().as_ref() {
        player.set_volume(volume);
        player.set_muted(muted);
    }
    if (shown.volume.value() - volume).abs() > f64::EPSILON {
        shown.volume.set_value(volume);
    }
    shown.volume_button.set_icon_name(volume_icon(volume, muted));
}

/// What the player said since last: where it is, the end, and what it lacks.
fn refresh(shown: &Rc<Shown>, status: &Status) {
    if shown.problem.get() {
        return;
    }
    if let Some(duration) = status.duration
        && shown.duration.get() != Some(duration)
    {
        shown.duration.set(Some(duration));
        shown.timeline.set_range(0.0, duration.as_secs_f64().max(1.0));
        shown.timeline.set_sensitive(true);
        shown.length.set_label(&clock(duration));
    }
    // At its end it says the whole length, not the 0 a stopped pipeline answers.
    let position = if status.ended { status.duration.unwrap_or(status.position) } else { status.position };
    shown.position.set_label(&clock(position));
    if !shown.timeline.has_focus() || status.playing {
        shown.timeline.set_value(position.as_secs_f64());
    }
    if status.ended || !status.playing {
        shown.play.set_icon_name("media-playback-start-symbolic");
        shown.play.set_tooltip_text(Some("Play"));
    }
    let parts = |parts: &[crate::preview_player::Missing]| parts.iter().map(|part| part.description.clone()).collect::<Vec<_>>();
    match &status.failure {
        Some(Failure::Missing(missing)) => return problem(shown, &parts(missing)),
        Some(Failure::Read(why) | Failure::Other(why)) => {
            tracing::warn!("the preview's player stopped: {why}");
            return problem(shown, &[]);
        }
        None => {}
    }
    if !status.missing.is_empty() {
        // Without its video decoder a video shows nothing: it is not played. A sound's decoder missing in a video
        // plays the picture, and the banner says there is no sound.
        if status.missing.iter().any(crate::preview_player::Missing::is_video_decoder) {
            return problem(shown, &parts(&status.missing));
        }
        shown.banner.set_title(&format!("Some of it cannot be played here: {}", parts(&status.missing).join(", ")));
        shown.banner.set_revealed(true);
    }
}

/// Says the file cannot be played, and what the system lacks, in place of the player.
fn problem(shown: &Rc<Shown>, missing: &[String]) {
    shown.problem.set(true);
    shown.player.borrow_mut().take();
    let (title, words) = cera_core::files::cannot_play_words(&shown.name, missing);
    let page = status(title, &words, "dialog-warning-symbolic");
    shown.stack.add_named(&page, Some("problem"));
    shown.stack.set_visible_child_name("problem");
}
