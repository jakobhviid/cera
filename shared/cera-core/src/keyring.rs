//! Where the platform keeps Cera's secrets (ARCHITECTURE.md, "Signing in"): the Secret Service on Linux, the Keychain
//! on the Mac. A platform gives the core a [`Keyring`]; the core hands it to Proton's SDK as the SDK's own key chain,
//! so no crate but this one sees the SDK's types.
//!
//! The SDK keeps one item here, the key it encrypts every account's tokens and key passphrase with. The password is
//! never kept anywhere.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mail_core_common::db::account::SessionEncryptionKey;
use mail_core_common::os::{KeyChain, KeyChainEntryKind, KeyChainError, StoreInKeyChain as _};

/// A secret, kept out of debug output and wiped from memory when dropped; `expose_secret` reads it.
pub use secrecy::{ExposeSecret, SecretString as Secret};

/// What went wrong with the keyring, for a window to say it in plain words and offer the way on (DESIGN.md, "Keyring
/// trouble at the start").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Locked, its unlock dismissed or refused, or an empty secret given (KWallet's answer for a locked wallet).
    Locked,
    /// No answer within its deadline ([`Limits`]).
    NoAnswer,
    /// It answered, but the key to the accounts kept on this computer is not in it.
    Missing,
    /// It answered with something that is not the key to the accounts kept.
    Unreadable,
    /// Any other failure: no keyring on the bus, the bus's own error.
    Failed,
}

impl Trouble {
    /// How each kind's error begins, so a window can tell it from a message that came through the SDK as text.
    const fn opening(self) -> &'static str {
        match self {
            Self::Locked => LOCKED,
            Self::NoAnswer => "the keyring did not answer",
            Self::Missing => "the keyring has no key for the accounts kept",
            Self::Unreadable => "the keyring's key for the accounts kept cannot be read",
            Self::Failed => "the keyring failed",
        }
    }

    /// The trouble a message tells of, if it tells of the keyring's.
    #[must_use]
    pub fn in_text(text: &str) -> Option<Self> {
        [Self::Locked, Self::NoAnswer, Self::Missing, Self::Unreadable, Self::Failed]
            .into_iter()
            .find(|trouble| text.contains(trouble.opening()))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct KeyringError {
    trouble: Trouble,
    message: String,
}

/// How every locked keyring's error begins, for a window to tell it from another failure.
pub const LOCKED: &str = "the keyring is locked";

impl KeyringError {
    /// The keyring is locked, or gave an empty secret for `name` (KWallet's Secret Service answers so for an item in
    /// a locked wallet, with no error): what to tell the person, rather than the SDK's "The length of the key is
    /// invalid" or a key made anew over the one kept.
    #[must_use]
    pub fn locked(name: &str) -> Self {
        Self {
            trouble: Trouble::Locked,
            message: format!(
                "{LOCKED}, or gave Cera an empty secret for its {name}: unlock the keyring (KWallet on KDE Plasma, the \
                 login keyring on GNOME) and start Cera again"
            ),
        }
    }

    /// The keyring gave no answer for `what` within `waited`.
    #[must_use]
    pub fn no_answer(what: &str, waited: Duration) -> Self {
        Self {
            trouble: Trouble::NoAnswer,
            message: format!("{} in {} s, asked for its {what}", Trouble::NoAnswer.opening(), waited.as_secs()),
        }
    }

    /// The keyring answered with no `name`, though the stores made under it are kept.
    #[must_use]
    pub fn missing(name: &str) -> Self {
        Self { trouble: Trouble::Missing, message: format!("{} (its {name})", Trouble::Missing.opening()) }
    }

    /// The keyring answered with a `name` that is not a key: `why`.
    #[must_use]
    pub fn unreadable(name: &str, why: &str) -> Self {
        Self { trouble: Trouble::Unreadable, message: format!("{} (its {name}): {why}", Trouble::Unreadable.opening()) }
    }

    /// Any other failure of the keyring, said as the keyring said it.
    #[must_use]
    pub fn failed(said: impl std::fmt::Display) -> Self {
        Self { trouble: Trouble::Failed, message: format!("{}: {said}", Trouble::Failed.opening()) }
    }

    #[must_use]
    pub const fn trouble(&self) -> Trouble {
        self.trouble
    }
}

/// What a platform's keyring loaded, as Cera takes it: an empty secret is never a secret kept, nor "nothing kept", since
/// either would lose what is kept (a new session key over the old makes every store unreadable, and they are removed;
/// new DAV credentials over the old lock other apps out). Every `load` of the core goes through this.
pub fn kept(name: &str, loaded: Option<Secret>) -> Result<Option<Secret>, KeyringError> {
    match loaded {
        Some(secret) if secret.expose_secret().trim().is_empty() => Err(KeyringError::locked(name)),
        loaded => Ok(loaded),
    }
}

/// A platform's keyring, holding Cera's secrets by name (`session-key`, ...). Its calls may wait (for the bus, for
/// the person at the keyring's prompt); the core puts a deadline on every one ([`Timed`]).
pub trait Keyring: Send + Sync {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError>;
    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError>;
    /// Removing what is not there is not an error.
    fn delete(&self, name: &str) -> Result<(), KeyringError>;

    /// Asks the keyring to unlock, through its own prompt where it is locked; nothing to do where it is not, or where
    /// a keyring has no lock of its own.
    fn unlock(&self) -> Result<(), KeyringError> {
        Ok(())
    }

    /// Since when the keyring's own prompt has been open, asking the person for the keyring's password, if it is: a
    /// prompt shown is the person's time, not a keyring that does not answer.
    fn prompt_open_since(&self) -> Option<Instant> {
        None
    }

    /// A call gave no answer in time: let go of what the calls share (a bus connection) and of every call still
    /// waiting, so the next starts anew.
    fn let_go(&self) {}

    /// Whether the calls already wait no longer than their deadline (a [`Timed`]).
    fn timed(&self) -> bool {
        false
    }
}

/// How long a keyring's call may take: [`Limits::answer`] with no prompt open, [`Limits::prompt`] while one is.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub answer: Duration,
    pub prompt: Duration,
}

