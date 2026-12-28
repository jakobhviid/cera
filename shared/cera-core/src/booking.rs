//! Proton Calendar's booking pages (DESIGN.md, "Booking pages"; ARCHITECTURE.md, "Booking pages"): pages where others
//! book a time in one of the person's calendars, listed, read, made, changed and deleted as Proton's web calendar
//! does it, with the SDK's OpenPGP and keys and its HKDF (`proton_crypto_subtle::hkdf`), nothing of Cera's own.
//!
//! A page is a random 32-byte secret, which only its link holds (`https://calendar.proton.me/bookings#<secret>`):
//! - the page's ID at Proton (`BookingUID`) is derived from it by HKDF-SHA256 (`bookings.booking_id`);
//! - the page's words (title, notes, place, whether a Proton Meet link is made) are sealed with a password derived
//!   from it and a salt kept at Proton (`bookings.booking_key.<calendar>`), signed by the calendar's address;
//! - the secret itself is sealed to the calendar's address key and signed (`EncryptedSecret`), so the person's own apps
//!   can give the link again;
//! - each slot's times are signed (`DetachedSignature`) and the calendar's key's fingerprints too
//!   (`CalendarKeySignature`), so a guest knows the page is the person's.
//!
//! Each signature is bound to its context (`bookings.slot.<uid>`, `bookings.content.<uid>`, `bookings.calendarKey.<uid>`,
//! `bookings.secret.<calendar>`). The words are JSON with their keys in order, as the web app writes them.
//!
//! A booked time arrives as an event in the page's calendar carrying `X-PM-BOOKINGUID` ([`booked_uid`]), which the
//! windows mark as booked through the page.
//!
//! Ported from Proton's web apps (WebClients, GPL-3.0): `packages/calendar/api/calendarBookings.ts`,
//! `packages/calendar/interfaces/Bookings.ts`, `packages/calendar/bookings/crypto/` (`bookingEncryption.ts`,
//! `bookingDecryption.ts`, `bookingVerification.ts`, `bookingEncryptionHelpers.ts`, `cryptoHelpers.ts`),
//! `packages/calendar/bookings/store/` (`internalBookingSlice.ts`, `internalBookingActions.ts`, `calendarHelper.ts`,
//! `bookingsOrigin.ts`), `packages/calendar/bookings/eligibility.ts`, `packages/calendar/bookings/types.ts`, and
//! `applications/calendar/src/app/containers/bookings/utils/` (`slot/slotHelpers.ts`, `range/rangeHelpers.ts`'s
//! `generateRangeFromSlots`, `form/formHelpers.ts`'s `validateFormData`), with `bookingSubmissionUtils.ts` for the
//! booked event's `X-PM-BOOKINGUID`.

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE};
use mail_core_common::models::Address;
use mail_crypto_calendar::LockedCalendarKey;
use mail_crypto_inbox::proton_crypto::crypto::{
    AccessKeyInfo as _, DataEncoding, Decryptor as _, DecryptorSync as _, Encryptor as _, EncryptorSync as _, PGPProviderSync,
    Signer as _, SignerSync as _, VerifiedData as _, Verifier as _, VerifierSync as _,
};
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_crypto_inbox::proton_crypto_account::keys::{AddressKeySelector, UnlockedAddressKeys};
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use serde::Serialize;
use serde_json::{Value, json};

use crate::calendar::{CalendarInfo, CalendarKind};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// Where a page's link points: the web calendar, which shows the page to whoever books (`getBookingsOrigin`).
pub const BOOKINGS_ORIGIN: &str = "https://calendar.proton.me";
/// The most slots a page holds (`MAX_BOOKING_SLOTS`).
pub const MOST_SLOTS: usize = 200;
/// The most pages any plan has (`MAX_BOOKING_PAGES`).
pub const MOST_PAGES: usize = 25;
/// The lengths a booked meeting may have, in minutes (`getBookingEventDurationOptions`).
pub const LENGTHS: [i64; 5] = [15, 30, 60, 90, 120];
/// A new page's length when the calendar has none of these (`DEFAULT_EVENT_DURATION`).
pub const DEFAULT_LENGTH: i64 = 30;
/// The rule a weekly page's slots repeat by (`encryptBookingSlots`).
const WEEKLY: &str = "FREQ=WEEKLY";
/// How long the list of pages is kept before a look asks Proton again, as the calendars' list is kept.
const LIST_KEPT: Duration = Duration::from_secs(5 * 60);

/// The web calendar's words where a plan has no booking pages (`UpsellBookings.tsx`, Mail's plans).
pub const UPGRADE_FOR_BOOKINGS: &str = "Booking pages come with a paid Mail plan.";
/// The web calendar's words for a page Proton no longer has (`BOOKING_PAGE_NOT_FOUND`).
pub const PAGE_GONE: &str = "This booking page no longer exists.";

/// How long before a slot a guest may book it at the latest (`MinimumNoticeMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MinimumNotice {
    #[default]
    Off,
    TwoHours,
    FortyEightHours,
    /// Not on the day itself.
    NotSameDay,
}

impl MinimumNotice {
    pub const ALL: [Self; 4] = [Self::Off, Self::TwoHours, Self::FortyEightHours, Self::NotSameDay];

    fn of(value: &Value) -> Self {
        match value.as_u64() {
            Some(1) => Self::TwoHours,
            Some(2) => Self::FortyEightHours,
            Some(3) => Self::NotSameDay,
            _ => Self::Off,
        }
    }

    fn number(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::TwoHours => 1,
            Self::FortyEightHours => 2,
            Self::NotSameDay => 3,
        }
    }

    /// The web calendar's words for it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "No minimum notice",
            Self::TwoHours => "2 hours before",
            Self::FortyEightHours => "48 hours before",
            Self::NotSameDay => "Not on the same day",
        }
    }
}

