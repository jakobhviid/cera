//! A message's body in WebKitGTK (ARCHITECTURE.md, "Linux"; DESIGN.md, "The conversation"): the SDK's cleaned HTML in
//! a web view that runs none of the page's scripts and reaches no network. Every load is blocked by a content filter
//! but the body itself and its pictures, which come through the schemes the SDK writes them with (`cid:` for those
//! sent inside the message, `proton-https:` for those from the web once allowed), each asked of the core, which
//! fetches web pictures through Proton's proxy. A link opens in the person's browser at once, unless the core gives a
//! reason not to trust it; then the window asks, saying the reason (`cera_core::links`). It is drawn on the GPU where
//! that works, on the CPU where WebKit's GPU path would paint it blank (`cera_linux::webkit_gpu`).
//!
//! The view is as tall as its body, so a conversation stacks several in one scrolled column: Cera measures the body
//! from outside the page (WebKit's `enable-javascript-markup` off keeps the page's own scripts from running, while
//! the app may still ask the page's height). It measures when the body has loaded and whenever the page's size changes
//! after (a watcher in Cera's own script world tells it: pictures coming late, the width, a zoom), so the conversation
//! scrolls as one page and a body never scrolls in a box of its own.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::links::{Opening, Warning};
use gtk::{gio, glib};
use webkit6::prelude::*;

use crate::tasks;

/// The schemes the SDK writes a body's pictures with; each request goes to the core.
const PICTURE_SCHEMES: [&str; 3] = ["cid", "proton-http", "proton-https"];

/// The content filter's rules: block every load, then let through the body's own pictures and inline data. One rule
/// per scheme: WebKit's content-blocker patterns have no alternation (`|`).
const FILTER: &str = r#"[
  {"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
  {"trigger": {"url-filter": "^cid:"}, "action": {"type": "ignore-previous-rules"}},
  {"trigger": {"url-filter": "^proton-https?:"}, "action": {"type": "ignore-previous-rules"}},
  {"trigger": {"url-filter": "^data:"}, "action": {"type": "ignore-previous-rules"}},
  {"trigger": {"url-filter": "^about:"}, "action": {"type": "ignore-previous-rules"}}
]"#;

/// What every body view shares: the content manager holding the filter once compiled, the ephemeral network session
/// (nothing kept on disk), and which message each view shows, for its picture requests.
struct Shared {
    content: webkit6::UserContentManager,
    session: webkit6::NetworkSession,
    filter: RefCell<Filter>,
    /// By the view's widget name: the account and message it shows.
    showing: RefCell<HashMap<String, (Arc<OpenAccount>, u64)>>,
    next: std::cell::Cell<u64>,
}

/// The filter, compiling or compiled; views wait for it before they load anything.
enum Filter {
    Compiling(Vec<Box<dyn FnOnce()>>),
    Ready,
    /// It could not compile: views load nothing, and say why.
    Failed(String),
}

thread_local! {
    static SHARED: RefCell<Option<Rc<Shared>>> = const { RefCell::new(None) };
    /// The height each body was last measured at, by the account's user ID and the message, for this run: a body opened
    /// again is placed at that height at once, and the measure only corrects it.
    static HEIGHTS: RefCell<HashMap<(String, u64), i32>> = RefCell::new(HashMap::new());
    /// What measures each body again, by the view's widget name: called when the page says its size changed.
    static MEASURERS: RefCell<HashMap<String, Box<dyn Fn()>>> = RefCell::new(HashMap::new());
}

/// The message the page sends from Cera's own script world when its size changed, with the view's name.
const RESIZED: &str = "ceraResized";

/// Watches the page's size from Cera's own script world (the page's own scripts never run): whatever changes it (a
/// picture that came, a font, the width, a zoom) tells Cera, which measures the body again, so the view is always as
/// tall as its body and the conversation scrolls as one page, never a box inside it.
fn observe(name: &str) -> String {
    format!(
        "if (!window.ceraObserving) {{ window.ceraObserving = true; \
         const tell = () => window.webkit.messageHandlers.{RESIZED}.postMessage('{name}'); \
         const watch = new ResizeObserver(tell); watch.observe(document.documentElement); \
         if (document.body) watch.observe(document.body); \
         for (const picture of document.images) if (!picture.complete) picture.addEventListener('load', tell); }}"
    )
}

/// Gets the content filter compiling and the picture schemes registered, so the first body opened does not wait for
/// them: called when the Mail window is built.
pub fn prepare() {
    let _ = shared();
}

fn shared() -> Rc<Shared> {
    SHARED.with(|slot| {
        if let Some(shared) = &*slot.borrow() {
            return Rc::clone(shared);
        }
        let shared = Rc::new(Shared {
            content: webkit6::UserContentManager::new(),
            session: webkit6::NetworkSession::new_ephemeral(),
            filter: RefCell::new(Filter::Compiling(Vec::new())),
            showing: RefCell::default(),
            next: std::cell::Cell::new(0),
        });
        slot.replace(Some(Rc::clone(&shared)));
        if shared.content.register_script_message_handler(RESIZED, Some("cera")) {
            shared.content.connect_script_message_received(Some(RESIZED), |_, said| {
                let name = said.to_str().to_string();
                MEASURERS.with(|measurers| {
                    if let Some(measure) = measurers.borrow().get(&name) {
                        measure();
                    }
                });
            });
        }
        let gpu = cera_linux::webkit_gpu::decision();
        let drawn = if gpu.gpu { "on the GPU" } else { "on the CPU" };
        tracing::info!(why = %gpu.why, "message bodies are drawn {drawn}");
        register_schemes();
        compile_filter(&shared);
        shared
    })
}

