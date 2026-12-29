//! Cera's secrets in the desktop's keyring: the Secret Service through `oo7` (inside a Flatpak, the Secret portal),
//! as Vox Nubis keeps its own. Where Linux has no Secret Service, Cera keeps nothing (PRINCIPLES.md, 5): there is no
//! file to fall back to, and the sign-in says why it cannot keep the account.
//!
//! Every call runs on the keyring's own runtime (one thread, `cera-keyring`), over one bus connection that every call
//! shares and that is made again after a call that failed or gave no answer. The caller waits for the answer on a
//! channel; [`keyring`] puts the core's deadline on it (`cera_core::keyring::Timed`), and past it the waiting calls are
//! let go of ([`Keyring::let_go`]), never waited on for ever (ARCHITECTURE.md, "Linux", the keyring).
//!
//! A locked keyring is unlocked before each use, through the Secret Service's own prompt (KWallet's password dialog on
//! KDE Plasma, the login keyring's on GNOME), as every app that keeps a secret there asks. Never read locked: KWallet
//! answers an item in a locked wallet with an empty secret and no error, which the core refuses
//! (`cera_core::keyring::kept`; ARCHITECTURE.md, "Signing in"). While a prompt is open the deadline is the person's
//! ([`Keyring::prompt_open_since`]).

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use cera_core::keyring::{ExposeSecret, Keyring, KeyringError, Secret};

/// The Secret Service, holding each secret as an item with the app's ID and the secret's name. Every value shares the
/// one runtime and connection.
pub struct SecretService;

/// The Secret Service with the core's deadline on every call: what the app hands the core and uses itself.
#[must_use]
pub fn keyring() -> Arc<dyn Keyring> {
    static TIMED: LazyLock<Arc<dyn Keyring>> = LazyLock::new(|| cera_core::keyring::timed(Arc::new(SecretService)));
    Arc::clone(&TIMED)
}

/// Since when the keyring's prompt has been open, if it is: for the start's page to say what it waits for.
#[must_use]
pub fn prompt_open_since() -> Option<Instant> {
    SHARED.prompts().1
}

/// What the calls share: the bus connection, the prompts open, the calls under way.
struct Shared {
    runtime: tokio::runtime::Runtime,
    connection: Mutex<Option<Arc<oo7::Keyring>>>,
    /// One connection made at a time, and one unlock asked at a time (one prompt, not one per call).
    connecting: tokio::sync::Mutex<()>,
    unlocking: tokio::sync::Mutex<()>,
    /// How many prompts are open, and since when the first.
    prompts: Mutex<(usize, Option<Instant>)>,
    calls: Mutex<Vec<tokio::task::AbortHandle>>,
}

static SHARED: LazyLock<Shared> = LazyLock::new(|| Shared {
    runtime: tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("cera-keyring")
        .enable_all()
        .build()
        .expect("the keyring's runtime"),
    connection: Mutex::default(),
    connecting: tokio::sync::Mutex::default(),
    unlocking: tokio::sync::Mutex::default(),
    prompts: Mutex::default(),
    calls: Mutex::default(),
});

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn prompts(&self) -> (usize, Option<Instant>) {
        *locked(&self.prompts)
    }

    fn forget_connection(&self) {
        locked(&self.connection).take();
    }
}

fn attributes(name: &str) -> [(&'static str, &str); 2] {
    [("application", crate::APP_ID), ("name", name)]
}

fn failed(error: oo7::Error) -> KeyringError {
    KeyringError::failed(error)
}

/// A prompt open while `work` runs: the deadline is then the person's.
async fn prompting<T>(work: impl Future<Output = T>) -> T {
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            let mut prompts = locked(&SHARED.prompts);
            prompts.0 = prompts.0.saturating_sub(1);
            if prompts.0 == 0 {
                prompts.1 = None;
            }
        }
    }
    {
        let mut prompts = locked(&SHARED.prompts);
        prompts.0 += 1;
        prompts.1.get_or_insert_with(Instant::now);
    }
    let _open = Open;
    work.await
}

