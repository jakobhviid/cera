//! Adding a calendar, as the web calendar adds one (WebClients `packages/calendar-settings/hooks/
//! useGetCalendarActions.ts`, `calendarModal/personalCalendarModal/calendarModalState.ts`, `calendarModal/
//! subscribedCalendarModal/useSubscribeCalendarForm.ts`, `calendarModal/holidaysCalendarModal/joinHolidaysCalendar.ts`,
//! `packages/calendar/holidaysCalendar/holidaysCalendar.ts`, `packages/calendar/holidaysDirectory/index.ts`,
//! `packages/shared/lib/api/calendars.ts`):
//! - **a new calendar** of the person's own: made and keyed as `setup` makes one, then given the web calendar's
//!   defaults for new events (`PUT calendar/v1/{id}/settings`), and made the default calendar when the person has none;
//! - **a subscription** to a calendar's address: the address checked by Proton first (`POST calendar/v1/subscription/
//!   validate`), then a calendar made with its URL, which Proton fetches and keeps (read-only to the person; removing
//!   one asks for the password, 9101, so it goes to Proton's page as deleting a calendar does);
//! - **holidays**: Proton's directory of holiday calendars read once (`GET calendar/v1/directory?Type=2`), and one
//!   joined (`POST calendar/v1/{id}/invitations/{address id}/join`) with the directory's passphrase key encrypted to the
//!   person's address and its passphrase signed; one joined is removed without the password (`DELETE calendar/v1/{id}/
//!   managed`), as the web calendar removes one.

use std::time::Instant;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use mail_core_common::models::Address;
use mail_crypto_inbox::proton_crypto::crypto::{
    AsPublicKeyRef as _, DataEncoding, Encryptor as _, EncryptorSync as _, PGPProviderSync, SessionKeyAlgorithm, Signer as _,
    SignerSync as _,
};
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{CalendarInfo, CalendarKind, LIST_KEPT, Reminder, address_keys};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The web calendar's `MAX_CHARS_API.CALENDAR_NAME`.
const NAME_LONGEST: usize = super::NAME_LONGEST;

/// The web calendar's `CALENDAR_TYPE.HOLIDAYS`, as the directory is asked for it.
const HOLIDAYS: &str = "2";

/// The web calendar's `CALENDAR_VALIDATION_MODE.DOWNLOAD_AND_PARSE`.
const DOWNLOAD_AND_PARSE: u8 = 1;

/// What the web calendar gives a calendar it makes (`getDefaultModel`, `getCalendarSettingsPayload`): new events 30
/// minutes long, a timed one reminded 15 minutes before and an all-day one at 9:00 the day before, each on the person's
/// devices and by email; and whether its events make the person busy (yes for their own, no for a subscription).
fn new_calendar_settings(busy: bool) -> Value {
    json!({
        "DefaultEventDuration": 30,
        "DefaultFullDayNotifications": [{ "Type": 1, "Trigger": "-PT15H" }, { "Type": 0, "Trigger": "-PT15H" }],
        "DefaultPartDayNotifications": [{ "Type": 1, "Trigger": "-PT15M" }, { "Type": 0, "Trigger": "-PT15M" }],
        "MakesUserBusy": u8::from(busy),
    })
}

fn refused(message: impl Into<String>) -> MailError {
    MailError::Proton(Problem::Refused { code: 2000, message: message.into() })
}

/// Whether `colour` is `#rrggbb`.
fn is_colour(colour: &str) -> bool {
    colour.len() == 7 && colour.starts_with('#') && colour[1..].chars().all(|digit| digit.is_ascii_hexdigit())
}

/// A name as Proton keeps it: trimmed, and cut to its longest as the web calendar's `truncateMore` cuts a subscription's
/// address into one.
/// How many calendars a free plan keeps, and a paid Mail plan (`packages/shared/lib/calendar/constants.ts`).
const MOST_CALENDARS_FREE: usize = 3;
const MOST_CALENDARS_PAID: usize = 25;