/// Hands each picture request to the core: the message is the requesting view's, the address the body's.
fn register_schemes() {
    let Some(context) = webkit6::WebContext::default() else { return };
    for scheme in PICTURE_SCHEMES {
        context.register_uri_scheme(scheme, |request| {
            let request = request.clone();
            let found = request.web_view().and_then(|view| {
                let name = view.widget_name();
                shared().showing.borrow().get(name.as_str()).cloned()
            });
            let (Some((account, message)), Some(url)) = (found, request.uri()) else {
                refuse(&request, "no message asks for it");
                return;
            };
            let url = url.to_string();
            tasks::run(async move { account.picture(message, &url).await }, move |picture| match picture {
                Ok(picture) => {
                    let length = picture.data.len() as i64;
                    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(picture.data));
                    request.finish(&stream, length, Some(&picture.mime));
                }
                Err(error) => refuse(&request, &error.to_string()),
            });
        });
    }
}

fn refuse(request: &webkit6::URISchemeRequest, why: &str) {
    let mut error = glib::Error::new(gio::IOErrorEnum::NotFound, why);
    request.finish_error(&mut error);
}

fn compile_filter(shared: &Rc<Shared>) {
    let folder = glib::user_cache_dir().join(cera_linux::APP_ID).join("content-filters");
    let store = webkit6::UserContentFilterStore::new(&folder.to_string_lossy());
    let shared = Rc::clone(shared);
    store.save("block-all-but-the-body", &glib::Bytes::from_static(FILTER.as_bytes()), gio::Cancellable::NONE, move |made| {
        let state = match made {
            Ok(filter) => {
                shared.content.add_filter(&filter);
                Filter::Ready
            }
            Err(error) => Filter::Failed(error.to_string()),
        };
        let waiting = match shared.filter.replace(state) {
            Filter::Compiling(waiting) => waiting,
            _ => Vec::new(),
        };
        for then in waiting {
            then();
        }
    });
}

/// Calls `then` once the filter is in place, at once if it is; says why when it never will be.
fn when_filtered(then: impl FnOnce(Result<(), String>) + 'static) {
    let shared = shared();
    let mut filter = shared.filter.borrow_mut();
    match &mut *filter {
        Filter::Ready => {
            drop(filter);
            then(Ok(()));
        }
        Filter::Failed(why) => {
            let why = why.clone();
            drop(filter);
            then(Err(why));
        }
        Filter::Compiling(waiting) => {
            waiting.push(Box::new(move || {
                let outcome = match &*self::shared().filter.borrow() {
                    Filter::Failed(why) => Err(why.clone()),
                    _ => Ok(()),
                };
                then(outcome);
            }));
        }
    }
}

/// A web view for one message's body; [`BodyView::show`] puts the HTML in.
#[derive(Clone)]
pub struct BodyView {
    view: webkit6::WebView,
    links: Rc<RefCell<Links>>,
    /// The body shown, to show again on the CPU if its web process crashes on the GPU.
    html: Rc<RefCell<Option<String>>>,
    /// The person's text size as a multiplier, shared by clones of this view.
    person: Rc<Cell<f64>>,
    /// How many times this body's web process crashed on the CPU, and who is told when it does.
    crashes: Rc<Cell<u8>>,
    told: Told,
}

/// A page being printed and, once its dialog is up, the print's operation: held until the print ends.
type Printing = Rc<RefCell<Option<(BodyView, Option<webkit6::PrintOperation>)>>>;

/// Who is told of a crash, if anyone.
type Told = Rc<RefCell<Option<Rc<dyn Fn(Crash)>>>>;

/// What a body that crashed WebKit on the CPU says: the first time, it can be tried once more; the second time, it
/// is not shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crash {
    First,
    Again,
}

/// What a web process that crashed is answered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// It was drawing on the GPU, the likely cause: on the CPU from now on, and the body is loaded again.
    OnTheCpu,
    /// It crashed on the CPU: the card says so; `repeated` when this body did before.
    Say { repeated: bool },
}

fn after_crash(on_gpu: bool, crashes_on_the_cpu: u8) -> Step {
    if on_gpu { Step::OnTheCpu } else { Step::Say { repeated: crashes_on_the_cpu > 0 } }
}

/// What the core said of a body's links: those not to open without asking, and whether the message is suspect; and
/// the account whose message it is, which a `mailto:` link writes from.
#[derive(Default)]
struct Links {
    warnings: Vec<(String, Warning)>,
    suspect: bool,
    user_id: String,
}

impl BodyView {
    pub fn new(window: &impl IsA<gtk::Widget>, account: Arc<OpenAccount>, message: u64) -> Self {
        Self::made(window, Some((account, message)))
    }

    /// A view of no account's message, for a test of how views are let go.
    #[cfg(test)]
    pub fn alone(window: &impl IsA<gtk::Widget>) -> Self {
        Self::made(window, None)
    }

