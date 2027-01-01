//! Each account's username and password for the DAV server: made by Cera from a CSPRNG (`rand`'s thread generator,
//! ChaCha seeded by the system, through Proton's crypto as the rest of Cera's random tokens), kept in the platform's
//! keyring (the Secret Service on Linux, the Keychain on the Mac) through the same [`Keyring`] the session's key is
//! kept in, and shown again in Preferences whenever the person looks. A new password replaces the old at once.
//!
//! The server keeps only a SHA-256 of each, and compares a request's with both in constant time ([`Check`]), and for
//! a client that signs in by Digest ([`super::digest`]), the HA1 its response is checked with.

use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use sha2::Digest as _;
use subtle::ConstantTimeEq as _;

use crate::keyring::{ExposeSecret, Keyring, KeyringError, Secret};

/// The start of each account's item's name in the keyring: `dav-<user ID>`.
pub const KEYRING_PREFIX: &str = "dav-";

/// The letters a username and password are made of: lower case and digits, less those read as another (`0o1l`).
const LETTERS: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// How many letters a password has: 32 letters of 32 each, 160 bits.
const PASSWORD_LETTERS: usize = 32;
/// How many random letters follow a username's `cera-`: enough that two accounts never share one.
const USERNAME_LETTERS: usize = 10;

/// An account's username and password.
#[derive(Clone)]
pub struct Credentials {
    pub username: String,
    pub password: Secret,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials").field("username", &self.username).field("password", &"[hidden]").finish()
    }
}

/// `count` letters of [`LETTERS`], each from a random byte: 256 is a multiple of 32, so each letter is as likely.
fn letters(count: usize) -> String {
    let mut out = String::with_capacity(count);
    while out.len() < count {
        for byte in generate_secure_random_bytes::<32>() {
            if out.len() == count {
                break;
            }
            out.push(char::from(LETTERS[usize::from(byte) % LETTERS.len()]));
        }
    }
    out
}

impl Credentials {
    /// A new username and password.
    pub fn generate() -> Self {
        let password = letters(PASSWORD_LETTERS);
        // Grouped by four for reading aloud or typing; the dashes are part of it.
        let grouped: Vec<String> = password.as_bytes().chunks(4).map(|chunk| String::from_utf8_lossy(chunk).into_owned()).collect();
        Self { username: format!("cera-{}", letters(USERNAME_LETTERS)), password: Secret::from(grouped.join("-")) }
    }

    fn keyring_name(user_id: &str) -> String {
        format!("{KEYRING_PREFIX}{user_id}")
    }

    /// The account's credentials as kept, if any.
    pub fn load(keyring: &dyn Keyring, user_id: &str) -> Result<Option<Self>, KeyringError> {
        let name = Self::keyring_name(user_id);
        let Some(kept) = crate::keyring::kept(&name, keyring.load(&name)?)? else { return Ok(None) };
        let Some((username, password)) = kept.expose_secret().split_once('\n') else { return Ok(None) };
        Ok(Some(Self { username: username.to_owned(), password: Secret::from(password.to_owned()) }))
    }

    /// The account's credentials as kept, made and kept first if there are none.
    pub fn load_or_make(keyring: &dyn Keyring, user_id: &str) -> Result<Self, KeyringError> {
        if let Some(kept) = Self::load(keyring, user_id)? {
            return Ok(kept);
        }
        Self::regenerate(keyring, user_id)
    }

    /// New credentials for the account, kept in place of the old.
    pub fn regenerate(keyring: &dyn Keyring, user_id: &str) -> Result<Self, KeyringError> {
        let made = Self::generate();
        let kept = format!("{}\n{}", made.username, made.password.expose_secret());
        keyring.store(&Self::keyring_name(user_id), Secret::from(kept))?;
        Ok(made)
    }

    /// Forgets the account's credentials (the account signed out).
    pub fn forget(keyring: &dyn Keyring, user_id: &str) -> Result<(), KeyringError> {
        keyring.delete(&Self::keyring_name(user_id))
    }

    /// What the server keeps to check a request against.
    pub fn check(&self) -> Check {
        let password = self.password.expose_secret();
        Check {
            username: digest(self.username.as_bytes()),
            password: digest(password.as_bytes()),
            ha1: super::digest::ha1(&self.username, password),
        }
    }
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    sha2::Sha256::digest(bytes).into()
}