/// `getHasUserReachedCalendarsLimit` and `getCalendarsLimitReachedText`: whether one more calendar of the person's
/// own (or, with `other`, a subscription or a holiday calendar) passes the plan's limit, and the web calendar's words.
fn limit_reached(calendars: &[CalendarInfo], paid: bool, other: bool) -> Option<String> {
    let most = if paid { MOST_CALENDARS_PAID } else { MOST_CALENDARS_FREE };
    let own = calendars.iter().filter(|calendar| calendar.kind == CalendarKind::Mine).count();
    let reached = calendars.len() >= most && own > 0;
    let reached = reached || (other && calendars.len() - own >= most - 1);
    reached.then(|| {
        let add = if paid {
            "To add a new calendar, remove an existing one."
        } else {
            "To add a new calendar, remove another calendar or upgrade your Proton plan to a Mail paid plan."
        };
        format!("You've reached the maximum number of calendars available in your plan. {add}")
    })
}

fn kept_name(name: &str) -> String {
    let name = name.trim();
    if name.chars().count() <= NAME_LONGEST {
        return name.to_owned();
    }
    let mut cut: String = name.chars().take(NAME_LONGEST - 1).collect();
    cut.push('…');
    cut
}

/// Why Proton will not subscribe to an address, in the web calendar's words (`getCalendarStatusInfo`), for its
/// `CALENDAR_SUBSCRIPTION_STATUS`; none for one it takes (0).
pub fn subscription_refusal(status: u64) -> Option<&'static str> {
    Some(match status {
        0 => return None,
        2 => "Unsupported calendar format",
        6 => "Calendar is too big",
        7 => "Calendar is syncing",
        21..=24 | 27 => "Calendar link is not accessible from outside the calendar provider's ecosystem.",
        20 | 25 | 26 => "Calendar link is temporarily inaccessible. Please verify that the link from the calendar provider is still valid.",
        28 => "Calendar could not be decrypted",
        30 => "Invalid URL",
        _ => "Failed to sync calendar",
    })
}

/// One of Proton's holiday calendars, as its directory lists it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct HolidaysCalendar {
    #[serde(rename = "CalendarID")]
    pub calendar_id: String,
    pub country: String,
    pub country_code: String,
    pub language: String,
    pub language_code: String,
    /// The zones the country keeps, by which the person's own is matched to it.
    #[serde(default)]
    pub timezones: Vec<String>,
    #[serde(default)]
    hidden: bool,
    /// The calendar's passphrase, which the person signs to join it.
    passphrase: String,
    session_key: DirectoryKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DirectoryKey {
    key: String,
    algorithm: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Directory {
    #[serde(default)]
    calendars: Vec<HolidaysCalendar>,
}

/// The directory's holiday calendars of one country, by language, as the web calendar orders them
/// (`getHolidaysCalendarsFromCountryCode`).
pub fn holidays_of_country<'a>(directory: &'a [HolidaysCalendar], country_code: &str) -> Vec<&'a HolidaysCalendar> {
    let mut found: Vec<&HolidaysCalendar> = directory.iter().filter(|calendar| calendar.country_code == country_code).collect();
    found.sort_by(|a, b| a.language.cmp(&b.language));
    found
}

/// A locale tag as the web calendar reads one (`getNormalizedLocale`): `en-US` and `en_US` are both `en_us`.
fn normalized(tag: &str) -> String {
    tag.to_lowercase().replace('-', "_")
}

/// The one of a country's calendars in the first of `languages` it has, else its first (`findPreferredCalendarByLanguageTag`,
/// `findHolidaysCalendarByCountryCodeAndLanguageTag`). `languages` are locale tags, the person's first.
pub fn holidays_in_language<'a>(directory: &'a [HolidaysCalendar], country_code: &str, languages: &[String]) -> Option<&'a HolidaysCalendar> {
    let of_country = holidays_of_country(directory, country_code);
    if of_country.len() == 1 {
        return of_country.first().copied();
    }
    for tag in languages {
        let code = normalized(tag).split('_').next().unwrap_or_default().to_owned();
        if let Some(found) = of_country.iter().find(|calendar| calendar.language_code.to_lowercase() == code) {
            return Some(found);
        }
    }
    of_country.first().copied()
}