/// The connection every call shares, made on the first call and after one that failed.
async fn connection() -> Result<Arc<oo7::Keyring>, KeyringError> {
    let _one = SHARED.connecting.lock().await;
    if let Some(connection) = locked(&SHARED.connection).clone() {
        return Ok(connection);
    }
    // Inside a Flatpak, connecting asks the Secret portal for the key, which may show the host keyring's prompt.
    let made = if sandboxed() { prompting(oo7::Keyring::new()).await } else { oo7::Keyring::new().await };
    let made = Arc::new(made.map_err(failed)?);
    locked(&SHARED.connection).replace(Arc::clone(&made));
    Ok(made)
}

fn sandboxed() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

/// The keyring, unlocked: its prompt shown if it is locked. Dismissed, Cera says so and keeps nothing.
async fn unlocked(name: &str) -> Result<Arc<oo7::Keyring>, KeyringError> {
    let keyring = connection().await?;
    if keyring.is_locked().await.map_err(failed)? {
        let _one = SHARED.unlocking.lock().await;
        // Another call may have unlocked it while this one waited.
        if keyring.is_locked().await.map_err(failed)? {
            prompting(keyring.unlock()).await.map_err(|error| refused(name, error))?;
        }
    }
    Ok(keyring)
}

/// A dismissed unlock is the person's choice: said as a locked keyring, not as the bus's error.
fn refused(name: &str, error: oo7::Error) -> KeyringError {
    match error {
        oo7::Error::DBus(oo7::dbus::Error::Dismissed) => KeyringError::locked(name),
        error => failed(error),
    }
}

/// Runs `work` on the keyring's runtime and waits for its end: its answer, or an error when it was let go. A call
/// that failed makes the next one connect anew, as a connection gone bad would fail every call after it.
fn wait<T: Send + 'static>(
    work: impl Future<Output = Result<T, KeyringError>> + Send + 'static,
) -> Result<T, KeyringError> {
    let (sender, answer) = std::sync::mpsc::sync_channel(1);
    let task = SHARED.runtime.spawn(async move {
        let answered = work.await;
        if answered.as_ref().is_err_and(|error| error.trouble() == cera_core::keyring::Trouble::Failed) {
            SHARED.forget_connection();
        }
        let _ = sender.send(answered);
    });
    {
        let mut calls = locked(&SHARED.calls);
        calls.retain(|call| !call.is_finished());
        calls.push(task.abort_handle());
    }
    let receive = || answer.recv().unwrap_or_else(|_| Err(KeyringError::failed("its call was let go: it gave no answer")));
    // Called from a worker of a runtime (not the core's way, which waits on a thread of its own), the runtime moves its
    // other tasks off while this one waits.
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(receive)
        }
        _ => receive(),
    }
}

