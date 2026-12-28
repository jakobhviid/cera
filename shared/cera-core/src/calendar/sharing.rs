//! Sharing a calendar, as the web calendar shares one (WebClients `packages/calendar-settings/settings/
//! CalendarShareSection.tsx`, `CalendarMemberAndInvitationList.tsx`, `shareProton/ShareCalendarModal.tsx`,
//! `shareURL/ShareLinkModal.tsx`, `packages/calendar/sharing/shareProton/shareProton.ts`,
//! `packages/calendar/sharing/shareUrl/shareUrl.ts`, `packages/shared/lib/calendar/crypto/keys/calendarKeys.ts`,
//! `packages/shared/lib/api/calendars.ts`):
//!
//! - **People:** Proton users invited to one of the person's own calendars, each to see all its events or to edit
//!   them. An invitation carries the calendar's passphrase session key encrypted to the invitee's key, and a
//!   signature of that key by the owner's address with the critical context `calendar.sharing.invite`.
//! - **Links:** an address anyone can subscribe to, to see free and busy times only or every event's details. A
//!   link's cache key is encrypted to the calendar's key and only a hash of it goes to Proton; a full link carries a
//!   key that, XORed with the calendar's passphrase, gives Proton the passphrase to read the events with.
//!
//! Both are for a paid Mail plan only: on a free one the web calendar offers an upgrade instead, and so does Cera,
//! asking nothing.

use std::collections::HashSet;

use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE};
use mail_crypto_inbox::proton_crypto::crypto::{
    AsPublicKeyRef as _, DataEncoding, Decryptor as _, DecryptorSync as _, Encryptor as _, EncryptorSync as _, PGPMessage as _,
    PGPProviderSync, Signer as _, SignerSync as _, VerifiedData as _,
};
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_muon::http::Method;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::{CalendarBootstrap, CalendarKind, Keys};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The web calendar's `MAX_CALENDAR_MEMBERS`: people and pending invitations together.
pub const MOST_PEOPLE: usize = 49;
/// The web calendar's `MAX_LINKS_PER_CALENDAR`.
pub const MOST_LINKS: usize = 5;
/// The longest label a link may have (`MAX_CHARS_CLEARTEXT.PURPOSE`).
pub const LABEL_LONGEST: usize = 500;

// The web calendar's `CALENDAR_PERMISSIONS` bits (`packages/shared/lib/calendar/constants.ts`), and its
// `MEMBER_PERMISSIONS` made of them (`packages/calendar/permissions.ts`).
const WRITE: u64 = 16;
const READ: u64 = 32;
const AVAILABILITY: u64 = 64;
const OWNS: u64 = 127;

/// What a person shared with may do with the calendar, in Proton's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// `MEMBER_PERMISSIONS.FULL_VIEW`, the web calendar's choice to start with.
    SeeAll,
    /// `MEMBER_PERMISSIONS.EDIT`.
    Edit,
}

impl Access {
    fn bits(self) -> u64 {
        match self {
            Self::SeeAll => READ + AVAILABILITY,
            Self::Edit => WRITE + READ + AVAILABILITY,
        }
    }

    fn of(bits: u64) -> Self {
        if bits & WRITE == WRITE { Self::Edit } else { Self::SeeAll }
    }

    /// The web calendar's words for it in the list of people (`CalendarMemberRow`).
    pub fn words(self) -> &'static str {
        match self {
            Self::SeeAll => "See all event details",
            Self::Edit => "Edit event details",
        }
    }
}

/// Where a person shared with stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// They accepted: a member of the calendar.
    Member,
    /// Invited, not answered yet ("Invite sent").
    Invited,
    /// They declined ("Declined"); the invitation stays until deleted.
    Declined,
}

/// One person the calendar is shared with, or was offered to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedWith {
    /// The member's ID, or the invitation's.
    pub id: String,
    pub email: String,
    pub access: Access,
    pub standing: Standing,
}

impl SharedWith {
    /// The web calendar's status words, none for a member.
    pub fn status(&self) -> Option<&'static str> {
        match self.standing {
            Standing::Member => None,
            Standing::Invited => Some("Invite sent"),
            Standing::Declined => Some("Declined"),
        }
    }
}