/// One of the person's booking pages, as their web calendar lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingPage {
    /// Proton's ID of the page, which its requests name.
    pub id: String,
    /// The page's ID derived from its secret, which the events booked through it carry (`X-PM-BOOKINGUID`).
    pub booking_uid: String,
    pub calendar_id: String,
    /// The title; the web calendar's "Booking page" where it has none ([`BookingPage::name`]).
    pub title: String,
    pub description: String,
    pub location: String,
    /// Each booking gets a Proton Meet link.
    pub with_meet_link: bool,
    /// The link to give to those who book.
    pub link: String,
    pub minimum_notice: MinimumNotice,
    /// The calendars whose events make a slot busy.
    pub conflict_calendars: Vec<String>,
    /// Whether the page's secret and words are signed by the person's address, as the web calendar checks them; one
    /// that is not is listed still, as the web calendar lists it, and marked.
    pub verified: bool,
}

impl BookingPage {
    /// What the page is called: its title, or "Booking page".
    pub fn name(&self) -> &str {
        if self.title.trim().is_empty() { "Booking page" } else { &self.title }
    }

    /// The line the composer inserts (`ComposerBookingDropdownContent`'s `handleInsert`): its words, and the link
    /// with the page's name.
    pub fn insert_line(&self) -> (&'static str, &str, &str) {
        ("Here is my availability:", self.name(), &self.link)
    }
}

/// One slot of a page: a time a guest may book, weekly or once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Seconds since the Unix epoch.
    pub start: i64,
    pub end: i64,
    /// The zone the page's times are in.
    pub timezone: String,
    /// It repeats every week from its first time.
    pub weekly: bool,
}

/// A page with its slots, as editing it reads it (`loadBookingPage`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingDetails {
    pub page: BookingPage,
    pub slots: Vec<Slot>,
    /// Whether every slot's times are signed by the person's address.
    pub slots_verified: bool,
    /// The page as Proton gave it, whose sealed secret and salt a change starts from (no second read).
    raw: Value,
}

impl BookingDetails {
    /// The length of a booked meeting in minutes: the first slot's (`computeEditFormData`).
    pub fn length(&self) -> i64 {
        self.slots.first().map_or(DEFAULT_LENGTH, |slot| (slot.end - slot.start) / 60)
    }

    /// Whether the page repeats every week: its first slot does.
    pub fn weekly(&self) -> bool {
        self.slots.first().is_none_or(|slot| slot.weekly)
    }

    /// The page's zone: its first slot's, else UTC.
    pub fn timezone(&self) -> String {
        self.slots.first().map_or_else(|| "UTC".to_owned(), |slot| slot.timezone.clone())
    }

    /// The times a guest may book in, its slots joined where one ends as the next starts (`generateRangeFromSlots`).
    pub fn ranges(&self) -> Vec<(i64, i64)> {
        let mut slots: Vec<(i64, i64)> = self.slots.iter().map(|slot| (slot.start, slot.end)).collect();
        slots.sort_unstable();
        let mut ranges: Vec<(i64, i64)> = Vec::new();
        for (start, end) in slots {
            match ranges.last_mut() {
                Some(last) if last.1 == start => last.1 = end,
                _ => ranges.push((start, end)),
            }
        }
        ranges
    }
}

/// A page as the person makes or changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingFields {
    pub calendar_id: String,
    pub title: String,
    pub description: String,
    /// The place, when the page makes no Proton Meet link.
    pub location: String,
    pub with_meet_link: bool,
    /// The zone the ranges' times are in, which the page keeps.
    pub timezone: String,
    pub weekly: bool,
    /// The meeting's length, in minutes.
    pub length: i64,
    /// The times a guest may book in, seconds since the Unix epoch; each is cut into slots of [`Self::length`].
    pub ranges: Vec<(i64, i64)>,
    pub minimum_notice: MinimumNotice,
    pub conflict_calendars: Vec<String>,
}

impl BookingFields {
    /// The page as it is, to change it.
    pub fn of(details: &BookingDetails) -> Self {
        let page = &details.page;
        Self {
            calendar_id: page.calendar_id.clone(),
            title: page.title.clone(),
            description: page.description.clone(),
            location: if page.with_meet_link { String::new() } else { page.location.clone() },
            with_meet_link: page.with_meet_link,
            timezone: details.timezone(),
            weekly: details.weekly(),
            length: details.length(),
            ranges: details.ranges(),
            minimum_notice: page.minimum_notice,
            conflict_calendars: page.conflict_calendars.clone(),
        }
    }

    /// The slots the ranges are cut into (`recomputeSlotsForRanges`, `generateSlotsFromRange`): each range from its
    /// start in steps of the length, a slot that would end past the range left out.
    pub fn slots(&self) -> Vec<(i64, i64)> {
        let step = if self.length <= 0 { DEFAULT_LENGTH } else { self.length } * 60;
        let mut slots = Vec::new();
        for &(start, end) in &self.ranges {
            let mut at = start;
            while at + step <= end {
                slots.push((at, at + step));
                at += step;
            }
        }
        slots
    }

    /// Why the page cannot be saved as it is, in the web calendar's words (`validateFormData`); none when it can.
    pub fn problem(&self) -> Option<String> {
        let slots = self.slots().len();
        if slots > MOST_SLOTS {
            return Some(format!("You’ve reached the limit of booking slots ({slots}/{MOST_SLOTS})"));
        }
        if self.title.trim().is_empty() {
            return Some("Add a title".to_owned());
        }
        if slots == 0 {
            return Some("Add a time slot".to_owned());
        }
        if !self.with_meet_link && self.location.trim().is_empty() {
            return Some("Add a location".to_owned());
        }
        if self.ranges.iter().any(|(start, end)| end - start < self.length * 60) {
            return Some("Range is too short.".to_owned());
        }
        None
    }
}