    fn made(window: &impl IsA<gtk::Widget>, shows: Option<(Arc<OpenAccount>, u64)>) -> Self {
        let message = shows.as_ref().map_or(0, |(_, message)| *message);
        let user_id = shows.as_ref().map(|(account, _)| account.user_id.clone()).unwrap_or_default();
        let shared = shared();
        let person = Rc::new(Cell::new(f64::from(crate::settings::get().message_zoom) / 100.0));
        let view = webkit6::WebView::builder()
            .network_session(&shared.session)
            .user_content_manager(&shared.content)
            .vexpand(false)
            .hexpand(true)
            .build();
        view.set_zoom_level(person.get());
        let name = format!("cera-body-{}", shared.next.get());
        shared.next.set(shared.next.get() + 1);
        view.set_widget_name(&name);
        if let Some(shows) = shows {
            shared.showing.borrow_mut().insert(name.clone(), shows);
        }
        {
            let (weak, person) = (view.downgrade(), Rc::clone(&person));
            let measure_again: Box<dyn Fn()> = Box::new(move || {
                if let Some(view) = weak.upgrade() {
                    measure(&view, TRIES, Rc::clone(&person));
                }
            });
            MEASURERS.with(|measurers| measurers.borrow_mut().insert(name.clone(), measure_again));
        }
        let observing = observe(&name);
        view.connect_destroy(move |_| {
            self::shared().showing.borrow_mut().remove(&name);
            MEASURERS.with(|measurers| measurers.borrow_mut().remove(&name));
        });
        if let Some(settings) = webkit6::prelude::WebViewExt::settings(&view) {
            // No script of the page's own; the app's measuring still runs (`enable-javascript-markup`).
            settings.set_enable_javascript(true);
            settings.set_enable_javascript_markup(false);
            settings.set_javascript_can_open_windows_automatically(false);
            settings.set_enable_developer_extras(false);
            settings.set_enable_webgl(false);
            settings.set_enable_webaudio(false);
            settings.set_enable_media(false);
            settings.set_enable_media_stream(false);
            settings.set_enable_encrypted_media(false);
            settings.set_enable_html5_local_storage(false);
            settings.set_enable_html5_database(false);
            settings.set_allow_file_access_from_file_urls(false);
            settings.set_allow_universal_access_from_file_urls(false);
            settings.set_enable_back_forward_navigation_gestures(false);
            settings.set_enable_site_specific_quirks(false);
            // On the CPU where the GPU would paint the body blank (`cera_linux::webkit_gpu`).
            if !cera_linux::webkit_gpu::gpu() {
                settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Never);
            }
        }
        view.set_background_color(&gtk::gdk::RGBA::TRANSPARENT);
        // The body is loaded once; anything else the page would open is a link, which goes to the browser, asking
        // first only when there is a reason, or nothing.
        let owner = window.as_ref().downgrade();
        let links: Rc<RefCell<Links>> = Rc::default();
        let judged = Rc::clone(&links);
        view.connect_decide_policy(move |_, decision, kind| {
            use webkit6::PolicyDecisionType as Kind;
            let Some(navigation) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>() else {
                return false;
            };
            let Some(action) = navigation.navigation_action() else {
                decision.ignore();
                return true;
            };
            let uri = action.request().and_then(|request| request.uri()).map(|uri| uri.to_string()).unwrap_or_default();
            let link = action.navigation_type() == webkit6::NavigationType::LinkClicked;
            if kind == Kind::NavigationAction && !link && uri == "about:blank" {
                // The body itself, put in by `load_html`.
                decision.use_();
                return true;
            }
            decision.ignore();
            if (link || kind == Kind::NewWindowAction)
                && !uri.is_empty()
                && let Some(owner) = owner.upgrade()
            {
                open_link(&owner, &uri, &judged.borrow());
            }
            true
        });
        links.borrow_mut().user_id = user_id;
        // The body shown, to show again on the CPU if its web process crashes on the GPU.
        let html: Rc<RefCell<Option<String>>> = Rc::default();
        // Measured when the body has loaded, and again each time the page says its size changed ([`observe`]): a
        // picture that came late, the width, a zoom.
        let load_person = Rc::clone(&person);
        view.connect_load_changed(move |view, event| {
            if event == webkit6::LoadEvent::Finished {
                view.set_zoom_level(load_person.get());
                measure(view, TRIES, Rc::clone(&load_person));
                view.evaluate_javascript(&observing, Some("cera"), None, gio::Cancellable::NONE, |_| {});
            }
        });
        // A web process that crashes leaves its body blank. On the GPU, the GPU is the likely cause: the rest of the run
        // draws on the CPU, and this body is shown again so. On the CPU the card says so, with Try Again once; a body
        // that crashes WebKit twice is not shown again (`conversation.rs`, `crash_row`).
        let shown = Rc::clone(&html);
        let crashes: Rc<Cell<u8>> = Rc::default();
        let told: Told = Rc::default();
        let (counted, speaking) = (Rc::clone(&crashes), Rc::clone(&told));
        view.connect_web_process_terminated(move |view, reason| {
            if reason != webkit6::WebProcessTerminationReason::Crashed {
                return;
            }
            if cera_linux::webkit_gpu::crashed() {
                tracing::warn!("a message body's web process crashed: bodies are drawn on the CPU for the rest of the run");
            }
            let Some(settings) = webkit6::prelude::WebViewExt::settings(view) else { return };
            let on_gpu = settings.hardware_acceleration_policy() != webkit6::HardwareAccelerationPolicy::Never;
            match after_crash(on_gpu, counted.get()) {
                Step::OnTheCpu => {
                    settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Never);
                    if let Some(html) = shown.borrow().as_deref() {
                        view.load_html(html, None);
                    }
                }
                Step::Say { repeated } => {
                    counted.set(counted.get().saturating_add(1));
                    // The message's local ID only, never its content.
                    tracing::warn!(message, repeated, "a message body's web process crashed on the CPU");
                    let speak = speaking.borrow().clone();
                    if let Some(speak) = speak {
                        speak(if repeated { Crash::Again } else { Crash::First });
                    }
                }
            }
        });
        Self { view, links, html, person, crashes, told }
    }

    /// Who is told when this body's web process crashes on the CPU, in place of any told before.
    pub fn when_crashed(&self, then: impl Fn(Crash) + 'static) {
        self.told.replace(Some(Rc::new(then)));
    }

    /// Loads the body once more, after a crash: a new web process, so no one else's crash is carried over. It holds the
    /// view weakly, so a handler of the view's own that keeps it is no cycle.
    pub fn retrier(&self) -> impl Fn() + 'static {
        let (view, html) = (self.view.downgrade(), Rc::clone(&self.html));
        move || {
            if let (Some(view), Some(html)) = (view.upgrade(), html.borrow().as_deref()) {
                view.load_html(html, None);
            }
        }
    }

    /// What the core said of the body's links ([`cera_core::bodies::Opened`]), before it is shown.
    pub fn set_links(&self, warnings: Vec<(String, Warning)>, suspect: bool) {
        let mut links = self.links.borrow_mut();
        links.warnings = warnings;
        links.suspect = suspect;
    }

    /// Puts the body in, once the filter that blocks every other load is in place; `failed` is told if it never is.
    pub fn show(&self, html: String, failed: impl FnOnce(String) + 'static) {
        // Placed at once at the height it had when last measured, else at a guess: the measure, once the body has
        // loaded, corrects it, and what follows moves little or not at all.
        if self.view.height_request() <= 0 {
            let cap = self.view.root().map_or(700, |root| root.height().max(200));
            let known = remembered(&self.view);
            if let Some(height) = known.or_else(|| guessed_height(html.len(), cap)) {
                self.view.set_height_request(height);
            }
        }
        self.html.replace(Some(html.clone()));
        self.crashes.set(0);
        let view = self.view.downgrade();
        when_filtered(move |ready| match ready {
            Ok(()) => {
                if let Some(view) = view.upgrade() {
                    view.load_html(&html, None);
                }
            }
            Err(why) => failed(why),
        });
    }

    /// Prints message `message` of `account`: its `head` (subject, from, to, date) above `body`, the body as the store
    /// has it opened light, through GTK's print dialog (the portal in a Flatpak). A page of its own is made the same way
    /// a body is (no script, no network) and printed once it has loaded; what is on the screen is left as it is, and
    /// a message whose view is not made yet prints the same. The page is held only until the print is done, cancelled
    /// or failed (or never loads, a minute on): nothing of it stays for the run.
    pub fn print(parent: &adw::ApplicationWindow, account: Arc<OpenAccount>, message: u64, head: &str, body: &str) {
        let page = BodyView::new(parent, account, message);
        // The print has no use for the screen's measuring or its person's zoom.
        page.view.set_zoom_level(1.0);
        // The page's one strong hold besides GTK's: its handlers hold this, never the page, so letting it go here lets
        // the page go.
        let kept: Printing = Rc::new(RefCell::new(Some((page.clone(), None))));
        let let_go = {
            let kept = Rc::clone(&kept);
            move || drop(kept.borrow_mut().take())
        };
        let (parent, started) = (parent.downgrade(), Rc::new(Cell::new(false)));
        {
            let (let_go, started, kept_here) = (let_go.clone(), Rc::clone(&started), Rc::downgrade(&kept));
            page.view.connect_load_changed(move |view, event| {
                if event != webkit6::LoadEvent::Finished || started.replace(true) {
                    return;
                }
                let Some(parent) = parent.upgrade() else { return let_go() };
                let Some(kept_here) = kept_here.upgrade() else { return };
                let operation = webkit6::PrintOperation::new(view);
                // Kept with the page until it ends; its handlers hold only the way to let both go.
                if let Some((_, kept_operation)) = kept_here.borrow_mut().as_mut() {
                    kept_operation.replace(operation.clone());
                }
                let done = let_go.clone();
                operation.connect_finished(move |_| done());
                let failed = let_go.clone();
                operation.connect_failed(move |_, error| {
                    tracing::warn!("a message could not be printed: {error}");
                    failed();
                });
                if operation.run_dialog(Some(&parent)) == webkit6::PrintOperationResponse::Cancel {
                    let_go();
                }
            });
        }
        {
            let let_go = let_go.clone();
            page.view.connect_load_failed(move |_, _, _, _| {
                let_go();
                false
            });
        }
        // A page that never loads is let go after a minute; one printing is the operation's until it ends.
        let weak = Rc::downgrade(&kept);
        glib::timeout_add_seconds_local_once(60, move || {
            if let Some(kept) = weak.upgrade()
                && !started.get()
            {
                kept.borrow_mut().take();
            }
        });
        page.show(format!("{head}{body}"), move |why| {
            tracing::warn!("a message could not be printed: {why}");
            let_go();
        });
    }

    /// Lets this body's view go, for a conversation left: out of its holder, and who was told of its crashes
    /// forgotten, so nothing but the clones still held keeps it.
    pub fn let_go(&self) {
        self.told.borrow_mut().take();
        if self.view.parent().is_some() {
            self.view.unparent();
        }
    }

    /// Says the web process crashed, as WebKit would, for a test of what a card does then.
    #[cfg(test)]
    pub fn crashed(&self, crash: Crash) {
        let told = self.told.borrow().clone();
        if let Some(told) = told {
            told(crash);
        }
    }

    /// The web view, for a test that it is let go.
    #[cfg(test)]
    pub fn web_view(&self) -> &webkit6::WebView {
        &self.view
    }

    /// Measures the body again when the column's width changed, from the person's size with no fit applied: a body
    /// that fills its view reads as fitting at any zoom, so only a fresh start finds that it fits at a larger one now.
    pub fn measure(&self) {
        self.view.set_zoom_level(self.person.get());
        measure(&self.view, TRIES, Rc::clone(&self.person));
    }

    /// Changes the person's text size without reloading the body or asking Proton for anything.
    pub fn set_person_zoom(&self, percentage: i32) {
        let percentage = percentage.clamp(
            cera_core::preferences::MIN_MESSAGE_ZOOM,
            cera_core::preferences::MAX_MESSAGE_ZOOM,
        );
        self.person.set(f64::from(percentage) / 100.0);
        self.measure();
    }
}