/// What a link lets its holder see (the web calendar's `ACCESS_LEVEL`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkAccess {
    /// Free and busy times only, the web calendar's choice to start with.
    Limited,
    /// Every event's details.
    Full,
}

impl LinkAccess {
    fn level(self) -> u64 {
        match self {
            Self::Limited => 0,
            Self::Full => 1,
        }
    }

    /// The web calendar's words for it (`ShareLinkModal`).
    pub fn words(self) -> &'static str {
        match self {
            Self::Limited => "Limited view (see only free/busy)",
            Self::Full => "Full view (see all event details)",
        }
    }
}

/// One link to the calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedLink {
    pub id: String,
    pub access: LinkAccess,
    /// The person's own label, which only they see.
    pub label: Option<String>,
    /// The address to give; empty when it could not be made again (the reason is logged).
    pub link: String,
    /// When it was made, in seconds since 1970.
    pub made: i64,
}

/// Who and what one calendar is shared with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sharing {
    pub people: Vec<SharedWith>,
    pub links: Vec<SharedLink>,
}

impl Sharing {
    /// Whether one more person may be invited: members and pending invitations count, as in the web calendar.
    pub fn may_invite(&self) -> bool {
        self.people.iter().filter(|person| person.standing != Standing::Declined).count() < MOST_PEOPLE
    }

    pub fn may_link(&self) -> bool {
        self.links.len() < MOST_LINKS
    }
}

/// The words of the web calendar's upgrade notice, shown in place of sharing on a free plan.
pub const UPGRADE_TO_SHARE: &str = "Upgrade to a Mail paid plan to share your calendar.";

fn refused(message: impl Into<String>) -> MailError {
    MailError::Proton(Problem::Refused { code: 2000, message: message.into() })
}

/// The web calendar's `getSHA256Base64String(salt + cacheKey)`.
fn cache_key_hash(salt: &str, cache_key: &str) -> String {
    BASE64_STANDARD.encode(Sha256::digest(format!("{salt}{cache_key}").as_bytes()))
}

/// The web calendar's `xorEncryptDecrypt`: each byte of `data` with the key's, the key repeated.
fn xor(key: &[u8], data: &[u8]) -> Vec<u8> {
    data.iter().zip(key.iter().cycle()).map(|(byte, with)| byte ^ with).collect()
}

/// `encodeURIComponent` for base64 text: of its characters only `+`, `/` and `=` are escaped.
fn uri_component(text: &str) -> String {
    text.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D")
}

/// The web calendar's `buildLink`: `calendar.proton.me` always, as a link made elsewhere would not work.
pub(crate) fn build_link(url_id: &str, cache_key: &str, passphrase_key: Option<&[u8]>) -> String {
    let base = format!("https://calendar.proton.me/api/calendar/v1/url/{url_id}/calendar.ics");
    let cache = uri_component(cache_key);
    match passphrase_key {
        Some(key) => format!("{base}?CacheKey={cache}&PassphraseKey={}", uri_component(&BASE64_URL_SAFE.encode(key))),
        None => format!("{base}?CacheKey={cache}"),
    }
}

/// Whether `email` is plausibly an address, as the web calendar's `validateEmailAddress` checks before asking.
fn plausible(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else { return false };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') && !email.chars().any(char::is_whitespace)
}

/// How the web calendar compares two Proton addresses (`canonicalizeInternalEmail`): case, and dots and `+` tags
/// of the local part, do not count.
fn canonical(email: &str) -> String {
    let email = email.trim().to_lowercase();
    match email.rsplit_once('@') {
        Some((local, domain)) => {
            let local = local.split('+').next().unwrap_or_default().replace(['.', '-', '_'], "");
            format!("{local}@{domain}")
        }
        None => email,
    }
}

