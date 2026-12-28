//! Cleaning up on the lab's accounts what an agent made there, where Proton asks for the password (AGENTS.md: an agent
//! removes what it made on a lab account, and nothing else). Removing a calendar asks for Proton's password scope (error
//! 9101), which the app never unlocks: it never sees the password, and its Delete Calendar… opens Proton's page
//! (ARCHITECTURE.md, "Signing in"). `cera-dev delete-calendar` does it for the lab's accounts alone, with their password
//! and authenticator secret from the gitignored `.env.local`, which nothing here prints, logs or writes anywhere.
//!
//! The unlock is the SDK's `PasswordScope::acquire` (third_party/proton-sdk/.../account-api/src/password/api.rs), step
//! for step: the SDK keeps the type in a private module, and its one public way there (`password::submit_totp`) wants
//! the account's keys and key secret as well, which unlocking does not need. The removal is the web calendar's
//! (WebClients, `packages/calendar-settings/settings/CalendarDeleteSection.tsx`): `removeCalendar`, `DELETE
//! calendar/v1/{id}`, for one's own calendar and for a subscription by address alike; then the scope is given back
//! (`lockSensitiveSettings`, `PUT core/v4/users/lock`), as Proton's settings do after a change that needed it.

use std::path::{Path, PathBuf};

use cera_core::calendar::CalendarKind;
use hmac::{Hmac, Mac as _};
use mail_account_api::AccountApi as _;
use mail_account_api::prelude::PutUsersPasswordRequest;
use mail_account_api::shared::SecureString;
use mail_crypto_inbox::proton_crypto_account::proton_crypto::new_srp_provider;
use mail_crypto_inbox::proton_crypto_account::proton_crypto::srp::SRPProvider as _;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};

/// What `.env.local` holds of one lab account, for the unlock alone. No `Debug`, no `Display`: it is never printed.
struct Lab {
    /// Proton's username, as the account signs in with it.
    user: String,
    password: SecureString,
    /// The authenticator's secret, base32 as Proton showed it.
    totp_secret: SecureString,
}

/// Where `.env.local` is: `$CERA_LAB_ENV`, or the first `.env.local` from the current folder up (a worktree has none,
/// so run it from the main checkout or name the file).
fn env_file() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("CERA_LAB_ENV") {
        return Ok(PathBuf::from(path));
    }
    let here = std::env::current_dir().map_err(|error| error.to_string())?;
    here.ancestors()
        .map(|folder| folder.join(".env.local"))
        .find(|path| path.is_file())
        .ok_or_else(|| "no .env.local here or above, and no CERA_LAB_ENV naming it".to_owned())
}

/// The value of `name` in an env file's text: `NAME=value`, quotes taken off.
fn value_of(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix(name)?.strip_prefix('=')?.trim();
        let value = value.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(value);
        let value = value.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')).unwrap_or(value);
        Some(value.to_owned())
    })
}

/// The lab account whose user is `address`'s (its local part, as Proton's username), from the env file at `path`;
/// none for any other account, which cera-dev then refuses.
fn lab_account(path: &Path, address: &str) -> Result<Lab, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{} could not be read: {error}", path.display()))?;
    let local = address.split('@').next().unwrap_or(address);
    for letter in ["A", "B"] {
        let Some(user) = value_of(&text, &format!("CERA_LAB_{letter}_USER")) else { continue };
        if user.is_empty() || !(user.eq_ignore_ascii_case(local) || user.eq_ignore_ascii_case(address)) {
            continue;
        }
        let password = value_of(&text, &format!("CERA_LAB_{letter}_PASSWORD")).filter(|value| !value.is_empty());
        let secret = value_of(&text, &format!("CERA_LAB_{letter}_TOTP_SECRET")).filter(|value| !value.is_empty());
        let (Some(password), Some(secret)) = (password, secret) else {
            return Err(format!("lab account {letter} has no password or authenticator secret in .env.local"));
        };
        return Ok(Lab { user, password: SecureString::from(password), totp_secret: SecureString::from(secret) });
    }
    Err("not one of the lab's accounts in .env.local: cera-dev unlocks no other".to_owned())
}