/// Whether the person may make another booking page, as the web calendar's `getCreateBookingAction` decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MayMake {
    Yes,
    /// The plan has no booking pages ([`UPGRADE_FOR_BOOKINGS`]).
    Upgrade,
    /// The plan's pages are all made.
    LimitReached,
}

/// The account's booking pages as last read, and when; Proton's refusal kept the same way, so a free plan is not
/// asked again each time a window opens.
#[derive(Default)]
pub(crate) struct Kept {
    list: tokio::sync::Mutex<Option<(Instant, Listed)>>,
}

/// The pages as Proton listed them, or its refusal.
type Listed = Result<Vec<BookingPage>, Problem>;

/// The words of a page, sealed and signed (`JSONFormatData`): the keys in this order, as the web app writes them.
#[derive(Serialize)]
struct Words<'a> {
    description: &'a str,
    location: &'a str,
    summary: &'a str,
    #[serde(rename = "withProtonMeetLink")]
    with_meet_link: bool,
}

/// What a slot's signature covers (`JSONFormatTextData`): the keys in this order.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SlotText<'a> {
    end_time: i64,
    #[serde(rename = "RRule")]
    rrule: Option<&'a str>,
    start_time: i64,
    timezone: &'a str,
}

fn slot_text(start: i64, end: i64, weekly: bool, timezone: &str) -> Result<String, MailError> {
    serde_json::to_string(&SlotText { end_time: end, rrule: weekly.then_some(WEEKLY), start_time: start, timezone }).map_err(sdk)
}

fn words_text(title: &str, description: &str, location: &str, with_meet_link: bool) -> Result<String, MailError> {
    serde_json::to_string(&Words { description, location, summary: title, with_meet_link }).map_err(sdk)
}

fn slot_context(uid: &str) -> String {
    format!("bookings.slot.{uid}")
}

fn content_context(uid: &str) -> String {
    format!("bookings.content.{uid}")
}

fn calendar_key_context(uid: &str) -> String {
    format!("bookings.calendarKey.{uid}")
}

fn secret_context(calendar_id: &str) -> String {
    format!("bookings.secret.{calendar_id}")
}

/// The password the page's words are sealed with (`deriveBookingKeyPassword`): HKDF-SHA256 of the secret with the
/// page's salt, bound to its calendar, in base64.
fn words_password(calendar_id: &str, secret: &[u8], salt: &[u8]) -> Result<String, MailError> {
    let info = format!("bookings.booking_key.{calendar_id}");
    let key = proton_crypto_subtle::hkdf::derive_aes_gcm_key(secret, salt, info.as_bytes()).map_err(sdk)?;
    Ok(BASE64_STANDARD.encode(key.as_bytes()))
}

/// The page's ID at Proton derived from its secret (`deriveBookingUid`), in base64 as a new page sends it.
fn booking_uid_of(secret: &[u8]) -> Result<String, MailError> {
    let key = proton_crypto_subtle::hkdf::derive_aes_gcm_key(secret, &[], b"bookings.booking_id").map_err(sdk)?;
    Ok(BASE64_STANDARD.encode(key.as_bytes()))
}

/// The page's link from its secret (`createBookingLink`): base64url, padded, after `#`, so the secret never reaches
/// Proton's server.
pub fn link_of(secret: &[u8]) -> String {
    format!("{BOOKINGS_ORIGIN}/bookings#{}", BASE64_URL_SAFE.encode(secret))
}

/// A booking UID in one alphabet, so the standard base64 a page is made with and the base64url a guest's booking
/// carries compare equal.
pub fn same_uid(a: &str, b: &str) -> bool {
    let plain = |uid: &str| uid.trim().trim_end_matches('=').replace('-', "+").replace('_', "/");
    !a.trim().is_empty() && plain(a) == plain(b)
}

/// The booking page an event was booked through, from its iCalendar parts: `X-PM-BOOKINGUID`, which the web calendar's
/// booking page writes into each part of the event it books (`bookingSubmissionUtils.ts`). None for an event booked
/// otherwise.
pub fn booked_uid(texts: &[String]) -> Option<String> {
    texts.iter().find_map(|ics| {
        // Lines folded at 75 octets are joined first (RFC 5545, 3.1).
        let unfolded = ics.replace("\r\n ", "").replace("\r\n\t", "").replace("\n ", "").replace("\n\t", "");
        unfolded.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            let property = name.split(';').next()?;
            property.eq_ignore_ascii_case("X-PM-BOOKINGUID").then(|| value.trim().to_owned()).filter(|value| !value.is_empty())
        })
    })
}

/// Whether the plan allows booking pages at all, from Proton's user (`hasUserReachPlanLimit`'s first test): a paid
/// Mail plan (an organisation's member counts), or Proton Meet's.
fn plan_has_pages(user: &mail_core_common::models::User) -> bool {
    const MEET: u32 = 256;
    user.has_paid_mail_plan() || user.subscribed.0 & MEET != 0
}

