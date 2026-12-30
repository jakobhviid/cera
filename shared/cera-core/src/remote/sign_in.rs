//! Signing in through Proton's page, for the apps (docs/design/mac-process-model.md, 3, "What crosses", Sign-in): an
//! app asks; the core begins the fork as a GNOME window does (`Core::begin_sign_in`) and gives the page and its code;
//! the app opens the page in the browser from the front and shows the code; the core waits for the person
//! (`SignIn::wait_unless_cancelled`, every [`POLL_INTERVAL`] for [`SIGN_IN_ENDS`], as GNOME's) and, signed in, opens
//! the account and serves it to every app. The requests are a GNOME sign-in's (`tests/core/guard.rs`).
//!
//! One sign-in at a time, as one window has one: a new ask cancels the one waiting, whose app is told it was
//! cancelled; an app that goes cancels its own.

use std::sync::Arc;

use cera_wire::frame::Frame;
use cera_wire::messages::{Ask, FromCore, SignInEnd};
use tokio::sync::{Notify, mpsc};

use super::{Inner, Served};
use crate::account_names::AccountNames;
use crate::sign_in_page;
use crate::sign_in::{POLL_INTERVAL, SIGN_IN_ENDS, SignInError};

/// The sign-in waiting: which connection asked, its ask, and its cancel.
pub(super) struct Waiting {
    connection: u64,
    ask: Ask,
    cancel: Arc<Notify>,
}

impl Waiting {
    pub(super) fn is(&self, connection: u64, ask: Ask) -> bool {
        (self.connection, self.ask) == (connection, ask)
    }
}

async fn send(out: &mpsc::Sender<Frame>, message: &FromCore) {
    if let Ok(frame) = Frame::of(message) {
        let _ = out.send(frame).await;
    }
}

/// The sign-in `ask` of `connection`, from its beginning to its end, each said to `out`.
pub(super) async fn run(inner: Arc<Inner>, connection: u64, ask: Ask, out: mpsc::Sender<Frame>) {
    let ended = |end| FromCore::SignInEnded { ask, end };
    let failed = |words: String| SignInEnd::Ended { page: sign_in_page::ended_page(false, &words, &inner.signed_out_names()) };
    let Some(core) = inner.core() else {
        send(&out, &ended(failed("Cera cannot sign in while it is not open.".to_owned()))).await;
        return;
    };
    let cancel = Arc::new(Notify::new());
    if let Some(earlier) = inner.signing().replace(Waiting { connection, ask, cancel: Arc::clone(&cancel) }) {
        earlier.cancel.notify_one();
    }
    let begun = core.begin_sign_in().await;
    let sign_in = match begun {
        Ok(sign_in) => sign_in,
        Err(error) => {
            inner.done_signing(connection, ask);
            send(&out, &ended(failed(error.words()))).await;
            return;
        }
    };
    let code = sign_in.user_code().to_owned();
    let spoken = sign_in_page::spoken_code(&code);
    send(&out, &FromCore::SignInPage { ask, page: sign_in.url().to_string(), code, spoken, shown: sign_in_page::waiting_page() }).await;
    let waited = sign_in.wait_unless_cancelled(POLL_INTERVAL, SIGN_IN_ENDS, &cancel).await;
    inner.done_signing(connection, ask);
    let end = match waited {
        Ok(signed_in) => match serve_signed_in(&inner, &core, &signed_in.user_id).await {
            Ok(()) => SignInEnd::SignedIn { account: signed_in.user_id },
            Err(words) => failed(words),
        },
        Err(SignInError::AlreadySignedIn(account)) => {
            let label = inner.accounts.borrow().iter().find(|served| served.account.user_id == account).map(|served| served.label.clone());
            let page = sign_in_page::already_page(label.as_deref().unwrap_or("That account"));
            SignInEnd::Already { account, page }
        }
        Err(SignInError::Cancelled) => SignInEnd::Cancelled,
        // Nine minutes passed: GNOME's "The sign-in request ended." page, and a new code one button away.
        Err(SignInError::TimedOut) => SignInEnd::Ended { page: sign_in_page::ended_page(true, "", &[]) },
        Err(error) => failed(error.words()),
    };
    let how = match &end {
        SignInEnd::SignedIn { .. } => "signed in",
        SignInEnd::Already { .. } => "signed in already",
        SignInEnd::Ended { .. } => "ended",
        SignInEnd::Cancelled => "cancelled",
    };
    tracing::info!(how, "an app's sign-in ended");
    send(&out, &ended(end)).await;
}

/// Cancels the sign-in `ask` of `connection`, if it is the one waiting; or any of the connection's, with none.
pub(super) fn cancel(inner: &Inner, connection: u64, ask: Option<Ask>) {
    let signing = inner.signing();
    if let Some(waiting) = signing.as_ref()
        && waiting.connection == connection
        && ask.is_none_or(|ask| ask == waiting.ask)
    {
        waiting.cancel.notify_one();
    }
}

/// Opens the account just signed in and serves it, in place of its row where it was kept (signed out, now in again).
async fn serve_signed_in(inner: &Inner, core: &crate::core::Core, user_id: &str) -> Result<(), String> {
    let open = core.open_account(user_id, true).await.map_err(|error| format!("The account could not be opened: {error}"))?;
    let accounts = core.accounts().await.map_err(|error| format!("The account could not be read: {error}"))?;
    let Some(account) = accounts.into_iter().find(|account| account.user_id == user_id) else {
        return Err("The account signed in is not kept.".to_owned());
    };
    let names = inner.serving.data.as_ref().map(|data| AccountNames::load(&data.join(crate::account_names::FILE))).unwrap_or_default();
    let served = Served { label: names.label(&account), tint: names.tint(user_id), account, open: Some(Arc::new(open)) };
    inner.accounts.send_modify(|kept| {
        let mut now = kept.as_ref().clone();
        match now.iter().position(|row| row.account.user_id == user_id) {
            Some(at) => now[at] = served,
            None => now.push(served),
        }
        *kept = Arc::new(now);
    });
    Ok(())
}