/// The calendar's passphrase message for the person's member, and its session key decrypted with their address's
/// keys (`decryptPassphraseSessionKey`).
fn passphrase_session_key<P: PGPProviderSync>(pgp: &P, keys: &Keys<P>, bootstrap: &CalendarBootstrap) -> Result<P::SessionKey, MailError> {
    let member = bootstrap.member();
    let armored = bootstrap
        .passphrase
        .for_member(&member.id)
        .ok_or_else(|| MailError::Sdk("the calendar has no passphrase for the person's membership".to_owned()))?;
    let message = pgp.pgp_message_import(armored.passphrase.as_bytes(), DataEncoding::Armor).map_err(sdk)?;
    let address: &[_] = &keys.member;
    pgp.new_decryptor().with_decryption_key_refs(address).decrypt_session_key(message.as_key_packets()).map_err(sdk)
}

/// The calendar's passphrase itself, as text (`decryptPassphrase`).
fn passphrase<P: PGPProviderSync>(pgp: &P, keys: &Keys<P>, bootstrap: &CalendarBootstrap) -> Result<String, MailError> {
    let member = bootstrap.member();
    let armored = bootstrap
        .passphrase
        .for_member(&member.id)
        .ok_or_else(|| MailError::Sdk("the calendar has no passphrase for the person's membership".to_owned()))?;
    let address: &[_] = &keys.member;
    let plain = pgp.new_decryptor().with_decryption_key_refs(address).decrypt(armored.passphrase.as_bytes(), DataEncoding::Armor).map_err(sdk)?;
    String::from_utf8(plain.into_vec()).map_err(sdk)
}

/// The invitation's signature (`encryptPassphraseSessionKey`): the passphrase session key's bytes, signed by the
/// owner's address with the critical context `calendar.sharing.invite`, armored.
fn invitation_signature<P: PGPProviderSync>(pgp: &P, keys: &Keys<P>, session_key: &P::SessionKey) -> Result<String, MailError> {
    let signer_key = keys.member.primary_default().ok_or_else(|| MailError::Sdk("the address has no key".to_owned()))?;
    let context = pgp.new_signing_context("calendar.sharing.invite".to_owned(), true);
    let (raw, _) = pgp.session_key_export(session_key).map_err(sdk)?;
    let signature = pgp
        .new_signer()
        .with_signing_key(&signer_key.private_key)
        .with_signing_context(&context)
        .sign_detached(raw.as_ref(), DataEncoding::Armor)
        .map_err(sdk)?;
    String::from_utf8(signature).map_err(sdk)
}

impl OpenAccount {
    /// Whether the account may share calendars: a paid Mail plan, as the web calendar's `hasPaidMail` says. Asks
    /// nothing.
    pub async fn can_share_calendars(&self) -> Result<bool, MailError> {
        Ok(self.context().user().await.map_err(sdk)?.has_paid_mail_plan())
    }

    /// The calendar `calendar_id` is one of the person's own and they may share it; else the reason, asking nothing.
    async fn shareable(&self, calendar_id: &str) -> Result<(), MailError> {
        let calendars = self.calendars().await?;
        let Some(calendar) = calendars.iter().find(|calendar| calendar.id == calendar_id) else {
            return Err(refused("The calendar does not exist"));
        };
        if calendar.kind != CalendarKind::Mine {
            return Err(MailError::Unsupported("sharing a calendar that is not the person's own"));
        }
        if !self.can_share_calendars().await? {
            return Err(refused(UPGRADE_TO_SHARE));
        }
        Ok(())
    }

    /// Who and what the calendar `calendar_id` is shared with, as the web calendar's settings read it: its members
    /// but the owner, its invitations but those accepted (each accepted one is a member), and its links, each made
    /// again from its encrypted cache key. Three requests; the calendar's keys come from the store.
    pub async fn calendar_sharing(&self, calendar_id: &str) -> Result<Sharing, MailError> {
        self.shareable(calendar_id).await?;
        let people = self.calendar_sharing_people(calendar_id).await?;
        let urls = self.calendar_get(&format!("/calendar/v1/{calendar_id}/urls")).await?;
        let urls = urls["CalendarUrls"].as_array().cloned().unwrap_or_default();
        let links = if urls.is_empty() { Vec::new() } else { self.links_of(calendar_id, &urls).await? };
        Ok(Sharing { people, links })
    }