/// The calendar's address keys, from the store (no request).
async fn address_keys<P: PGPProviderSync>(account: &OpenAccount, pgp: &P, email: &str) -> Result<UnlockedAddressKeys<P>, MailError> {
    let context = account.context();
    let tether = context.user_stash().connection();
    let addresses = Address::find("", Vec::new(), &tether).await.map_err(sdk)?;
    let wanted = crate::mail::canonical(email);
    let id = addresses
        .into_iter()
        .find(|address| crate::mail::canonical(&address.email) == wanted)
        .and_then(|address| address.remote_id)
        .ok_or_else(|| MailError::Sdk("the booking page's calendar has no address of this account".to_owned()))?;
    context
        .crypto_key_service()
        .load_with_tether(context.user_context(), &tether)
        .address_keys(pgp, &id)
        .await
        .map(AddressKeySelector::into_raw_keys)
        .map_err(sdk)
}

/// The page's secret and words opened (`decryptAndVerifyBookingPageSecret`, `decryptBookingContent`), each signature
/// checked in its context with the address's keys, as the web calendar checks them for the person's own address.
fn open_page<P: PGPProviderSync>(pgp: &P, keys: &UnlockedAddressKeys<P>, raw: &Value) -> Result<(BookingPage, Vec<u8>), MailError> {
    let text = |key: &str| raw[key].as_str().unwrap_or_default().to_owned();
    let (calendar_id, booking_uid) = (text("CalendarID"), text("BookingUID"));
    let publics: Vec<&P::PublicKey> = keys.iter().map(|key| &key.public_key).collect();

    let sealed = BASE64_STANDARD.decode(text("EncryptedSecret")).map_err(sdk)?;
    let context = pgp.new_verification_context(secret_context(&calendar_id), true, Default::default());
    let opened = pgp
        .new_decryptor()
        .with_decryption_key_refs(keys)
        .with_verification_key_refs(&publics)
        .with_verification_context(&context)
        .decrypt(sealed, DataEncoding::Bytes)
        .map_err(sdk)?;
    let secret_verified = opened.is_verified();
    let secret = opened.as_bytes().to_vec();

    let salt = BASE64_STANDARD.decode(text("BookingKeySalt")).map_err(sdk)?;
    let password = words_password(&calendar_id, &secret, &salt)?;
    let sealed = BASE64_STANDARD.decode(text("EncryptedContent")).map_err(sdk)?;
    let context = pgp.new_verification_context(content_context(&booking_uid), true, Default::default());
    let words = pgp
        .new_decryptor()
        .with_passphrase(&password)
        .with_verification_key_refs(&publics)
        .with_verification_context(&context)
        .decrypt(sealed, DataEncoding::Bytes)
        .map_err(sdk)?;
    let words_verified = words.is_verified();
    let words: Value = serde_json::from_slice(words.as_bytes()).map_err(sdk)?;
    let word = |key: &str| words[key].as_str().unwrap_or_default().to_owned();

    let page = BookingPage {
        id: text("ID"),
        booking_uid,
        calendar_id,
        title: word("summary"),
        description: word("description"),
        location: word("location"),
        with_meet_link: words["withProtonMeetLink"].as_bool().unwrap_or_default(),
        link: link_of(&secret),
        minimum_notice: MinimumNotice::of(&raw["MinimumNoticeMode"]),
        // Proton leaves them out of the list (`internalBookingSlice.ts`); the page's own read has them.
        conflict_calendars: raw["ConflictCalendarIDs"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect(),
        verified: secret_verified && words_verified,
    };
    Ok((page, secret))
}

/// Whether each slot's signature holds (`verifyBookingSlots`).
fn slots_verified<P: PGPProviderSync>(pgp: &P, keys: &UnlockedAddressKeys<P>, booking_uid: &str, slots: &[Value]) -> bool {
    let publics: Vec<&P::PublicKey> = keys.iter().map(|key| &key.public_key).collect();
    let context = pgp.new_verification_context(slot_context(booking_uid), true, Default::default());
    slots.iter().all(|slot| {
        let rule = slot["RRule"].as_str();
        let Ok(text) = serde_json::to_string(&SlotText {
            end_time: slot["EndTime"].as_i64().unwrap_or_default(),
            rrule: rule,
            start_time: slot["StartTime"].as_i64().unwrap_or_default(),
            timezone: slot["Timezone"].as_str().unwrap_or_default(),
        }) else {
            return false;
        };
        let Ok(signature) = BASE64_STANDARD.decode(slot["DetachedSignature"].as_str().unwrap_or_default()) else { return false };
        pgp.new_verifier()
            .with_verification_key_refs(&publics)
            .with_verification_context(&context)
            .verify_detached(text.as_bytes(), signature, DataEncoding::Bytes)
            .is_ok()
    })
}

/// What a new or changed page sends besides its calendar: its words sealed, its secret sealed, its calendar key's
/// fingerprints and each slot signed (`encryptBookingPage`, `encryptBookingPageEdition`).
struct Sealed {
    content: String,
    secret: String,
    calendar_key_signature: String,
    slots: Vec<Value>,
}

fn seal<P: PGPProviderSync>(
    pgp: &P,
    keys: &UnlockedAddressKeys<P>,
    calendar_key: &P::PublicKey,
    fields: &BookingFields,
    (secret, salt, booking_uid): (&[u8], &[u8], &str),
) -> Result<Sealed, MailError> {
    let selector = AddressKeySelector::new_with_ref(keys);
    let signing = selector.for_signing().map_err(sdk)?;
    let encryption = selector.for_encryption().map_err(sdk)?;
    let password = words_password(&fields.calendar_id, secret, salt)?;
    let location = if fields.with_meet_link { "" } else { fields.location.trim() };
    let words = words_text(&fields.title, fields.description.trim(), location, fields.with_meet_link)?;
    let context = pgp.new_signing_context(content_context(booking_uid), true);
    let content = pgp
        .new_encryptor()
        .with_passphrase(&password)
        .with_signing_key(signing)
        .with_signing_context(&context)
        .with_utf8()
        .encrypt_raw(words.as_bytes(), DataEncoding::Bytes)
        .map_err(sdk)?;
    let context = pgp.new_signing_context(secret_context(&fields.calendar_id), true);
    let sealed_secret = pgp
        .new_encryptor()
        .with_encryption_key(encryption)
        .with_signing_key(signing)
        .with_signing_context(&context)
        .encrypt_raw(secret, DataEncoding::Bytes)
        .map_err(sdk)?;
    let fingerprints: Vec<String> = calendar_key.sha256_key_fingerprints().iter().map(ToString::to_string).collect();
    let context = pgp.new_signing_context(calendar_key_context(booking_uid), true);
    let calendar_key_signature = pgp
        .new_signer()
        .with_signing_key(signing)
        .with_signing_context(&context)
        .with_utf8()
        .sign_detached(fingerprints.join(";").as_bytes(), DataEncoding::Bytes)
        .map_err(sdk)?;
    let context = pgp.new_signing_context(slot_context(booking_uid), true);
    let mut slots = Vec::new();
    for (start, end) in fields.slots() {
        let text = slot_text(start, end, fields.weekly, &fields.timezone)?;
        let signature = pgp
            .new_signer()
            .with_signing_key(signing)
            .with_signing_context(&context)
            .with_utf8()
            .sign_detached(text.as_bytes(), DataEncoding::Bytes)
            .map_err(sdk)?;
        slots.push(json!({
            "StartTime": start,
            "EndTime": end,
            "Timezone": fields.timezone,
            "RRule": if fields.weekly { Value::from(WEEKLY) } else { Value::Null },
            "DetachedSignature": BASE64_STANDARD.encode(signature),
        }));
    }
    Ok(Sealed {
        content: BASE64_STANDARD.encode(content),
        secret: BASE64_STANDARD.encode(sealed_secret),
        calendar_key_signature: BASE64_STANDARD.encode(calendar_key_signature),
        slots,
    })
}

fn refused(message: &str) -> MailError {
    MailError::Proton(Problem::Refused { code: 2000, message: message.to_owned() })
}

impl OpenAccount {
    /// The person's booking pages, each opened, in the order Proton lists them (`internalBookingThunk`): one request,
    /// the calendars' list and the addresses' keys coming from what the account keeps. Kept a few minutes, Proton's
    /// refusal too, so the windows opening and the composer's menu ask Proton once. A page whose calendar is not the
    /// person's own any more, or that does not open, is left out, as the web calendar leaves it out.
    pub async fn booking_pages(&self) -> Result<Vec<BookingPage>, MailError> {
        let mut kept = self.bookings().list.lock().await;
        if let Some((at, listed)) = &*kept
            && at.elapsed() < LIST_KEPT
        {
            return listed.clone().map_err(MailError::Proton);
        }
        if self.known_offline() {
            return match &*kept {
                Some((_, listed)) => listed.clone().map_err(MailError::Proton),
                None => Err(MailError::Proton(Problem::Offline)),
            };
        }
        let answer = self.booking_answer().await;
        let listed = match answer {
            Ok(answer) => Ok(self.pages_of(&answer).await?),
            Err(MailError::Proton(problem)) if !crate::calendar::out_of_reach(&MailError::Proton(problem.clone())) => Err(problem),
            Err(error) => {
                if let Some((_, listed)) = &*kept {
                    return listed.clone().map_err(MailError::Proton);
                }
                return Err(error);
            }
        };
        *kept = Some((Instant::now(), listed.clone()));
        listed.map_err(MailError::Proton)
    }

    /// The pages as last read, however long ago, and **no request**: empty until a window has listed them. For the
    /// marks on booked events and the composer's menu while the list is fresh.
    pub async fn kept_booking_pages(&self) -> Vec<BookingPage> {
        match &*self.bookings().list.lock().await {
            Some((_, Ok(pages))) => pages.clone(),
            _ => Vec::new(),
        }
    }

    /// Proton's list of the person's pages as it came (`getUserBookingPage`): one request, kept nowhere. For
    /// [`Self::booking_pages`] and the contract checks.
    pub async fn booking_answer(&self) -> Result<Value, MailError> {
        self.booking_get("/calendar/v1/booking").await
    }

    /// The pages of Proton's list `answer`, each opened; asks nothing while the calendars' list is kept.
    pub async fn pages_of(&self, answer: &Value) -> Result<Vec<BookingPage>, MailError> {
        let raw = answer["BookingPages"].as_array().cloned().unwrap_or_default();
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        let calendars = self.calendars().await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let mut pages = Vec::new();
        for page in raw {
            let calendar_id = page["CalendarID"].as_str().unwrap_or_default();
            let Some(owner) = own_calendar(&calendars, calendar_id) else {
                tracing::warn!("a booking page's calendar is not one of the person's own");
                continue;
            };
            let opened = async {
                let keys = address_keys(self, &pgp, &owner.email).await?;
                open_page(&pgp, &keys, &page)
            };
            match opened.await {
                Ok((page, _)) => {
                    if !page.verified {
                        tracing::warn!("a booking page's signatures do not hold");
                    }
                    pages.push(page);
                }
                Err(error) => tracing::warn!(%error, "a booking page could not be opened"),
            }
        }
        Ok(pages)
    }

    /// The pages the composer's Insert ▸ Booking Link offers (Mail's composer reads them as `useGetInternalBooking`
    /// does): the list kept while it is fresh, else read once; an account whose plan has no booking pages is asked
    /// nothing, its kept list (none, mostly) given.
    pub async fn composer_booking_pages(&self) -> Vec<BookingPage> {
        let paid = self.context().user().await.is_ok_and(|user| plan_has_pages(&user));
        if !paid {
            return self.kept_booking_pages().await;
        }
        self.booking_pages().await.unwrap_or_else(|error| {
            tracing::info!(%error, "the booking pages could not be read for the composer");
            Vec::new()
        })
    }

    /// Whether the person may make another page, asking nothing (`useBookingUpsell`): none on a free plan, and never
    /// more than [`MOST_PAGES`]; how many a paid plan has past one is Proton's to say as the page is made.
    pub async fn may_make_booking_page(&self) -> Result<MayMake, MailError> {
        let user = self.context().user().await.map_err(sdk)?;
        if !plan_has_pages(&user) {
            return Ok(MayMake::Upgrade);
        }
        if self.kept_booking_pages().await.len() >= MOST_PAGES {
            return Ok(MayMake::LimitReached);
        }
        Ok(MayMake::Yes)
    }

    /// A page with its slots, as editing it reads it (`loadBookingPage`): one request.
    pub async fn booking_details(&self, page_id: &str) -> Result<BookingDetails, MailError> {
        let answer = self.booking_get(&format!("/calendar/v1/booking/{page_id}")).await.map_err(gone)?;
        let raw = &answer["BookingPage"];
        let calendars = self.calendars().await?;
        let owner = own_calendar(&calendars, raw["CalendarID"].as_str().unwrap_or_default())
            .ok_or(MailError::Unsupported("a booking page in a calendar that is not the person's own"))?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = address_keys(self, &pgp, &owner.email).await?;
        let (page, _) = open_page(&pgp, &keys, raw)?;
        let listed = raw["Slots"].as_array().cloned().unwrap_or_default();
        let slots_verified = slots_verified(&pgp, &keys, &page.booking_uid, &listed);
        let slots = listed
            .iter()
            .map(|slot| Slot {
                start: slot["StartTime"].as_i64().unwrap_or_default(),
                end: slot["EndTime"].as_i64().unwrap_or_default(),
                timezone: slot["Timezone"].as_str().unwrap_or("UTC").to_owned(),
                weekly: slot["RRule"].as_str().is_some_and(|rule| !rule.is_empty()),
            })
            .collect();
        Ok(BookingDetails { page, slots, slots_verified, raw: raw.clone() })
    }

    /// Makes a booking page (`createNewBookingPage`): a new secret and salt, everything sealed and signed by the
    /// calendar's address, one request; the calendar's key from its bootstrap, which the store keeps. Gives the page
    /// with its link, which joins the kept list.
    pub async fn create_booking_page(&self, fields: &BookingFields) -> Result<BookingPage, MailError> {
        if let Some(problem) = fields.problem() {
            return Err(refused(&problem));
        }
        match self.may_make_booking_page().await? {
            MayMake::Yes => {}
            MayMake::Upgrade => return Err(refused(UPGRADE_FOR_BOOKINGS)),
            MayMake::LimitReached => return Err(refused("You have reached the maximum number of booking pages.")),
        }
        let calendars = self.calendars().await?;
        let owner = own_calendar(&calendars, &fields.calendar_id)
            .filter(|calendar| calendar.writable)
            .ok_or(MailError::Unsupported("a booking page in a calendar that is not the person's own"))?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = address_keys(self, &pgp, &owner.email).await?;
        let calendar_key = self.booking_calendar_key(&pgp, &fields.calendar_id, &keys).await?;
        let secret = generate_secure_random_bytes::<32>();
        let salt = generate_secure_random_bytes::<32>();
        let booking_uid = booking_uid_of(&secret)?;
        let sealed = seal(&pgp, &keys, &calendar_key, fields, (&secret, &salt, &booking_uid))?;
        let body = json!({
            "CalendarID": fields.calendar_id,
            "BookingUID": booking_uid,
            "BookingKeySalt": BASE64_STANDARD.encode(salt),
            "EncryptedSecret": sealed.secret,
            "EncryptedContent": sealed.content,
            "CalendarKeySignature": sealed.calendar_key_signature,
            "Slots": sealed.slots,
            "MinimumNoticeMode": fields.minimum_notice.number(),
            "ConflictCalendarIDs": fields.conflict_calendars,
        });
        let answer = self.booking_send(Method::POST, "/calendar/v1/booking", &body).await?;
        let made = &answer["BookingPage"];
        let page = BookingPage {
            id: made["ID"].as_str().unwrap_or_default().to_owned(),
            booking_uid: made["BookingUID"].as_str().map_or(booking_uid, str::to_owned),
            calendar_id: fields.calendar_id.clone(),
            title: fields.title.clone(),
            description: fields.description.trim().to_owned(),
            location: if fields.with_meet_link { String::new() } else { fields.location.trim().to_owned() },
            with_meet_link: fields.with_meet_link,
            link: link_of(&secret),
            minimum_notice: fields.minimum_notice,
            conflict_calendars: fields.conflict_calendars.clone(),
            verified: true,
        };
        self.keep_page(Some(page.clone()), &page.id).await;
        Ok(page)
    }

    /// Changes the page `details` read to `fields` (`editBookingPage`): its secret opened again from what was read,
    /// everything sealed and signed anew, one request (the page's read before it is the other of the web calendar's
    /// two). The secret is sent as it was unless its signature did not hold, when it is sealed again, as the web
    /// calendar does. The page's calendar stays: Proton keeps a page in the calendar it was made in.
    pub async fn update_booking_page(&self, details: &BookingDetails, fields: &BookingFields) -> Result<BookingPage, MailError> {
        if let Some(problem) = fields.problem() {
            return Err(refused(&problem));
        }
        let raw = &details.raw;
        let page_id = details.page.id.as_str();
        let calendar_id = raw["CalendarID"].as_str().unwrap_or_default().to_owned();
        let calendars = self.calendars().await?;
        let owner = own_calendar(&calendars, &calendar_id)
            .ok_or(MailError::Unsupported("a booking page in a calendar that is not the person's own"))?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = address_keys(self, &pgp, &owner.email).await?;
        let (before, secret) = open_page(&pgp, &keys, raw)?;
        let calendar_key = self.booking_calendar_key(&pgp, &calendar_id, &keys).await?;
        let salt = BASE64_STANDARD.decode(raw["BookingKeySalt"].as_str().unwrap_or_default()).map_err(sdk)?;
        let booking_uid = booking_uid_of(&secret)?;
        let fields = BookingFields { calendar_id: calendar_id.clone(), ..fields.clone() };
        let sealed = seal(&pgp, &keys, &calendar_key, &fields, (&secret, &salt, &booking_uid))?;
        let secret_sent = if before.verified { raw["EncryptedSecret"].as_str().unwrap_or_default().to_owned() } else { sealed.secret };
        let body = json!({
            "EncryptedContent": sealed.content,
            "EncryptedSecret": secret_sent,
            "CalendarKeySignature": sealed.calendar_key_signature,
            "Slots": sealed.slots,
            "MinimumNoticeMode": fields.minimum_notice.number(),
            "ConflictCalendarIDs": fields.conflict_calendars,
        });
        self.booking_send(Method::PUT, &format!("/calendar/v1/booking/{page_id}"), &body).await.map_err(gone)?;
        let page = BookingPage {
            title: fields.title.clone(),
            description: fields.description.trim().to_owned(),
            location: if fields.with_meet_link { String::new() } else { fields.location.trim().to_owned() },
            with_meet_link: fields.with_meet_link,
            minimum_notice: fields.minimum_notice,
            conflict_calendars: fields.conflict_calendars.clone(),
            verified: true,
            ..before
        };
        self.keep_page(Some(page.clone()), page_id).await;
        Ok(page)
    }

    /// Deletes the page `page_id` (`deleteBookingPageThunk`): one request. The events booked through it stay.
    pub async fn delete_booking_page(&self, page_id: &str) -> Result<(), MailError> {
        let request = HttpReq::new(Method::DELETE, format!("/calendar/v1/booking/{page_id}"));
        let response = request.send_with(self.context().session()).await.map_err(sdk).map_err(gone)?;
        response.ok().map_err(sdk).map_err(gone)?;
        self.keep_page(None, page_id).await;
        Ok(())
    }

    /// Puts `page` into the kept list in the place of `page_id` (or at its end), or takes `page_id` out.
    async fn keep_page(&self, page: Option<BookingPage>, page_id: &str) {
        let mut kept = self.bookings().list.lock().await;
        let Some((_, Ok(pages))) = &mut *kept else { return };
        match (page, pages.iter().position(|kept| kept.id == page_id)) {
            (Some(page), Some(at)) => pages[at] = page,
            (Some(page), None) => pages.push(page),
            (None, Some(at)) => {
                pages.remove(at);
            }
            (None, None) => {}
        }
    }

    /// The calendar's primary key, unlocked with its address's keys from its bootstrap (kept in the store).
    async fn booking_calendar_key<P: PGPProviderSync>(&self, pgp: &P, calendar_id: &str, keys: &UnlockedAddressKeys<P>) -> Result<P::PublicKey, MailError> {
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        let key = LockedCalendarKey::from_bootstrap(&bootstrap).map_err(sdk)?.import(pgp, keys).map_err(sdk)?;
        Ok(key.public_key)
    }

    async fn booking_get(&self, path: &str) -> Result<Value, MailError> {
        let request = crate::api::get(path, &[]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }

    async fn booking_send(&self, method: Method, path: &str, body: &Value) -> Result<Value, MailError> {
        let request = HttpReq::new(method, path).body_json(body.clone()).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }
}

/// The calendar `calendar_id` when it is one of the person's own (`getCalendarAndOwner`: its owner is its member).
fn own_calendar<'a>(calendars: &'a [CalendarInfo], calendar_id: &str) -> Option<&'a CalendarInfo> {
    calendars
        .iter()
        .find(|calendar| calendar.id == calendar_id)
        .filter(|calendar| calendar.kind == CalendarKind::Mine && crate::mail::canonical(&calendar.owner) == crate::mail::canonical(&calendar.email))
}