/// Base32 (RFC 4648), as an authenticator's secret is written: case and spaces ignored, padding allowed.
fn base32(text: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut count = 0;
    let mut out = Vec::new();
    for character in text.chars().filter(|character| !character.is_whitespace() && *character != '=') {
        let value = match character.to_ascii_uppercase() {
            letter @ 'A'..='Z' => letter as u32 - 'A' as u32,
            digit @ '2'..='7' => digit as u32 - '2' as u32 + 26,
            _ => return None,
        };
        bits = (bits << 5) | value;
        count += 5;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}

/// The authenticator's six-digit code for the 30-second step that `unix` seconds fall in (RFC 6238, HMAC-SHA1).
fn totp(secret: &[u8], unix: u64) -> String {
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(secret).expect("HMAC takes a key of any length");
    mac.update(&(unix / 30).to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let offset = usize::from(hash[hash.len() - 1] & 0x0f);
    let number = u32::from_be_bytes([hash[offset] & 0x7f, hash[offset + 1], hash[offset + 2], hash[offset + 3]]);
    format!("{:06}", number % 1_000_000)
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// `cera-dev delete-calendar <account> <calendar>`: removes one calendar a test made on a lab account, as Proton's
/// web calendar removes it, after unlocking Proton's password scope once.
pub async fn delete_calendar(which: &str, calendar_id: &str) -> Result<(), String> {
    // A log at muon's debug level may carry the unlock's request; it is not run with one.
    if std::env::var_os("CERA_LOG").is_some() {
        return Err("delete-calendar is not run with CERA_LOG set, since a log could carry the unlock".into());
    }
    let core = crate::open().await?;
    let account = crate::open_account(&core, which).await?;
    let address = core
        .accounts()
        .await
        .map_err(error)?
        .into_iter()
        .find(|kept| kept.user_id == account.user_id)
        .map(|kept| kept.name)
        .ok_or("the account is not kept")?;
    let lab = lab_account(&env_file()?, &address)?;
    let calendars = account.calendars().await.map_err(error)?;
    let calendar = calendars.iter().find(|calendar| calendar.id == calendar_id).ok_or_else(|| format!("the account has no calendar {calendar_id}"))?;
    match calendar.kind {
        CalendarKind::Mine | CalendarKind::Subscribed => {}
        CalendarKind::Holidays => return Err("a holiday calendar needs no password: cera-dev remove-holidays".into()),
        CalendarKind::Shared => return Err("a calendar shared with the account is left, not removed, and cera-dev does not do it".into()),
    }
    println!("Removing {} ({:?}) ...", calendar.name, calendar.kind);

    // The unlock, as `PasswordScope::acquire` makes it: the SRP challenge, the proof with the authenticator's code,
    // and Proton's proof checked.
    let session = account.lab_session();
    let srp = new_srp_provider();
    let info = mail_account_api::shared::challenge::get_auth_info(session, &lab.user).await.map_err(error)?;
    let proof = srp
        .generate_client_proof(&lab.user, &lab.password, info.version, &info.salt, &info.modulus, &info.server_ephemeral)
        .map_err(error)?;
    let secret = base32(&lab.totp_secret).ok_or("the authenticator secret in .env.local is not base32")?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(error)?.as_secs();
    let request = PutUsersPasswordRequest {
        client_ephemeral: proof.ephemeral.clone(),
        client_proof: proof.proof.clone(),
        srp_session: info.session.clone(),
        two_factor_code: Some(totp(&secret, now)),
        fido2: None,
    };
    let unlocked = session.put_users_password(request).await.map_err(|why| format!("Proton refused the unlock: {why}"))?;
    if !proof.compare_server_proof(&unlocked.server_proof) {
        return Err("Proton's answer to the unlock did not prove itself; nothing removed".into());
    }

    let path = format!("/calendar/v1/{calendar_id}");
    let removed = match HttpReq::new(Method::DELETE, &path).send_with(session).await {
        Ok(response) => response.ok().map(drop).map_err(|why| format!("Proton refused the removal: {why}")),
        Err(why) => Err(format!("the removal did not reach Proton: {why}")),
    };
    // The scope given back either way, as Proton's settings do.
    let locked = match HttpReq::new(Method::PUT, "/core/v4/users/lock").send_with(session).await {
        Ok(response) => response.ok().map(drop).map_err(error),
        Err(why) => Err(error(why)),
    };
    if let Err(why) = locked {
        eprintln!("The password scope was not given back ({why}); it lapses by itself at Proton.");
    }
    removed?;
    println!("Removed.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_is_rfc_6238s() {
        // RFC 6238, appendix B, SHA-1: "12345678901234567890", its eight digits cut to the six an authenticator shows.
        let secret = base32("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").expect("base32");
        assert_eq!(secret, b"12345678901234567890");
        assert_eq!(totp(&secret, 59), "287082");
        assert_eq!(totp(&secret, 1_111_111_109), "081804");
        assert_eq!(totp(&secret, 2_000_000_000), "279037");
    }

    #[test]
    fn base32_takes_spaces_lower_case_and_padding_and_refuses_the_rest() {
        assert_eq!(base32("mzxw 6ytb oi======"), Some(b"foobar".to_vec()));
        assert_eq!(base32("MZXW1"), None);
    }

    #[test]
    fn only_a_lab_accounts_user_is_unlocked() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(".env.local");
        std::fs::write(&path, "CERA_LAB_A_USER=lab-a\nCERA_LAB_A_PASSWORD=\"pw a\"\nCERA_LAB_A_TOTP_SECRET=AAAA\nCERA_LAB_B_USER=lab-b\nCERA_LAB_B_PASSWORD=pw-b\n")
            .expect("written");
        let a = lab_account(&path, "Lab-A@proton.me").expect("lab A");
        assert_eq!((a.user.as_str(), a.password.as_str()), ("lab-a", "pw a"));
        assert!(lab_account(&path, "someone@proton.me").is_err(), "a person's account is refused");
        let refused = lab_account(&path, "lab-b@proton.me").err().expect("no secret for B");
        assert!(!refused.contains("pw-b"), "an error never says a value");
    }
}