/// The deadlines of every keyring call (ARCHITECTURE.md, "Signing in"). 25 s for an answer, the reply timeout every
/// D-Bus client takes by default (libdbus's and GDBus's), past which the bus's other clients take a service for gone
/// too; a keyring answers in milliseconds, and in a second or two when the bus starts it. Five minutes while its prompt
/// is open, for a person to find and type the keyring's password; a prompt open longer has been left (or never
/// showed), and the window offers Unlock to show it again.
pub const LIMITS: Limits = Limits { answer: Duration::from_secs(25), prompt: Duration::from_secs(5 * 60) };

/// A platform's keyring with a deadline on every call: each runs on a thread of its own, and the caller waits for it
/// no longer than [`Limits`] allows; past that, the call is [`Trouble::NoAnswer`] and the keyring lets go of what it
/// was waiting on. A call left behind ends when the keyring lets it go, or answers.
pub struct Timed {
    keyring: Arc<dyn Keyring>,
    limits: Limits,
}

impl Timed {
    #[must_use]
    pub fn new(keyring: Arc<dyn Keyring>, limits: Limits) -> Self {
        Self { keyring, limits }
    }

    fn call<T: Send + 'static>(
        &self,
        what: &str,
        work: impl FnOnce(&dyn Keyring) -> Result<T, KeyringError> + Send + 'static,
    ) -> Result<T, KeyringError> {
        let (sender, answer) = std::sync::mpsc::sync_channel(1);
        let keyring = Arc::clone(&self.keyring);
        std::thread::Builder::new()
            .name("cera-keyring-call".to_owned())
            .spawn(move || {
                let _ = sender.send(work(&*keyring));
            })
            .map_err(KeyringError::failed)?;
        let started = Instant::now();
        let wait = || {
            use std::sync::mpsc::RecvTimeoutError;
            let tick = (self.limits.answer / 4).min(Duration::from_millis(100));
            // The answer's time runs from the start, and again from a prompt's end.
            let mut quiet_since = started;
            loop {
                match answer.recv_timeout(tick) {
                    Ok(answered) => return answered,
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(KeyringError::failed(format!("its call for the {what} ended with no answer")));
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let now = Instant::now();
                let late = match self.keyring.prompt_open_since() {
                    Some(opened) => {
                        quiet_since = now;
                        now.duration_since(opened) >= self.limits.prompt
                    }
                    None => now.duration_since(quiet_since) >= self.limits.answer,
                };
                if late {
                    tracing::warn!(what, waited = ?started.elapsed(), "the keyring did not answer: let go");
                    self.keyring.let_go();
                    return Err(KeyringError::no_answer(what, started.elapsed()));
                }
            }
        };
        // On a worker of a runtime, the runtime moves its other tasks off while this one waits.
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(wait)
            }
            _ => wait(),
        }
    }
}