/// Proton's "not found" for a page said as the web calendar says it.
fn gone(error: MailError) -> MailError {
    match &error {
        MailError::Proton(Problem::Refused { code, .. }) if *code == 2501 || *code == 2061 => refused(PAGE_GONE),
        _ => error,
    }
}

/// The secret a page's link holds, after its `#`.
pub fn link_secret(link: &str) -> Option<Vec<u8>> {
    BASE64_URL_SAFE.decode(link.rsplit_once('#')?.1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret() -> Vec<u8> {
        (1..=32).collect()
    }

    fn salt() -> Vec<u8> {
        (0..32).map(|at| 200 - at).collect()
    }

    /// The values WebCrypto's HKDF gives for the same secret and salt (`deriveKey` with SHA-256, exported), worked
    /// out in Node 26 as the web app's `deriveBookingKeyPassword` and `deriveBookingUid` do.
    #[test]
    fn the_password_the_uid_and_the_link_are_the_web_apps() {
        assert_eq!(words_password("cal1", &secret(), &salt()).unwrap(), "qG2sbc70iD8Nqns6GvfORw0sqMhf1dSHfcxRhmV4wB8=");
        assert_eq!(booking_uid_of(&secret()).unwrap(), "niU8kWM1b5ca6/naaSkwYw5j9SWq2JxVFu+lrtYFfSQ=");
        assert_eq!(link_of(&secret()), "https://calendar.proton.me/bookings#AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA=");
        assert_eq!(link_secret(&link_of(&secret())), Some(secret()));
    }

    #[test]
    fn a_uid_is_the_same_in_either_alphabet() {
        assert!(same_uid("niU8kWM1b5ca6/naaSkwYw5j9SWq2JxVFu+lrtYFfSQ=", "niU8kWM1b5ca6_naaSkwYw5j9SWq2JxVFu-lrtYFfSQ="));
        assert!(same_uid("abc+/", "abc-_=="));
        assert!(!same_uid("abc", "abd"));
        assert!(!same_uid("", ""), "an empty UID is no page's");
    }

    /// The words and a slot as JSON with their keys in the web app's order, escaped as `JSON.stringify` escapes them.
    #[test]
    fn the_words_and_slots_are_written_as_the_web_app_writes_them() {
        assert_eq!(
            words_text("Intro\u{2028}call", "a\u{1}\"\n/é", "", true).unwrap(),
            "{\"description\":\"a\\u0001\\\"\\n/é\",\"location\":\"\",\"summary\":\"Intro\u{2028}call\",\"withProtonMeetLink\":true}"
        );
        assert_eq!(
            slot_text(1_798_705_800, 1_798_707_600, false, "Europe/Copenhagen").unwrap(),
            "{\"EndTime\":1798707600,\"RRule\":null,\"StartTime\":1798705800,\"Timezone\":\"Europe/Copenhagen\"}"
        );
        assert!(slot_text(1, 2, true, "UTC").unwrap().contains("\"RRule\":\"FREQ=WEEKLY\""));
    }

    #[test]
    fn a_booked_event_names_its_page() {
        let part = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:u1\r\nX-PM-BOOKINGUID:niU8kWM1b5ca6_naaSkwYw5j9SWq2JxVFu-lrtYF\r\n fSQ=\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        assert_eq!(booked_uid(&["BEGIN:VCALENDAR\r\n".to_owned(), part.to_owned()]).as_deref(), Some("niU8kWM1b5ca6_naaSkwYw5j9SWq2JxVFu-lrtYFfSQ="));
        assert_eq!(booked_uid(&["X-PM-BookingUID;X-A=b:abc\n".to_owned()]).as_deref(), Some("abc"), "any case, with parameters");
        assert_eq!(booked_uid(&["UID:u1\r\nSUMMARY:X-PM-BOOKINGUID:no\r\n".to_owned()]), None, "only the property itself");
        assert_eq!(booked_uid(&["X-PM-BOOKINGUID:\r\n".to_owned()]), None);
    }

    fn fields(ranges: Vec<(i64, i64)>, length: i64) -> BookingFields {
        BookingFields {
            calendar_id: "cal1".into(),
            title: "Intro call".into(),
            description: String::new(),
            location: String::new(),
            with_meet_link: true,
            timezone: "Europe/Copenhagen".into(),
            weekly: true,
            length,
            ranges,
            minimum_notice: MinimumNotice::Off,
            conflict_calendars: Vec::new(),
        }
    }

    /// A range is cut into slots of the length from its start, a slot that would end past it left out; slots meeting
    /// end to start join into one range again, as the web calendar shows a page to edit.
    #[test]
    fn ranges_are_cut_into_slots_and_slots_joined_into_ranges() {
        let hour = 3600;
        let cut = fields(vec![(0, 2 * hour + 900), (5 * hour, 6 * hour)], 30);
        assert_eq!(cut.slots(), vec![(0, 1800), (1800, 3600), (3600, 5400), (5400, 7200), (18000, 19800), (19800, 21600)]);
        let details = BookingDetails {
            page: BookingPage {
                id: "p".into(),
                booking_uid: "u".into(),
                calendar_id: "cal1".into(),
                title: String::new(),
                description: String::new(),
                location: String::new(),
                with_meet_link: true,
                link: String::new(),
                minimum_notice: MinimumNotice::Off,
                conflict_calendars: Vec::new(),
                verified: true,
            },
            slots: cut.slots().into_iter().rev().map(|(start, end)| Slot { start, end, timezone: "Europe/Copenhagen".into(), weekly: true }).collect(),
            slots_verified: true,
            raw: Value::Null,
        };
        assert_eq!(details.ranges(), vec![(0, 2 * hour), (5 * hour, 6 * hour)]);
        assert_eq!(details.length(), 30);
        assert!(details.weekly());
        assert_eq!(details.page.name(), "Booking page");
        let again = BookingFields::of(&details);
        assert_eq!(again.slots(), cut.slots());
    }

    #[test]
    fn a_page_says_why_it_cannot_be_saved() {
        assert_eq!(fields(vec![(0, 3600)], 30).problem(), None);
        assert_eq!(fields(Vec::new(), 30).problem().as_deref(), Some("Add a time slot"));
        assert_eq!(BookingFields { title: " ".into(), ..fields(vec![(0, 3600)], 30) }.problem().as_deref(), Some("Add a title"));
        assert_eq!(BookingFields { with_meet_link: false, ..fields(vec![(0, 3600)], 30) }.problem().as_deref(), Some("Add a location"));
        assert_eq!(fields(vec![(0, 3600), (7200, 8000)], 30).problem().as_deref(), Some("Range is too short."));
        let many = fields(vec![(0, 201 * 900)], 15);
        assert_eq!(many.problem().as_deref(), Some("You’ve reached the limit of booking slots (201/200)"));
    }
}