/// The holiday calendar the web calendar suggests for a person in the zone `zone` who reads `languages` (locale tags,
/// their first first; `getSuggestedHolidaysCalendar`): of the calendars kept in the zone, the one country there, or
/// the one a language tag names; then that country's calendar in the person's language. None when the zone has none,
/// or several countries and no tag names one.
pub fn suggested_holidays<'a>(directory: &'a [HolidaysCalendar], zone: &str, languages: &[String]) -> Option<&'a HolidaysCalendar> {
    let in_zone: Vec<HolidaysCalendar> = directory.iter().filter(|calendar| calendar.timezones.iter().any(|kept| kept == zone)).cloned().collect();
    let mut countries: Vec<&str> = Vec::new();
    for calendar in &in_zone {
        if !countries.contains(&calendar.country_code.as_str()) {
            countries.push(&calendar.country_code);
        }
    }
    let country = if countries.len() == 1 {
        countries[0].to_owned()
    } else {
        languages.iter().find_map(|tag| {
            let region = normalized(tag).split('_').nth(1).map(str::to_owned)?;
            countries.iter().find(|code| code.to_lowercase() == region).map(|code| (*code).to_owned())
        })?
    };
    let chosen = holidays_in_language(&in_zone, &country, languages)?;
    directory.iter().find(|calendar| calendar.calendar_id == chosen.calendar_id)
}

impl OpenAccount {
    /// Makes a calendar of the person's own named `name` in `colour` (`#rrggbb`), described by `description`, as the
    /// web calendar's New Calendar makes one: made and keyed, given the web calendar's defaults for new events, and made
    /// the default calendar when the person has none (then their first calendar of their own, or this one). Gives its ID.
    /// A name, colour or description Proton would refuse is refused unsent.
    /// Why the account can add no more calendars, in the web calendar's words, or `None` (`calendarLimits.ts`,
    /// `getHasUserReachedCalendarsLimit`): a free plan keeps three calendars of every kind, a paid Mail plan 25, and
    /// at least one of the person's own, so a subscription or a holiday calendar (`other`) may not take the last
    /// place. Reads the kept list and the account, so asks nothing; Proton refuses the same with "Number of calendars
    /// exceeded limit" (seen for lab account A, 2026-12-28), after the request.
    pub async fn calendars_limit(&self, other: bool) -> Result<Option<String>, MailError> {
        let calendars = self.calendars().await?;
        let paid = self.context().user().await.map_err(sdk)?.has_paid_mail_plan();
        Ok(limit_reached(&calendars, paid, other))
    }