impl Keyring for Timed {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        let owned = name.to_owned();
        self.call(name, move |keyring| keyring.load(&owned))
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        let owned = name.to_owned();
        self.call(name, move |keyring| keyring.store(&owned, secret))
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        let owned = name.to_owned();
        self.call(name, move |keyring| keyring.delete(&owned))
    }

    fn unlock(&self) -> Result<(), KeyringError> {
        self.call("unlocking", |keyring| keyring.unlock())
    }

    fn prompt_open_since(&self) -> Option<Instant> {
        self.keyring.prompt_open_since()
    }

    fn let_go(&self) {
        self.keyring.let_go();
    }

    fn timed(&self) -> bool {
        true
    }
}

/// `keyring`, with the deadline of [`LIMITS`] on every call unless it has one already.
#[must_use]
pub fn timed(keyring: Arc<dyn Keyring>) -> Arc<dyn Keyring> {
    if keyring.timed() { keyring } else { Arc::new(Timed::new(keyring, LIMITS)) }
}

/// A keyring in memory, for tests: what it keeps ends with it.
#[derive(Default)]
pub struct InMemory {
    secrets: Mutex<HashMap<String, Secret>>,
}

impl Keyring for InMemory {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        Ok(self.secrets.lock().expect("not poisoned").get(name).cloned())
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        self.secrets.lock().expect("not poisoned").insert(name.to_owned(), secret);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        self.secrets.lock().expect("not poisoned").remove(name);
        Ok(())
    }
}

/// The name each of the SDK's items is kept under.
fn name_of(kind: KeyChainEntryKind) -> &'static str {
    match kind {
        KeyChainEntryKind::EncryptionKey => "session-key",
        KeyChainEntryKind::DeviceKey => "device-key",
        KeyChainEntryKind::PinHash => "pin-hash",
    }
}

/// A platform's keyring as the SDK's key chain, keeping in memory what it loaded or stored. The SDK reads its session
/// key from the key chain on every use (each token it reads, each store it opens, a draft's password): through the
/// keyring each time, that was a bus connection per request, and a keyring locked or hung while Cera runs stopped the
/// request (ARCHITECTURE.md, "Using the SDK"). The key is in the process's memory either way, for SQLCipher.
pub(crate) struct ForSdk {
    keyring: Arc<dyn Keyring>,
    /// What each name was found to hold, none included: only Cera keeps these items.
    held: Mutex<HashMap<&'static str, Option<Secret>>>,
}

impl ForSdk {
    pub(crate) fn new(keyring: Arc<dyn Keyring>) -> Self {
        Self { keyring, held: Mutex::default() }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, HashMap<&'static str, Option<Secret>>> {
        self.held.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The session key the stores and tokens are encrypted with, read from the keyring once; made and kept when there
    /// is none and nothing is kept under one (`stores_kept` false: a first start, or after Remove Accounts), and so
    /// too in place of one that cannot be read. With stores kept, a missing or unreadable key is said as such and
    /// nothing is removed: a keyring that answers wrongly once loses nothing, and the window offers the way out.
    pub(crate) fn session_key(&self, stores_kept: bool) -> Result<SessionEncryptionKey, KeyringError> {
        let name = name_of(KeyChainEntryKind::EncryptionKey);
        let loaded = self.keyring.load(name).and_then(|loaded| kept(name, loaded))?;
        let problem = match loaded {
            Some(text) => match SessionEncryptionKey::from_stored_string(text.clone()) {
                Ok(key) => {
                    self.held().insert(name, Some(text));
                    return Ok(key);
                }
                Err(why) => KeyringError::unreadable(name, &why.to_string()),
            },
            None => KeyringError::missing(name),
        };
        if stores_kept {
            return Err(problem);
        }
        let key = SessionEncryptionKey::random();
        let text = key.to_stored_string();
        self.keyring.store(name, text.clone())?;
        self.held().insert(name, Some(text));
        Ok(key)
    }
}

fn sdk_error(error: KeyringError) -> KeyChainError {
    KeyChainError::new(Box::new(error))
}

impl KeyChain for ForSdk {
    fn store_entry(&self, kind: KeyChainEntryKind, key: Secret) -> Result<(), KeyChainError> {
        let name = name_of(kind);
        self.keyring.store(name, key.clone()).map_err(sdk_error)?;
        self.held().insert(name, Some(key));
        Ok(())
    }