impl Keyring for SecretService {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        let name = name.to_owned();
        wait(async move {
            let keyring = unlocked(&name).await?;
            // An empty secret is kept as found, for the core to refuse, unless another item has the secret.
            let mut empty = None;
            for item in keyring.search_items(&attributes(&name)).await.map_err(failed)? {
                // An item can be locked in an unlocked collection (the Secret Service allows it).
                if item.is_locked().await.map_err(failed)? {
                    prompting(item.unlock()).await.map_err(|error| refused(&name, error))?;
                }
                let secret = item.secret().await.map_err(failed)?;
                if let Ok(text) = std::str::from_utf8(secret.as_bytes()) {
                    if text.is_empty() {
                        empty = Some(Secret::from(String::new()));
                        continue;
                    }
                    return Ok(Some(Secret::from(text.to_owned())));
                }
            }
            Ok(empty)
        })
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        let name = name.to_owned();
        wait(async move {
            let keyring = unlocked(&name).await?;
            // Replacing the item kept before, if any.
            let label = format!("Cera: {name}");
            keyring.create_item(&label, &attributes(&name), secret.expose_secret(), true).await.map_err(failed)
        })
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        let name = name.to_owned();
        wait(async move {
            let keyring = unlocked(&name).await?;
            keyring.delete(&attributes(&name)).await.map_err(failed)
        })
    }

    fn unlock(&self) -> Result<(), KeyringError> {
        wait(async { unlocked("key").await.map(|_| ()) })
    }

    fn prompt_open_since(&self) -> Option<Instant> {
        prompt_open_since()
    }

    /// The connection is made again by the next call, and every call under way ends with an error: a keyring that
    /// did not answer one would not answer the others on the same connection either.
    fn let_go(&self) {
        SHARED.forget_connection();
        for call in locked(&SHARED.calls).drain(..) {
            call.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use cera_core::keyring::{Keyring as _, KeyringError, Limits, Timed, Trouble};

    /// The start's keyring call, as it ran when a cold start stopped at the keyring: a blocking thread just idle (the
    /// portal's bus connection had one), then `wait` from a task of the runtime, its work awaiting a `spawn_blocking`
    /// (zbus connects the socket so). tokio 1.52.0's blocking pool left that task queued with no thread to run it, in
    /// about one run in five; every run must finish, now that the work runs on the keyring's own runtime.
    #[test]
    fn the_keyrings_wait_finishes_beside_an_idle_blocking_thread() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for run in 0..100 {
            let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
            let finished = runtime.block_on(async {
                tokio::task::spawn_blocking(|| ()).await.unwrap();
                let keyring = tokio::spawn(async {
                    super::wait(async { Ok::<_, KeyringError>(tokio::task::spawn_blocking(|| 1).await.unwrap()) })
                });
                tokio::time::timeout(Duration::from_secs(5), keyring).await
            });
            assert!(matches!(finished, Ok(Ok(Ok(1)))), "run {run}: the keyring's wait never finished");
            runtime.shutdown_timeout(Duration::from_millis(100));
        }
    }

    /// A Secret Service that never answers, in the shape of the real one: its call waits on the keyring's runtime. The
    /// deadline ends the wait, and letting go ends the call itself, so nothing is left waiting.
    struct Silent;

    impl cera_core::keyring::Keyring for Silent {
        fn load(&self, _name: &str) -> Result<Option<cera_core::keyring::Secret>, KeyringError> {
            super::wait(std::future::pending())
        }
        fn store(&self, _name: &str, _secret: cera_core::keyring::Secret) -> Result<(), KeyringError> {
            super::wait(std::future::pending())
        }
        fn delete(&self, _name: &str) -> Result<(), KeyringError> {
            super::wait(std::future::pending())
        }
        fn let_go(&self) {
            super::SecretService.let_go();
        }
    }

    #[test]
    fn a_keyring_that_never_answers_is_said_so_and_let_go() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let silent = std::sync::Arc::new(Silent);
        let timed = Timed::new(silent, Limits { answer: Duration::from_millis(300), prompt: Duration::from_secs(5) });
        let started = std::time::Instant::now();
        let error = timed.load("session-key").expect_err("no answer");
        assert_eq!(error.trouble(), Trouble::NoAnswer, "{error}");
        assert!(started.elapsed() < Duration::from_secs(3), "waited {:?}", started.elapsed());
        // The call left behind was let go of: no call of the keyring's runtime is still under way.
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while super::locked(&super::SHARED.calls).iter().any(|call| !call.is_finished()) {
            assert!(std::time::Instant::now() < deadline, "a call still waits");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A prompt is marked open while its call waits for it, and closed with it, for the deadline to be the person's.
    #[test]
    fn a_prompt_is_open_while_its_call_waits() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let call = std::thread::spawn(|| {
            super::wait(async {
                super::prompting(tokio::time::sleep(Duration::from_millis(300))).await;
                Ok::<_, KeyringError>(7)
            })
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while super::SecretService.prompt_open_since().is_none() {
            assert!(std::time::Instant::now() < deadline, "no prompt opened");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(call.join().unwrap().unwrap(), 7);
        assert!(super::prompt_open_since().is_none(), "the prompt closed with its call");
    }

    /// The tests share the keyring's runtime, and letting go ends every call on it.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
}