/// The SHA-256 of an account's username and password, which a request's are compared with, and the HA1 a Digest
/// response is checked with.
#[derive(Clone)]
pub struct Check {
    username: [u8; 32],
    password: [u8; 32],
    ha1: [u8; 16],
}

impl Check {
    /// Whether `username` and `password` are these, compared in constant time, both always compared.
    pub fn matches(&self, username: &str, password: &str) -> bool {
        let user = digest(username.as_bytes()).ct_eq(&self.username);
        let pass = digest(password.as_bytes()).ct_eq(&self.password);
        bool::from(user & pass)
    }

    /// Whether a Digest response for `method` is this account's, its username and response both always compared.
    pub fn answers(&self, given: &super::digest::Given, method: &str) -> bool {
        let user = bool::from(digest(given.username.as_bytes()).ct_eq(&self.username));
        let response = given.answers(&self.ha1, method);
        user & response
    }
}

/// The username and password of an `Authorization: Basic` header, if it is one.
pub fn basic(header: &str) -> Option<(String, String)> {
    use base64::Engine as _;
    let (scheme, encoded) = header.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = base64::prelude::BASE64_STANDARD.decode(encoded.trim()).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (username, password) = text.split_once(':')?;
    Some((username.to_owned(), password.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyring::InMemory;

    #[test]
    fn credentials_are_long_random_and_kept_found_again() {
        let one = Credentials::generate();
        let two = Credentials::generate();
        assert_ne!(one.username, two.username);
        assert_ne!(one.password.expose_secret(), two.password.expose_secret());
        assert!(one.username.starts_with("cera-") && one.username.len() == 15, "{}", one.username);
        let password = one.password.expose_secret();
        assert_eq!(password.len(), PASSWORD_LETTERS + PASSWORD_LETTERS / 4 - 1, "{password}");
        assert!(password.chars().all(|c| c == '-' || LETTERS.contains(&(c as u8))));
        assert!(!format!("{one:?}").contains(password), "a password never in debug output");

        let keyring = InMemory::default();
        assert!(Credentials::load(&keyring, "user-1").expect("read").is_none());
        let made = Credentials::load_or_make(&keyring, "user-1").expect("made");
        let again = Credentials::load_or_make(&keyring, "user-1").expect("found again");
        assert_eq!((made.username.as_str(), made.password.expose_secret()), (again.username.as_str(), again.password.expose_secret()));
        assert!(Credentials::load(&keyring, "user-2").expect("read").is_none(), "every account its own");
        let fresh = Credentials::regenerate(&keyring, "user-1").expect("regenerated");
        assert_ne!(fresh.password.expose_secret(), made.password.expose_secret());
        assert_eq!(Credentials::load(&keyring, "user-1").expect("read").expect("kept").password.expose_secret(), fresh.password.expose_secret());
        Credentials::forget(&keyring, "user-1").expect("forgotten");
        assert!(Credentials::load(&keyring, "user-1").expect("read").is_none());
    }

    #[test]
    fn a_locked_keyring_keeps_the_credentials_never_makes_new_ones() {
        let keyring = InMemory::default();
        // KWallet's answer for an item in a locked wallet: an empty secret, no error.
        keyring.store("dav-user-1", Secret::from(String::new())).expect("kept");
        let error = Credentials::load_or_make(&keyring, "user-1").expect_err("refused");
        assert!(error.to_string().contains("keyring is locked"), "{error}");
        assert!(keyring.load("dav-user-1").expect("read").expect("still there").expose_secret().is_empty(), "not replaced");
    }

    #[test]
    fn a_check_matches_its_own_alone() {
        let made = Credentials::generate();
        let check = made.check();
        assert!(check.matches(&made.username, made.password.expose_secret()));
        assert!(!check.matches(&made.username, "wrong"));
        assert!(!check.matches("someone", made.password.expose_secret()));
        assert!(!check.matches("", ""));
    }

    #[test]
    fn basic_headers_are_read() {
        assert_eq!(basic("Basic dXNlcjpwYTpzcw=="), Some(("user".to_owned(), "pa:ss".to_owned())));
        assert_eq!(basic("basic   dXNlcjpwYXNz "), Some(("user".to_owned(), "pass".to_owned())));
        assert_eq!(basic("Bearer abc"), None);
        assert_eq!(basic("Basic !!!"), None);
        assert_eq!(basic("Basic dXNlcg=="), None, "no colon");
    }
}