    fn delete_entry(&self, kind: KeyChainEntryKind) -> Result<(), KeyChainError> {
        let name = name_of(kind);
        self.keyring.delete(name).map_err(sdk_error)?;
        self.held().insert(name, None);
        Ok(())
    }

    fn load_entry(&self, kind: KeyChainEntryKind) -> Result<Option<Secret>, KeyChainError> {
        let name = name_of(kind);
        if let Some(held) = self.held().get(name) {
            return Ok(held.clone());
        }
        let loaded = self.keyring.load(name).and_then(|loaded| kept(name, loaded)).map_err(sdk_error)?;
        self.held().insert(name, loaded.clone());
        Ok(loaded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_core_common::db::account::SessionEncryptionKey;
    use mail_core_common::os::KeyChainExt;

    #[test]
    fn the_sdk_keeps_its_session_key_under_one_name() {
        let keyring = Arc::new(InMemory::default());
        let sdk = ForSdk::new(keyring.clone());
        assert!(sdk.load::<SessionEncryptionKey>().unwrap().is_none());
        sdk.store(SessionEncryptionKey::random()).unwrap();
        let kept = keyring.load("session-key").unwrap().expect("kept under session-key");
        assert!(!kept.expose_secret().is_empty());
        assert!(sdk.load::<SessionEncryptionKey>().unwrap().is_some());
        sdk.delete::<SessionEncryptionKey>().unwrap();
        assert!(keyring.load("session-key").unwrap().is_none());
    }

    #[test]
    fn an_empty_secret_is_a_locked_keyring_never_a_key() {
        let keyring = Arc::new(InMemory::default());
        keyring.store("session-key", Secret::from(String::new())).unwrap();
        let error = ForSdk::new(keyring.clone()).load::<SessionEncryptionKey>().err().expect("refused");
        assert!(error.to_string().contains("keyring is locked"), "{error}");
        assert!(kept("session-key", Some(Secret::from(" \n".to_owned()))).is_err());
        assert!(kept("session-key", None).unwrap().is_none());
        assert_eq!(kept("session-key", Some(Secret::from("a".to_owned()))).unwrap().unwrap().expose_secret(), "a");
    }

    /// A keyring whose calls never answer until let go of, and one whose prompt stays open as long as asked.
    #[derive(Default)]
    struct Fake {
        /// How long each call takes, with its prompt open the while if `prompt`.
        takes: Option<Duration>,
        prompt: bool,
        prompt_opened: Mutex<Option<Instant>>,
        let_go: std::sync::atomic::AtomicBool,
        calls: std::sync::atomic::AtomicUsize,
        inner: InMemory,
    }

    impl Fake {
        fn answer(&self) {
            use std::sync::atomic::Ordering;
            self.calls.fetch_add(1, Ordering::SeqCst);
            let started = Instant::now();
            if self.prompt {
                self.prompt_opened.lock().unwrap().replace(started);
            }
            while !self.let_go.load(Ordering::SeqCst) && self.takes.is_none_or(|takes| started.elapsed() < takes) {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.prompt_opened.lock().unwrap().take();
        }
    }

    impl Keyring for Fake {
        fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
            self.answer();
            self.inner.load(name)
        }
        fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
            self.answer();
            self.inner.store(name, secret)
        }
        fn delete(&self, name: &str) -> Result<(), KeyringError> {
            self.answer();
            self.inner.delete(name)
        }
        fn prompt_open_since(&self) -> Option<Instant> {
            *self.prompt_opened.lock().unwrap()
        }
        fn let_go(&self) {
            self.let_go.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    const SHORT: Limits = Limits { answer: Duration::from_millis(200), prompt: Duration::from_millis(1500) };

    #[test]
    fn a_keyring_that_never_answers_is_an_error_of_its_own_in_time() {
        let fake = Arc::new(Fake::default());
        let timed = Timed::new(fake.clone(), SHORT);
        let started = Instant::now();
        let calls: [&dyn Fn() -> Option<KeyringError>; 3] = [
            &|| timed.load("session-key").err(),
            &|| timed.store("session-key", Secret::from("k".to_owned())).err(),
            &|| timed.delete("session-key").err(),
        ];
        for call in calls {
            fake.let_go.store(false, std::sync::atomic::Ordering::SeqCst);
            let error = call().expect("no answer");
            assert_eq!(error.trouble(), Trouble::NoAnswer, "{error}");
            assert_eq!(Trouble::in_text(&format!("the keyring could not be used: {error}")), Some(Trouble::NoAnswer));
            assert!(fake.let_go.load(std::sync::atomic::Ordering::SeqCst), "let go of");
        }
        assert!(started.elapsed() < Duration::from_secs(3), "waited {:?}", started.elapsed());
    }

    #[test]
    fn a_prompt_open_is_the_persons_time_not_a_hang() {
        // Three times the answer's deadline at the prompt, as a person typing the password: answered.
        let fake = Arc::new(Fake { takes: Some(SHORT.answer * 3), prompt: true, ..Fake::default() });
        fake.inner.store("session-key", Secret::from("k".to_owned())).unwrap();
        let kept = Timed::new(fake.clone(), SHORT).load("session-key").expect("answered").expect("kept");
        assert_eq!(kept.expose_secret(), "k");
        assert!(!fake.let_go.load(std::sync::atomic::Ordering::SeqCst));
        // A prompt left open past its own deadline is no answer, and let go of.
        let left = Arc::new(Fake { prompt: true, ..Fake::default() });
        let started = Instant::now();
        let error = Timed::new(left.clone(), SHORT).unlock().err();
        assert!(error.is_none(), "a keyring with no lock of its own unlocks at once");
        let error = Timed::new(left.clone(), SHORT).load("session-key").expect_err("left open");
        assert_eq!(error.trouble(), Trouble::NoAnswer);
        assert!(started.elapsed() >= SHORT.prompt && started.elapsed() < SHORT.prompt * 3, "{:?}", started.elapsed());
        assert!(left.let_go.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn the_sdks_key_is_read_from_the_keyring_once() {
        let fake = Arc::new(Fake { takes: Some(Duration::ZERO), ..Fake::default() });
        let sdk = ForSdk::new(fake.clone());
        let key = sdk.session_key(false).expect("made");
        let calls = fake.calls.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(calls, 2, "read, then kept");
        for _ in 0..5 {
            assert!(sdk.load::<SessionEncryptionKey>().unwrap().is_some());
        }
        assert_eq!(fake.calls.load(std::sync::atomic::Ordering::SeqCst), calls, "from memory");
        assert_eq!(sdk.load::<SessionEncryptionKey>().unwrap().unwrap().to_stored_string().expose_secret(), key.to_stored_string().expose_secret());
    }

    #[test]
    fn a_missing_or_unreadable_key_is_replaced_only_with_nothing_kept_under_it() {
        let keyring = Arc::new(InMemory::default());
        let error = ForSdk::new(keyring.clone()).session_key(true).err().expect("missing");
        assert_eq!(error.trouble(), Trouble::Missing);
        assert!(keyring.load("session-key").unwrap().is_none(), "no key made over the stores kept");
        keyring.store("session-key", Secret::from("not a key".to_owned())).unwrap();
        let error = ForSdk::new(keyring.clone()).session_key(true).err().expect("unreadable");
        assert_eq!(error.trouble(), Trouble::Unreadable, "{error}");
        assert_eq!(keyring.load("session-key").unwrap().unwrap().expose_secret(), "not a key", "left as found");
        let key = ForSdk::new(keyring.clone()).session_key(false).expect("replaced, with nothing kept");
        assert_eq!(keyring.load("session-key").unwrap().unwrap().expose_secret(), key.to_stored_string().expose_secret());
        assert!(ForSdk::new(keyring.clone()).session_key(true).is_ok(), "read back");
    }
}