    /// The links Proton listed, each made again as the web calendar's `transformLinkFromAPI` does.
    async fn links_of(&self, calendar_id: &str, urls: &[Value]) -> Result<Vec<SharedLink>, MailError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) = self.unlocked(&pgp, calendar_id).await?;
        let passphrase = passphrase(&pgp, &keys, &bootstrap)?;
        let decrypt = |armored: &str| -> Result<String, MailError> {
            let plain = pgp
                .new_decryptor()
                .with_decryption_key(&keys.calendar.private_key)
                .decrypt(armored.as_bytes(), DataEncoding::Armor)
                .map_err(sdk)?;
            String::from_utf8(plain.into_vec()).map_err(sdk)
        };
        Ok(urls
            .iter()
            .map(|url| {
                let id = url["CalendarUrlID"].as_str().unwrap_or_default().to_owned();
                let access = if url["AccessLevel"].as_u64() == Some(1) { LinkAccess::Full } else { LinkAccess::Limited };
                let label = url["EncryptedPurpose"].as_str().and_then(|purpose| {
                    decrypt(purpose).map_err(|error| tracing::warn!("a calendar link's label could not be read: {error}")).ok()
                });
                let made = || -> Result<String, MailError> {
                    let cache_key = decrypt(url["EncryptedCacheKey"].as_str().unwrap_or_default())?;
                    let passphrase_key = match url["EncryptedPassphrase"].as_str() {
                        Some(sealed) => {
                            Some(xor(&BASE64_STANDARD.decode(&passphrase).map_err(sdk)?, &BASE64_STANDARD.decode(sealed).map_err(sdk)?))
                        }
                        None => None,
                    };
                    Ok(build_link(&id, &cache_key, if access == LinkAccess::Full { passphrase_key.as_deref() } else { None }))
                };
                let link = made().unwrap_or_else(|error| {
                    tracing::warn!("a calendar link could not be made again: {error}");
                    String::new()
                });
                SharedLink { id, access, label, link, made: url["CreateTime"].as_i64().unwrap_or_default() }
            })
            .collect())
    }

    /// Invites `emails` to the calendar `calendar_id` with `access`, as the web calendar's Share does: each must be
    /// a Proton account with a key (asked as a message to them would ask), none the person's own or already
    /// invited; then one request for all of them. A refusal names the address and says why in the web calendar's
    /// words, and nothing is sent. Gives the invitations made.
    pub async fn share_calendar(&self, calendar_id: &str, emails: &[String], access: Access) -> Result<Vec<SharedWith>, MailError> {
        self.shareable(calendar_id).await?;
        let mut wanted: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for email in emails.iter().map(|email| email.trim()).filter(|email| !email.is_empty()) {
            if seen.insert(canonical(email)) {
                wanted.push(email.to_owned());
            }
        }
        if wanted.is_empty() {
            return Err(refused("Enter an email address"));
        }
        let tether = self.context().user_stash().connection();
        // The person's own addresses: those they send from, compared as Proton compares them, and any other kept.
        let own: HashSet<String> = mail_core_common::models::Address::all_send_enabled(&tether)
            .await
            .map_err(sdk)?
            .into_iter()
            .map(|address| canonical(address.email.as_str()))
            .collect();
        for email in &wanted {
            if own.contains(&canonical(email)) || mail_core_common::models::Address::by_email(email, &tether).await.map_err(sdk)?.is_some() {
                return Err(refused(format!("{email}: You already have access to this calendar")));
            }
        }
        let sharing = self.calendar_sharing_people(calendar_id).await?;
        if let Some(email) = wanted.iter().find(|email| {
            sharing.iter().any(|person| person.standing != Standing::Declined && canonical(&person.email) == canonical(email))
        }) {
            return Err(refused(format!("{email}: Already a member of this calendar")));
        }
        let taken = sharing.iter().filter(|person| person.standing != Standing::Declined).count();
        if taken + wanted.len() > MOST_PEOPLE {
            return Err(refused(format!("You have exceeded the maximum of {MOST_PEOPLE} members per calendar")));
        }
        if let Some(email) = wanted.iter().find(|email| !plausible(email)) {
            return Err(refused(format!("{email}: The address might be misspelled")));
        }

        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let settings = mail_common::models::MailSettings::get_or_default(&tether).await;
        let mut members = Vec::new();
        let (bootstrap, keys) = self.unlocked(&pgp, calendar_id).await?;
        let session_key = passphrase_session_key(&pgp, &keys, &bootstrap)?;
        for email in &wanted {
            let preferences = self
                .context()
                .recipient_send_preferences(
                    &pgp,
                    &tether,
                    email.as_str().into(),
                    settings.crypto_mail_settings(),
                    mail_crypto_inbox::keys::ComposerPreference::default(),
                    mail_core_common::services::crypto_key_service::mail_core_key_manager::PublicAddressKeyApiFetchPolicy::AllowCachedFallback,
                    mail_core_common::services::crypto_key_service::mail_core_key_manager::PublicAddressKeyContactFetchPolicy::AllowCachedFallback,
                )
                .await
                .map_err(|error| match Problem::of(&error) {
                    Some(Problem::Offline) => MailError::Proton(Problem::Offline),
                    _ => refused(format!("{email}: Account does not exist")),
                })?;
            if preferences.pgp_scheme != mail_crypto_inbox::keys::PackageCryptoType::ProtonMail {
                return Err(refused(format!("{email}: Not a Proton account")));
            }
            let Some(key) = preferences.selected_key.as_ref() else {
                return Err(refused(format!("{email}: Intended recipient does not support calendar sharing")));
            };
            let packet = pgp.new_encryptor().with_encryption_key(key).encrypt_session_key(&session_key).map_err(sdk)?;
            members.push(json!({ "Email": email, "PassphraseKeyPacket": BASE64_STANDARD.encode(packet), "Permissions": access.bits() }));
        }
        let signature = invitation_signature(&pgp, &keys, &session_key)?;
        let body = json!({ "AddressID": bootstrap.member().address_id.to_string(), "Signature": signature, "Members": members });
        let answer = self.calendar_send(Method::POST, &format!("/calendar/v1/{calendar_id}/members"), body).await?;
        Ok(answer["Invitations"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|invitation| SharedWith {
                id: invitation["CalendarInvitationID"].as_str().unwrap_or_default().to_owned(),
                email: invitation["Email"].as_str().unwrap_or_default().to_owned(),
                access: Access::of(invitation["Permissions"].as_u64().unwrap_or(access.bits())),
                standing: Standing::Invited,
            })
            .collect())
    }

    /// The people only, for the checks before inviting (two requests, no keys).
    async fn calendar_sharing_people(&self, calendar_id: &str) -> Result<Vec<SharedWith>, MailError> {
        let members = self.calendar_get(&format!("/calendar/v1/{calendar_id}/members/all")).await?;
        let invitations = self.calendar_get(&format!("/calendar/v1/{calendar_id}/invitations")).await?;
        let mut people: Vec<SharedWith> = members["Members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|member| member["Permissions"].as_u64() != Some(OWNS))
            .map(|member| SharedWith {
                id: member["ID"].as_str().unwrap_or_default().to_owned(),
                email: member["Email"].as_str().unwrap_or_default().to_owned(),
                access: Access::of(member["Permissions"].as_u64().unwrap_or_default()),
                standing: Standing::Member,
            })
            .collect();
        people.extend(invitations["Invitations"].as_array().into_iter().flatten().filter_map(|invitation| {
            let standing = match invitation["Status"].as_u64() {
                Some(0) => Standing::Invited,
                Some(2) => Standing::Declined,
                _ => return None,
            };
            Some(SharedWith {
                id: invitation["CalendarInvitationID"].as_str().unwrap_or_default().to_owned(),
                email: invitation["Email"].as_str().unwrap_or_default().to_owned(),
                access: Access::of(invitation["Permissions"].as_u64().unwrap_or_default()),
                standing,
            })
        }));
        Ok(people)
    }

    /// Changes what `person` may do with the calendar: a member's permission, or a pending invitation's. One
    /// request, none when it is already so.
    pub async fn change_access(&self, calendar_id: &str, person: &SharedWith, access: Access) -> Result<(), MailError> {
        if person.access == access {
            return Ok(());
        }
        let path = match person.standing {
            Standing::Member => format!("/calendar/v1/{calendar_id}/members/{}/permission", person.id),
            Standing::Invited => format!("/calendar/v1/{calendar_id}/invitations/{}", person.id),
            Standing::Declined => return Err(MailError::Unsupported("changing a declined invitation")),
        };
        self.calendar_send(Method::PUT, &path, json!({ "Permissions": access.bits() })).await.map(|_| ())
    }

    /// Stops sharing with `person`: a member removed ("Member deleted"), an invitation revoked or a declined one
    /// deleted. One request.
    pub async fn stop_sharing(&self, calendar_id: &str, person: &SharedWith) -> Result<(), MailError> {
        let path = match person.standing {
            Standing::Member => format!("/calendar/v1/{calendar_id}/members/{}", person.id),
            Standing::Invited | Standing::Declined => format!("/calendar/v1/{calendar_id}/invitations/{}", person.id),
        };
        self.calendar_send(Method::DELETE, &path, Value::Null).await.map(|_| ())
    }

    /// Makes a link to the calendar `calendar_id` with `access` and the person's `label` (empty for none), as the
    /// web calendar's Create link does (`getCreatePublicLinkPayload`). One request, and for a full link the
    /// calendar's passphrase ID read with its settings (kept). Gives the link.
    pub async fn make_link(&self, calendar_id: &str, access: LinkAccess, label: &str) -> Result<SharedLink, MailError> {
        self.shareable(calendar_id).await?;
        let label = label.trim_end();
        if label.chars().count() > LABEL_LONGEST {
            return Err(refused(format!("A label is at most {LABEL_LONGEST} characters")));
        }
        // The passphrase ID first: its answer is the calendar's bootstrap too, which the keys are then read from.
        let passphrase_id = match access {
            LinkAccess::Full => Some(self.passphrase_id(calendar_id).await?),
            LinkAccess::Limited => None,
        };
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) = self.unlocked(&pgp, calendar_id).await?;
        let passphrase_key = generate_secure_random_bytes::<32>();
        let sealed_passphrase = match access {
            LinkAccess::Full => {
                let passphrase = BASE64_STANDARD.decode(passphrase(&pgp, &keys, &bootstrap)?).map_err(sdk)?;
                Some(BASE64_STANDARD.encode(xor(&passphrase_key, &passphrase)))
            }
            LinkAccess::Limited => None,
        };
        let salt = BASE64_STANDARD.encode(generate_secure_random_bytes::<8>());
        let cache_key = BASE64_URL_SAFE.encode(generate_secure_random_bytes::<16>());
        let encrypt = |text: &str| -> Result<String, MailError> {
            let message = pgp.new_encryptor().with_encryption_key(keys.calendar.public_key.as_public_key()).with_utf8().encrypt(text).map_err(sdk)?;
            String::from_utf8(message.armor().map_err(sdk)?).map_err(sdk)
        };
        let purpose = if label.is_empty() { None } else { Some(encrypt(label)?) };
        let body = json!({
            "AccessLevel": access.level(),
            "CacheKeySalt": salt,
            "CacheKeyHash": cache_key_hash(&salt, &cache_key),
            "EncryptedPassphrase": sealed_passphrase,
            "EncryptedPurpose": purpose,
            "EncryptedCacheKey": encrypt(&cache_key)?,
            "PassphraseID": passphrase_id,
        });
        let answer = self.calendar_send(Method::POST, &format!("/calendar/v1/{calendar_id}/urls"), body).await?;
        let made = &answer["CalendarUrl"];
        let id = made["CalendarUrlID"].as_str().ok_or_else(|| MailError::Sdk("Proton gave the link no ID".to_owned()))?.to_owned();
        let link = build_link(&id, &cache_key, (access == LinkAccess::Full).then_some(&passphrase_key[..]));
        Ok(SharedLink {
            id,
            access,
            label: (!label.is_empty()).then(|| label.to_owned()),
            link,
            made: made["CreateTime"].as_i64().unwrap_or_default(),
        })
    }

    /// The ID of the calendar's passphrase, which a full link names. The SDK's bootstrap drops it, so it is read
    /// from Proton's own answer, with the calendar's settings (`calendar_details`, kept).
    async fn passphrase_id(&self, calendar_id: &str) -> Result<String, MailError> {
        self.calendar_details(calendar_id).await?;
        self.calendar_list()
            .passphrase_ids
            .lock()
            .expect("not poisoned")
            .get(calendar_id)
            .cloned()
            .ok_or_else(|| MailError::Sdk("Proton gave the calendar's passphrase no ID".to_owned()))
    }

    /// Changes a link's label (empty for none). One request.
    pub async fn relabel_link(&self, calendar_id: &str, link_id: &str, label: &str) -> Result<(), MailError> {
        let label = label.trim_end();
        if label.chars().count() > LABEL_LONGEST {
            return Err(refused(format!("A label is at most {LABEL_LONGEST} characters")));
        }
        let purpose = if label.is_empty() {
            Value::Null
        } else {
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let (_, keys) = self.unlocked(&pgp, calendar_id).await?;
            let message =
                pgp.new_encryptor().with_encryption_key(keys.calendar.public_key.as_public_key()).with_utf8().encrypt(label).map_err(sdk)?;
            json!(String::from_utf8(message.armor().map_err(sdk)?).map_err(sdk)?)
        };
        self.calendar_send(Method::PUT, &format!("/calendar/v1/{calendar_id}/urls/{link_id}"), json!({ "EncryptedPurpose": purpose }))
            .await
            .map(|_| ())
    }

    /// Deletes a link: whoever holds it sees nothing more. One request.
    pub async fn delete_link(&self, calendar_id: &str, link_id: &str) -> Result<(), MailError> {
        self.calendar_send(Method::DELETE, &format!("/calendar/v1/{calendar_id}/urls/{link_id}"), Value::Null).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The web calendar's hash: SHA-256 of the salt and the key, base64.
    #[test]
    fn a_cache_key_is_hashed_with_its_salt_as_the_web_calendar_hashes_it() {
        // echo -n 'c2FsdA==key' | sha256sum, then base64 of the bytes.
        assert_eq!(cache_key_hash("c2FsdA==", "key"), BASE64_STANDARD.encode(Sha256::digest(b"c2FsdA==key")));
        assert_ne!(cache_key_hash("a", "b"), cache_key_hash("b", "a"));
    }

    /// XOR undoes itself: the passphrase key and the sealed passphrase give the passphrase back.
    #[test]
    fn a_sealed_passphrase_opens_with_its_key() {
        let key = [7u8; 32];
        let passphrase: Vec<u8> = (0..32).collect();
        assert_eq!(xor(&key, &xor(&key, &passphrase)), passphrase);
    }

    #[test]
    fn a_link_names_its_cache_key_and_a_full_one_its_passphrase_key() {
        let limited = build_link("u1", "a-b_c=", None);
        assert_eq!(limited, "https://calendar.proton.me/api/calendar/v1/url/u1/calendar.ics?CacheKey=a-b_c%3D");
        let full = build_link("u1", "k", Some(&[0xfb, 0xff]));
        assert_eq!(full, "https://calendar.proton.me/api/calendar/v1/url/u1/calendar.ics?CacheKey=k&PassphraseKey=-_8%3D");
    }

    #[test]
    fn proton_addresses_compare_without_case_dots_or_tags() {
        assert_eq!(canonical("Jane.Doe+cal@Proton.me"), canonical("janedoe@proton.me"));
        assert_ne!(canonical("jane@proton.me"), canonical("jane@pm.me"));
        assert!(plausible("jane@proton.me"));
        assert!(!plausible("jane@proton"));
        assert!(!plausible("jane proton.me"));
    }

    #[test]
    fn access_is_read_from_the_permission_bits() {
        assert_eq!(Access::of(96), Access::SeeAll);
        assert_eq!(Access::of(AVAILABILITY), Access::SeeAll);
        assert_eq!(Access::of(112), Access::Edit);
        assert_eq!(Access::SeeAll.bits(), 96);
        assert_eq!(Access::Edit.bits(), 112);
    }
}