/// The widget a body sits in, its margins given by the caller: exactly as tall as the body measured. WebKit gives
/// its contents' size as its natural height, and a page is at least as tall as its view, so in a plain box a view once
/// too tall (laid out at a narrower width a moment ago) would never shrink.
mod holder {
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct Imp;

    #[glib::object_subclass]
    impl ObjectSubclass for Imp {
        const NAME: &'static str = "CeraBodyHolder";
        type Type = super::BodyHolder;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Imp {
        fn dispose(&self) {
            while let Some(body) = self.obj().first_child() {
                body.unparent();
            }
        }
    }

    impl WidgetImpl for Imp {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let Some(body) = self.obj().first_child() else { return (0, 0, -1, -1) };
            let size = match orientation {
                gtk::Orientation::Vertical => body.height_request().max(0),
                _ => body.measure(orientation, -1).0,
            };
            (size, size, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            if let Some(body) = self.obj().first_child() {
                body.allocate(width, height, -1, None);
            }
        }
    }
}

gtk::glib::wrapper! {
    pub struct BodyHolder(ObjectSubclass<holder::Imp>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl BodyHolder {
    pub fn new() -> Self {
        gtk::glib::Object::new()
    }
}

impl BodyView {
    /// Puts the body in `holder`, out of the one it was in (a body shown again, with its remote content or its quote,
    /// moves to the new holder).
    pub fn place_in(&self, holder: &BodyHolder) {
        if self.view.parent().is_some() {
            self.view.unparent();
        }
        self.view.set_parent(holder);
    }
}

/// What a measure asks the page: its width, its viewport's width and its content's height. Its names live in a
/// function of their own: a script world keeps a top-level `const` from one evaluation to the next, so the second
/// measure of a page failed ("Can't create duplicate variable"), and a body zoomed, narrowed or grown by a late
/// picture kept its first height and scrolled inside it.
const MEASURE: &str = "(() => { window.scrollTo(0, 0); const e = document.documentElement, b = document.body; \
     const r = document.createRange(); r.selectNodeContents(b); \
     const below = (n) => { const s = getComputedStyle(n); \
       return ['paddingBottom', 'borderBottomWidth', 'marginBottom'].reduce((t, k) => t + (parseFloat(s[k]) || 0), 0); }; \
     const h = r.getBoundingClientRect().bottom + below(b) + below(e); \
     return `${e.scrollWidth} ${window.innerWidth} ${h}`; })()";

/// How often a measure waits for the page to take the view's new width, 60 ms apart.
const TRIES: u8 = 20;

/// The smallest fit factor a wide body is shrunk to; past it, the reader zooms in or the body scrolls sideways. The
/// person's size is multiplied after this factor.
const LEAST_ZOOM: f64 = 0.5;

/// Makes the view as tall as its body, and shrinks a body laid out wider than the view (a newsletter's fixed
/// 600-pixel table, say) to fit it, as Apple Mail and Geary do. It measures again after a zoom, until the two agree,
/// and while the page is still laid out for an old width (the web process takes a resize a moment after GTK does).
fn measure(view: &webkit6::WebView, tries: u8, person: Rc<Cell<f64>>) {
    let person_zoom = person.get();
    let weak = view.downgrade();
    view.evaluate_javascript(
        // The height is the content's own, not the root's box: a page styled `height: 100%` keeps the root as tall
        // as the view, so a view once too tall would never shrink.
        // The page never scrolls inside the view, which is as tall as it: one squeezed narrow a moment ago (as the
        // panes fold) may have, so it goes back to its top.
        MEASURE,
        Some("cera"),
        None,
        gio::Cancellable::NONE,
        move |measured| {
            let Some(view) = weak.upgrade() else { return };
            let measured = match measured {
                Ok(measured) => measured,
                Err(error) => {
                    tracing::warn!("a message body could not be measured: {error}");
                    return;
                }
            };
            let Some((content, inner, height)) = sizes(&measured.to_str()) else { return };
            if person.get() != person_zoom {
                view.set_zoom_level(person.get());
                measure(&view, tries, Rc::clone(&person));
                return;
            }
            let zoom = view.zoom_level();
            let stale = view.width() > 0 && (inner * zoom - f64::from(view.width())).abs() > 2.0;
            if stale && tries > 0 {
                let weak = view.downgrade();
                glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                    if let Some(view) = weak.upgrade() {
                        measure(&view, tries - 1, Rc::clone(&person));
                    }
                });
                return;
            }
            let fit = if person_zoom == 1.0 {
                fitting_zoom(zoom, content, inner)
            } else {
                fitting_zoom_with_person(zoom, content, inner, person_zoom)
            };
            if (fit - zoom).abs() > 0.01 && tries > 0 {
                view.set_zoom_level(fit);
                measure(&view, tries - 1, Rc::clone(&person));
                return;
            }
            // WebKit's natural height is the larger of the document and the view; above the view's own height, the
            // document overflows what was measured (spacing the measure missed), and a view shorter than its
            // document paints nothing, so it grows to it.
            let natural = view.measure(gtk::Orientation::Vertical, view.width()).1;
            let height = ((height * zoom).ceil() as i32).max(if natural > view.height() { natural } else { 0 });
            if height > 0 && view.height_request() != height {
                view.set_height_request(height);
            }
            if height > 0 {
                remember(&view, height);
            }
        },
    );
}

/// The message a body view shows, as the key its height is kept by.
fn height_key(view: &webkit6::WebView) -> Option<(String, u64)> {
    let name = view.widget_name();
    let shared = shared();
    let showing = shared.showing.borrow();
    showing.get(name.as_str()).map(|(account, message)| (account.user_id.clone(), *message))
}

fn remember(view: &webkit6::WebView, height: i32) {
    if let Some(key) = height_key(view) {
        HEIGHTS.with(|heights| heights.borrow_mut().insert(key, height));
    }
}

fn remembered(view: &webkit6::WebView) -> Option<i32> {
    let key = height_key(view)?;
    HEIGHTS.with(|heights| heights.borrow().get(&key).copied())
}

/// The height to hold for a body whose web view is not made yet (`conversation.rs`, a view is made near the visible part
/// only): the height it was last measured at in this run, else a guess from the length of its HTML. None for an empty one.
pub fn reserved_height(user_id: &str, message: u64, html_len: usize, window_height: i32) -> Option<i32> {
    let known = HEIGHTS.with(|heights| heights.borrow().get(&(user_id.to_owned(), message)).copied());
    known.or_else(|| guessed_height(html_len, window_height.max(200)))
}

/// A starting height for a body not measured before, from the length of its HTML: a few lines for a short one, never
/// more than `cap` (the window's height). None for an empty one.
fn guessed_height(html_len: usize, cap: i32) -> Option<i32> {
    if html_len == 0 {
        return None;
    }
    let lines = (html_len / 100).clamp(2, 40) as i32;
    Some((lines * 22 + 24).min(cap))
}

/// The page's width, its viewport's width and its height, in CSS pixels.
fn sizes(measured: &str) -> Option<(f64, f64, f64)> {
    let mut parts = measured.split(' ').map(str::parse::<f64>);
    Some((parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?))
}

/// The zoom at which `content` CSS pixels fit the view at the person's 100% size: never above 1, never below the
/// least fit. Kept as the 100% form of [`fitting_zoom_with_person`].
fn fitting_zoom(zoom: f64, content: f64, inner: f64) -> f64 {
    fitting_zoom_with_person(zoom, content, inner, 1.0)
}

/// The total WebKit zoom: the fit multiplied by the person's size. `zoom` and `inner` describe the current total;
/// dividing by `person` finds the fit alone, so the same measurement works at every saved size.
fn fitting_zoom_with_person(zoom: f64, content: f64, inner: f64, person: f64) -> f64 {
    if content <= 0.0 || inner <= 0.0 || person <= 0.0 {
        return zoom;
    }
    let fit = (zoom * inner / content / person).clamp(LEAST_ZOOM, 1.0);
    fit * person
}

/// Opens `uri`, a link of a message of `account`, as a click on it would (Go To's "Open Link"): `warnings` and
/// `suspect` are what the core said of that message's links.
pub fn open_link_from(owner: &gtk::Widget, account: &OpenAccount, uri: &str, warnings: &[(String, Warning)], suspect: bool) {
    open_link(owner, uri, &Links { warnings: warnings.to_vec(), suspect, user_id: account.user_id.clone() });
}

/// Opens a clicked link in the person's browser, or asks first when there is a reason (DESIGN.md, "Links"): the
/// core's warning for it, an address that hides where it goes, or a suspect message; or, where Preferences' Ask
/// Before Opening Links says Always, every web link (`cera_core::links::found`, the same that Go To's row reads). A link
/// whose address cannot be read is not opened at all; one the desktop cannot open says so.
fn open_link(owner: &gtk::Widget, uri: &str, links: &Links) {
    // A `mailto:` link is Cera's own composer (DESIGN.md, "Links"), whatever the desktop's default mail app is: read as a
    // link from outside is, so its subject and text come too, and a link that is not one is said and not opened. It
    // writes from the account whose message it was clicked in, in the Mail window it was clicked in.
    if cera_core::links::is_mailto(uri)
        && let Some(mail) = mail_window_of(owner)
    {
        match cera_core::outside::mailto(uri) {
            Ok(link) => mail.new_message_from_link_as(Some(&links.user_id), link),
            Err(refused) => mail.toast(refused.words()),
        }
        return;
    }
    let found = cera_core::links::found(uri, &links.warnings, links.suspect);
    match cera_core::links::opening(uri, found, crate::settings::get().ask_links) {
        Opening::Open => launch(owner, uri),
        Opening::Ask(warning) => ask_link(owner, uri, &warning),
        Opening::Refuse => refuse_link(owner, uri),
    }
}

/// The Mail window `owner` is in, else the app's: where a link's toasts and its new message go.
fn mail_window_of(owner: &gtk::Widget) -> Option<crate::mail_window::MailWindow> {
    let root = owner.root().and_downcast::<gtk::Window>();
    crate::application::mail_windows()
        .into_iter()
        .find(|mail| root.as_ref().is_some_and(|root| mail.window().upcast_ref::<gtk::Window>() == root))
        .or_else(crate::application::mail)
}

/// Hands `uri` to the person's browser (or the app for its scheme), through the portal in a Flatpak; one that does
/// not open says so in a toast, with Copy Link. Closing the desktop's own app chooser says nothing.
fn launch(owner: &gtk::Widget, uri: &str) {
    let parent = owner.root().and_downcast::<gtk::Window>();
    // A Proton Meet link goes by the core's route (`cera_core::meet::route`), as every Join does (`crate::meeting`).
    let (owner, uri) = (owner.downgrade(), cera_core::meet::browser_address(&crate::settings::get(), uri));
    gtk::UriLauncher::new(&uri).launch(parent.as_ref(), gio::Cancellable::NONE, move |launched| {
        let Err(error) = launched else { return };
        if error.matches(gtk::DialogError::Dismissed) || error.matches(gtk::DialogError::Cancelled) || error.matches(gio::IOErrorEnum::Cancelled) {
            return;
        }
        tracing::warn!("a link could not be opened: {error}");
        let Some(owner) = owner.upgrade() else { return };
        let Some(window) = mail_window_of(&owner) else { return };
        let clipboard = owner.clipboard();
        window.toast_with(&not_opened_words(error.message()), "Copy Link", move || clipboard.set_text(&uri));
    });
}

/// What a link the desktop could not open says.
fn not_opened_words(why: &str) -> String {
    cera_core::reading::link_not_opened(why)
}

/// What a link whose address Cera cannot read says, in the Mail window it was clicked in: it is not opened, as where
/// it goes cannot be said or checked; Copy Link gives the address as it is written.
fn refuse_link(owner: &gtk::Widget, uri: &str) {
    let Some(window) = mail_window_of(owner) else { return };
    let (uri, clipboard) = (uri.to_owned(), owner.clipboard());
    window.toast_with(REFUSED, "Copy Link", move || clipboard.set_text(&uri));
}

/// The words for a link whose address cannot be read ([`refuse_link`]).
const REFUSED: &str = cera_core::reading::LINK_REFUSED;

/// The address as the question shows it, as markup: the address as Cera reads it with its host in bold where the host
/// stands (`cera_core::links::address_parts`), never where the host's name first appears; an address with no host
/// as it is written.
fn address_markup(uri: &str) -> String {
    match cera_core::links::address_parts(uri) {
        Some((before, host, after)) => format!(
            "{}<b>{}</b>{}",
            glib::markup_escape_text(&before),
            glib::markup_escape_text(&host),
            glib::markup_escape_text(&after)
        ),
        None => glib::markup_escape_text(uri).to_string(),
    }
}

/// The question for a link with a reason not to trust it: the reason, then the whole address with its site in
/// bold; Cancel is the default, opening it the destructive choice.
fn ask_link(owner: &gtk::Widget, uri: &str, warning: &Warning) {
    let body = format!("{}\n\n{}", glib::markup_escape_text(&warning.words()), address_markup(uri));
    let (heading, cancel, copy, open) = cera_core::reading::LINK_QUESTION;
    let dialog = adw::AlertDialog::builder().heading(heading).body(body).body_use_markup(true).build();
    dialog.add_responses(&[("cancel", cancel), ("copy", copy), ("open", open)]);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.set_response_appearance("open", adw::ResponseAppearance::Destructive);
    let (uri, clipboard) = (uri.to_owned(), owner.clipboard());
    let weak = owner.downgrade();
    dialog.connect_response(None, move |_, response| match response {
        "open" => {
            if let Some(owner) = weak.upgrade() {
                launch(&owner, &uri);
            }
        }
        "copy" => clipboard.set_text(&uri),
        _ => {}
    });
    dialog.present(Some(owner));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 600-pixel newsletter in a 450-pixel view shrinks to fit; a body that fills its view stays; the zoom never
    /// goes above full size or below the least.
    #[test]
    fn a_wide_body_shrinks_to_fit_and_grows_back() {
        assert_eq!(fitting_zoom(1.0, 600.0, 450.0), 0.75);
        assert_eq!(fitting_zoom(0.75, 600.0, 600.0), 0.75);
        assert_eq!(fitting_zoom(0.75, 800.0, 800.0), 0.75);
        assert_eq!(fitting_zoom(0.75, 600.0, 1200.0), 1.0);
        assert_eq!(fitting_zoom(1.0, 2000.0, 400.0), LEAST_ZOOM);
        assert_eq!(sizes("600 450 1234.5"), Some((600.0, 450.0, 1234.5)));
    }

    /// A newsletter's fixed 600-pixel table in a 550-pixel pane: it fits at every size up to the one where the fit
    /// reaches its floor, and from there the text size is the person's and the table scrolls sideways.
    #[test]
    fn a_fixed_wide_body_fits_until_the_floor_and_then_keeps_the_text_size() {
        // The page is measured at the view's width: `inner` CSS pixels at `zoom` fill 550 device pixels.
        let total = |person: f64| {
            // From the person's own size with no fit yet.
            let (content, view) = (600.0, 550.0);
            fitting_zoom_with_person(person, content, view / person, person)
        };
        assert!((total(1.0) - 550.0 / 600.0).abs() < 1e-9, "100%: shrunk to the pane");
        assert!((total(1.5) - 550.0 / 600.0).abs() < 1e-9, "150%: the fit is divided out, the table still fits");
        assert!((total(1.7) - 550.0 / 600.0).abs() < 1e-9, "170%: still fits");
        assert_eq!(total(2.0), 1.0, "200%: the fit floor, half of the person's size");
        assert_eq!(total(3.0), 1.5, "300%: the floor again");
    }

    /// The measure declares nothing at the top level of the script world, so a page can be measured again and again.
    #[test]
    fn the_measure_keeps_its_names_to_itself() {
        assert!(MEASURE.starts_with("(() => {") && MEASURE.ends_with("})()"), "{MEASURE}");
    }

    /// The page's watcher tells Cera's handler, with the view's name, once per page.
    #[test]
    fn the_page_tells_its_size_changes_by_name() {
        let script = observe("cera-body-7");
        assert!(script.contains("messageHandlers.ceraResized.postMessage('cera-body-7')"), "{script}");
        assert!(script.contains("ResizeObserver"), "{script}");
        assert!(script.starts_with("if (!window.ceraObserving)"), "{script}");
    }

    /// A body not measured before starts at a guess that is never more than the window.
    #[test]
    fn a_guessed_height_grows_with_the_body_and_stops_at_the_window() {
        assert_eq!(guessed_height(0, 700), None);
        let short = guessed_height(50, 700).expect("a guess");
        let long = guessed_height(2000, 700).expect("a guess");
        assert!(short < long);
        assert_eq!(guessed_height(1_000_000, 500), Some(500));
    }

    /// A web process that crashes on the GPU moves to the CPU; one that crashes on the CPU says so, and a second crash
    /// of the same body says it again, with no further try.
    #[test]
    fn a_crash_moves_to_the_cpu_and_then_says_so() {
        assert_eq!(after_crash(true, 0), Step::OnTheCpu);
        assert_eq!(after_crash(false, 0), Step::Say { repeated: false });
        assert_eq!(after_crash(false, 1), Step::Say { repeated: true });
    }

    /// The height held for a body with no view yet is the one it was measured at, else the guess.
    #[test]
    fn a_body_with_no_view_yet_holds_its_known_height() {
        assert_eq!(reserved_height("u", 1, 0, 700), None);
        let guess = reserved_height("u", 1, 5000, 700).expect("a guess");
        HEIGHTS.with(|heights| heights.borrow_mut().insert(("u".to_owned(), 1), 1234));
        assert_eq!(reserved_height("u", 1, 5000, 700), Some(1234));
        assert_ne!(guess, 1234);
        assert_eq!(reserved_height("u", 2, 5000, 700), Some(guess));
    }

    /// The question bolds the host where it stands: in an address with a name before an `@`, the last one.
    #[test]
    fn the_question_bolds_the_host_where_it_stands() {
        assert_eq!(address_markup("https://evil.net.example@evil.net/a"), "https://evil.net.example@<b>evil.net</b>/a");
        assert_eq!(address_markup("https://shop.dk/a?b=<c>"), "https://<b>shop.dk</b>/a?b=%3Cc%3E");
        assert_eq!(address_markup("tel:+45 <1>"), "tel:+45 &lt;1&gt;");
    }

    /// A link the desktop could not open says so, with its reason when there is one.
    #[test]
    fn a_failed_launch_says_so() {
        assert_eq!(not_opened_words("No application is registered."), "The link could not be opened: No application is registered");
        assert_eq!(not_opened_words(" "), "The link could not be opened");
    }

    #[test]
    fn person_zoom_multiplies_the_fit() {
        assert_eq!(fitting_zoom_with_person(2.0, 600.0, 450.0, 2.0), 1.5);
        assert_eq!(fitting_zoom_with_person(2.0, 2000.0, 200.0, 2.0), 1.0);
        assert_eq!(fitting_zoom_with_person(0.5, 600.0, 450.0, 0.5), 0.375);
    }
}