    pub async fn new_calendar(&self, name: &str, colour: &str, description: &str) -> Result<String, MailError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_LONGEST {
            return Err(refused("A calendar's name is 1 to 100 characters"));
        }
        if description.trim().chars().count() > super::DESCRIPTION_LONGEST {
            return Err(refused("A calendar's description is at most 255 characters"));
        }
        if !is_colour(colour) {
            return Err(refused("A calendar's colour is #rrggbb"));
        }
        if let Some(why) = self.calendars_limit(false).await? {
            return Err(refused(why));
        }
        // Whether a default is to be set is known before the list is forgotten: both are kept, so this asks nothing
        // the window had not asked already.
        let had_default = self.calendar_settings().await.ok().and_then(|settings| settings.default_calendar);
        let first_own = self.calendars().await.ok().and_then(|list| {
            list.into_iter().find(|calendar| calendar.kind == CalendarKind::Mine && calendar.writable).map(|calendar| calendar.id)
        });
        let id = self
            .make_calendar(json!({ "Name": name, "Color": colour, "Description": description.trim(), "Display": 1 }))
            .await?;
        if let Err(error) = self.calendar_send(Method::PUT, &format!("/calendar/v1/{id}/settings"), new_calendar_settings(true)).await {
            // The web calendar warns and goes on: the calendar is made, with Proton's own defaults.
            tracing::warn!("the new calendar's defaults were not set: {error}");
        }
        if had_default.is_none() {
            let default = first_own.unwrap_or_else(|| id.clone());
            if self.calendar_send(Method::PUT, "/calendar/v1/user-settings", json!({ "DefaultCalendarID": default })).await.is_ok() {
                self.forget_calendars().await;
            }
        }
        Ok(id)
    }

    /// Subscribes to the calendar at `url` in `colour`, as the web calendar's "Add calendar" does: Proton checks the
    /// address first, and one it refuses is refused in the web calendar's words with nothing made; then a calendar is
    /// made with the address, which Proton fetches and keeps, read-only. Proton names it by its address, then by the
    /// name the calendar gives itself once fetched (`X-WR-CALNAME`; seen for lab account A, 2026-12-28), so no name is
    /// asked. Gives its ID.
    pub async fn subscribe_calendar(&self, url: &str, colour: &str) -> Result<String, MailError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(refused("Invalid URL"));
        }
        if !is_colour(colour) {
            return Err(refused("A calendar's colour is #rrggbb"));
        }
        if let Some(why) = self.calendars_limit(true).await? {
            return Err(refused(why));
        }
        let request = HttpReq::new(Method::POST, "/calendar/v1/subscription/validate")
            .body_json(json!({ "URL": url, "Mode": DOWNLOAD_AND_PARSE }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        // As the web calendar: a 422 is an address Proton cannot read; any other failure of the check is no refusal,
        // and the calendar is made (Proton says later if it cannot fetch it).
        if response.is(422u16) {
            return Err(refused("Invalid URL"));
        }
        let status = match response.ok() {
            Ok(answer) => answer.into_body_json::<Value>().ok().and_then(|answer| answer["ValidationResult"]["Result"].as_u64()).unwrap_or(0),
            Err(error) => match sdk(error) {
                MailError::Proton(Problem::Offline) => return Err(MailError::Proton(Problem::Offline)),
                _ => 0,
            },
        };
        if let Some(why) = subscription_refusal(status) {
            return Err(refused(why));
        }
        let id = self
            .make_calendar(json!({ "Name": kept_name(url), "Color": colour, "Description": "", "Display": 1, "URL": url }))
            .await?;
        if let Err(error) = self.calendar_send(Method::PUT, &format!("/calendar/v1/{id}/settings"), new_calendar_settings(false)).await {
            tracing::warn!("the subscription's defaults were not set: {error}");
        }
        Ok(id)
    }

    /// Proton's holiday calendars, as its directory lists them (those it hides left out), by country and language.
    /// Read once and kept as the list of calendars is: Add Holidays… opening again within it asks nothing.
    pub async fn holidays_directory(&self) -> Result<Vec<HolidaysCalendar>, MailError> {
        let mut kept = self.calendar_list().holidays.lock().await;
        if let Some((at, directory)) = &*kept
            && at.elapsed() < LIST_KEPT
        {
            return Ok(directory.clone());
        }
        let request = crate::api::get("/calendar/v1/directory", &[("Type", HOLIDAYS)]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Directory = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let mut directory: Vec<HolidaysCalendar> = answer.calendars.into_iter().filter(|calendar| !calendar.hidden).collect();
        directory.sort_by(|a, b| (a.country.as_str(), a.language.as_str()).cmp(&(b.country.as_str(), b.language.as_str())));
        *kept = Some((Instant::now(), directory.clone()));
        Ok(directory)
    }

    /// Joins the holiday calendar `holidays` in `colour`, its all-day events reminded by `reminders`, as the web
    /// calendar's "Add public holidays" does: for the person's first address, the directory's passphrase key encrypted
    /// to that address's key and the passphrase signed with it; then, when Proton's answer differs from `busy`, whether
    /// its days make the person busy. One already joined is refused unsent. Gives its ID.
    pub async fn add_holidays(&self, holidays: &HolidaysCalendar, colour: &str, reminders: &[Reminder], busy: bool) -> Result<String, MailError> {
        if !is_colour(colour) {
            return Err(refused("A calendar's colour is #rrggbb"));
        }
        if self.calendars().await?.iter().any(|calendar| calendar.id == holidays.calendar_id) {
            return Err(refused("You already added this holidays calendar"));
        }
        if let Some(why) = self.calendars_limit(true).await? {
            return Err(refused(why));
        }
        let address_id = {
            let tether = self.context().user_stash().connection();
            Address::all_send_enabled(&tether)
                .await
                .map_err(sdk)?
                .into_iter()
                .find_map(|address| address.remote_id)
                .ok_or_else(|| MailError::Sdk("the account has no address a calendar can belong to".to_owned()))?
        };
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = address_keys(self, &pgp, &address_id).await?;
        let (key_packet, signature) = join_payload(&pgp, &keys, holidays)?;
        let mut sorted = reminders.to_vec();
        sorted.sort_by_key(|reminder| (reminder.minutes_before, reminder.by_email));
        sorted.dedup();
        let body = json!({
            "PassphraseKeyPacket": key_packet,
            "Signature": signature,
            "Color": colour,
            "DefaultFullDayNotifications": sorted.iter().map(|reminder| reminder.json()).collect::<Vec<_>>(),
        });
        self.forget_calendars().await;
        let joined = self
            .calendar_send(Method::POST, &format!("/calendar/v1/{}/invitations/{address_id}/join", holidays.calendar_id), body)
            .await?;
        let id = joined["Calendar"]["ID"].as_str().unwrap_or(&holidays.calendar_id).to_owned();
        // The join takes no busy setting: it is set after, only when Proton's differs.
        let proton_busy = joined["CalendarSettings"]["MakesUserBusy"].as_u64().is_some_and(|busy| busy != 0);
        if proton_busy != busy {
            self.calendar_send(Method::PUT, &format!("/calendar/v1/{id}/settings"), json!({ "MakesUserBusy": u8::from(busy) })).await?;
        }
        Ok(id)
    }

    /// Removes the holiday calendar `calendar_id` from the person's calendars, as the web calendar does (the route that
    /// asks no password). Only a holiday calendar is removed here: any other is refused unsent.
    pub async fn remove_holidays(&self, calendar_id: &str) -> Result<(), MailError> {
        let calendars = self.calendars().await?;
        if !calendars.iter().any(|calendar| calendar.id == calendar_id && calendar.kind == CalendarKind::Holidays) {
            return Err(MailError::Unsupported("removing a calendar that is not one of Proton's holiday calendars"));
        }
        self.forget_calendars().await;
        self.calendar_send(Method::DELETE, &format!("/calendar/v1/{calendar_id}/managed"), Value::Null).await?;
        Ok(())
    }
}

/// What joining a holiday calendar gives Proton (`getJoinHolidaysCalendarData`): the directory's session key
/// encrypted to the address's primary key, and the directory's passphrase signed with it as text.
fn join_payload<P: PGPProviderSync>(
    pgp: &P,
    address: &mail_crypto_inbox::proton_crypto_account::keys::UnlockedAddressKeys<P>,
    holidays: &HolidaysCalendar,
) -> Result<(String, String), MailError> {
    let key = address.primary_default().ok_or_else(|| MailError::Sdk("the address has no key".to_owned()))?;
    let algorithm = match holidays.session_key.algorithm.to_lowercase().as_str() {
        "aes128" => SessionKeyAlgorithm::Aes128,
        "aes256" => SessionKeyAlgorithm::Aes256,
        other => return Err(MailError::Sdk(format!("Proton's holiday calendar has a key of an unknown kind ({other})"))),
    };
    let raw = BASE64_STANDARD.decode(&holidays.session_key.key).map_err(sdk)?;
    let session_key = pgp.session_key_import(raw, algorithm).map_err(sdk)?;
    let key_packet = pgp.new_encryptor().with_encryption_key(key.as_public_key()).encrypt_session_key(&session_key).map_err(sdk)?;
    let signature = pgp
        .new_signer()
        .with_signing_key(&key.private_key)
        .with_utf8()
        .sign_detached(holidays.passphrase.as_bytes(), DataEncoding::Armor)
        .map_err(sdk)?;
    Ok((BASE64_STANDARD.encode(key_packet), String::from_utf8(signature).map_err(sdk)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar(kind: CalendarKind) -> CalendarInfo {
        CalendarInfo {
            id: String::new(),
            name: String::new(),
            color: "#0A77A6".to_owned(),
            kind,
            email: String::new(),
            owner: String::new(),
            shown_at_proton: true,
            member_id: String::new(),
            description: String::new(),
            writable: kind == CalendarKind::Mine,
            disabled: false,
        }
    }

    /// The web calendar's limits: three calendars of every kind on a free plan, 25 on a paid one, and a place kept
    /// for one of the person's own.
    #[test]
    fn a_plan_keeps_its_number_of_calendars_and_one_of_ones_own() {
        use CalendarKind::{Holidays, Mine, Subscribed};
        let list = |kinds: &[CalendarKind]| kinds.iter().map(|kind| calendar(*kind)).collect::<Vec<_>>();
        assert_eq!(limit_reached(&list(&[Mine, Mine]), false, false), None);
        assert_eq!(limit_reached(&list(&[Mine, Mine]), false, true), None);
        let full = limit_reached(&list(&[Mine, Mine, Subscribed]), false, false).expect("full");
        assert!(full.starts_with("You've reached the maximum number of calendars available in your plan."));
        assert!(full.ends_with("upgrade your Proton plan to a Mail paid plan."));
        assert!(limit_reached(&list(&[Mine, Mine, Subscribed]), true, false).is_none());
        // Two others of three: the last place stays for one's own.
        assert_eq!(limit_reached(&list(&[Subscribed, Holidays]), false, false), None);
        assert!(limit_reached(&list(&[Subscribed, Holidays]), false, true).is_some());
        let paid = limit_reached(&list(&[Mine; 25]), true, false).expect("full");
        assert!(paid.ends_with("To add a new calendar, remove an existing one."));
    }

    fn holidays(id: &str, country: &str, code: &str, language: &str, language_code: &str, zones: &[&str]) -> HolidaysCalendar {
        HolidaysCalendar {
            calendar_id: id.to_owned(),
            country: country.to_owned(),
            country_code: code.to_owned(),
            language: language.to_owned(),
            language_code: language_code.to_owned(),
            timezones: zones.iter().map(|zone| (*zone).to_owned()).collect(),
            hidden: false,
            passphrase: String::new(),
            session_key: DirectoryKey { key: String::new(), algorithm: "aes256".to_owned() },
        }
    }

    fn directory() -> Vec<HolidaysCalendar> {
        vec![
            holidays("dk", "Denmark", "dk", "Danish", "da", &["Europe/Copenhagen"]),
            holidays("be-fr", "Belgium", "be", "French", "fr", &["Europe/Brussels"]),
            holidays("be-nl", "Belgium", "be", "Dutch", "nl", &["Europe/Brussels"]),
            holidays("ch-de", "Switzerland", "ch", "German", "de", &["Europe/Zurich"]),
            holidays("li", "Liechtenstein", "li", "German", "de", &["Europe/Zurich"]),
        ]
    }

    #[test]
    fn the_suggestion_follows_the_zone_and_then_the_language() {
        let directory = directory();
        let pick = |zone: &str, languages: &[&str]| {
            let languages: Vec<String> = languages.iter().map(|tag| (*tag).to_owned()).collect();
            suggested_holidays(&directory, zone, &languages).map(|calendar| calendar.calendar_id.clone())
        };
        assert_eq!(pick("Europe/Copenhagen", &["en-US"]), Some("dk".into()), "one country in the zone");
        assert_eq!(pick("Europe/Brussels", &["nl_BE"]), Some("be-nl".into()), "the country's calendar in the language");
        assert_eq!(pick("Europe/Brussels", &["en_GB"]), Some("be-nl".into()), "else its first by language name");
        assert_eq!(pick("Europe/Zurich", &["de_CH"]), Some("ch-de".into()), "a tag names one of several countries");
        assert_eq!(pick("Europe/Zurich", &["en_US"]), None, "several countries and no tag naming one");
        assert_eq!(pick("Asia/Tokyo", &["ja_JP"]), None, "no calendar in the zone");
    }

    #[test]
    fn a_subscription_proton_refuses_is_said_in_the_web_calendars_words() {
        assert_eq!(subscription_refusal(0), None);
        assert_eq!(subscription_refusal(2), Some("Unsupported calendar format"));
        assert_eq!(subscription_refusal(24), Some("Calendar link is not accessible from outside the calendar provider's ecosystem."));
        assert_eq!(subscription_refusal(99), Some("Failed to sync calendar"));
    }

    #[test]
    fn a_long_address_is_cut_into_a_name() {
        let long = format!("https://example.com/{}", "a".repeat(200));
        let name = kept_name(&long);
        assert_eq!(name.chars().count(), NAME_LONGEST);
        assert!(name.ends_with('…'));
        assert_eq!(kept_name("  Work  "), "Work");
    }

    #[test]
    fn the_directory_reads_as_proton_lists_it() {
        let answer: Directory = serde_json::from_value(json!({ "Code": 1000, "Calendars": [{
            "CalendarID": "h1", "Country": "Denmark", "CountryCode": "dk", "Hidden": false, "Language": "Danish",
            "LanguageCode": "da", "Passphrase": "-----BEGIN PGP MESSAGE-----", "SessionKey": { "Key": "AAAA", "Algorithm": "aes256" },
            "Timezones": ["Europe/Copenhagen"] }] }))
        .expect("read");
        assert_eq!(answer.calendars[0].country, "Denmark");
        assert_eq!(answer.calendars[0].timezones, vec!["Europe/Copenhagen".to_owned()]);
    }
}
