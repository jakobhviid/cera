//! Proton Meet links for events (DESIGN.md, "Making and changing events"; ARCHITECTURE.md, "Proton Meet links"),
//! made as Proton's web calendar makes them, in two requests (`GET core/v4/auth/modulus`, `POST meet/v1/meetings`):
//! - a password of twelve letters and digits, which only the link holds (after `#pwd-`);
//! - a new AES-256 session key, sealed with a key made from the password by bcrypt with a new salt (`SessionKey`,
//!   `Salt`), so whoever has the link opens the meeting;
//! - the meeting's name (the event's title) sealed with a key derived from the session key (`Name`);
//! - the password sealed to the person's primary user key and signed in Meet's context (`Password`), so their own
//!   apps can show the link again;
//! - an SRP verifier of the password on Proton's signed modulus (`SRPModulusID`, `SRPSalt`, `SRPVerifier`), by which a
//!   guest proves they hold the link.
//!
//! The event keeps the link (`cera_calendar::conference`). Removing it from the event asks Proton nothing more, as the
//! web calendar asks nothing: Proton deletes the meeting itself once no event holds its link, and with its event (seen
//! on the lab accounts, 2026-12-27). A meeting's name follows the event's title where the person hosts it, sent with the
//! event's change as the web calendar sends it (`VideoConferencingData.MeetEncryptedTitle`); the meeting's key is
//! kept in memory from its making, else asked once (`GET meet/v1/meetings/by-link/{id}`).
//!
//! Ported from Proton's web apps (WebClients, GPL-3.0): `packages/meet/hooks/useCreateMeeting.ts`, `useSaveMeeting.ts`,
//! `utils/cryptoUtils.ts` (`prepareMeetingCryptoData`, `encryptMeetingName`, `decryptSessionKey`),
//! `utils/getMeetingLink.ts`, `packages/shared/lib/api/meet.ts`, `packages/shared/lib/srp.ts` (`srpGetVerify`),
//! `packages/calendar-video-conferencing/protonMeetIntegration/useProtonMeetIntegration.ts` and
//! `useAutoAddMeetLinkNotification.tsx`.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use cera_calendar::conference::Conference;
use mail_crypto_inbox::proton_crypto::crypto::{
    Decryptor as _, DecryptorSync as _, Encryptor as _, EncryptorSync as _, PGPMessage as _, PGPProviderSync,
    SessionKey as _, SessionKeyAlgorithm,
};
use mail_crypto_inbox::proton_crypto::srp::{HashedPassword as _, SRPProvider as _};
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use secrecy::{ExposeSecret as _, SecretSlice};
use serde_json::{Value, json};

use mail_core_common::models::Address;

use super::EventFields;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// The link's password: twelve of these (`BASE_PASSWORD_LENGTH`, `getRandomString`'s `DEFAULT_CHARSET`).
const PASSWORD_LENGTH: usize = 12;
const PASSWORD_LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// The contexts Meet's keys and signatures are bound to (`cryptoUtils.ts`).
const NAME_KEY_INFO: &[u8] = b"aeskey.link.meet.proton";
const NAME_CONTEXT: &str = "metadata.meet.proton";
const PASSWORD_CONTEXT: &str = "pw.link.meet.proton";

/// The web app's `MeetingType.SCHEDULED`, `CustomPasswordState.NO_PASSWORD` and `ProtonCalendarState.FROM_PROTON_CALENDAR`.
const SCHEDULED: u8 = 2;
const NO_CUSTOM_PASSWORD: u8 = 0;
const FROM_PROTON_CALENDAR: u8 = 1;

/// Each Proton Meet meeting's key this account has made or opened, by its link name, with the name it was last
/// given: a title changed again re-seals the name without asking Proton for the key.
#[derive(Default)]
pub(crate) struct Meetings(Mutex<HashMap<String, Kept>>);

struct Kept {
    key: SecretSlice<u8>,
    name: String,
}

impl Meetings {
    fn keep(&self, link_name: &str, key: &[u8], name: &str) {
        if let Ok(mut kept) = self.0.lock() {
            kept.insert(link_name.to_owned(), Kept { key: SecretSlice::from(key.to_vec()), name: name.to_owned() });
        }
    }

    /// The name sealed anew for the meeting `link_name`, when its key is kept and its name is not `title` already.
    /// `Some(None)` when it is kept with that name.
    fn renamed(&self, link_name: &str, title: &str) -> Option<Option<Result<String, MailError>>> {
        let mut kept = self.0.lock().ok()?;
        let meeting = kept.get_mut(link_name)?;
        if meeting.name == title {
            return Some(None);
        }
        let sealed = seal_name(meeting.key.expose_secret(), title);
        if sealed.is_ok() {
            title.clone_into(&mut meeting.name);
        }
        Some(Some(sealed))
    }
}

/// A new link's password, each letter drawn evenly from [`PASSWORD_LETTERS`].
fn new_password() -> String {
    let mut password = String::with_capacity(PASSWORD_LENGTH);
    // 248 is the largest multiple of 62 a byte holds: a byte above it is drawn again, so no letter is likelier.
    let limit = 256 - 256 % PASSWORD_LETTERS.len();
    while password.len() < PASSWORD_LENGTH {
        for byte in generate_secure_random_bytes::<32>() {
            if usize::from(byte) < limit && password.len() < PASSWORD_LENGTH {
                password.push(char::from(PASSWORD_LETTERS[usize::from(byte) % PASSWORD_LETTERS.len()]));
            }
        }
    }
    password
}

/// The key the session key is sealed with: the password's bcrypt hash with `salt`, as Proton's key passwords are
/// made (`computeKeyPassword`).
fn passphrase(password: &str, salt: &[u8]) -> Result<String, MailError> {
    let srp = mail_crypto_inbox::proton_crypto::new_srp_provider();
    let hashed = srp.mailbox_password(password, salt).map_err(sdk)?;
    String::from_utf8(hashed.password_hash().to_vec()).map_err(sdk)
}

/// `name` sealed with the key derived from the meeting's session key (`encryptMeetingName`): the IV, the sealed name
/// and its tag, in base64.
fn seal_name(session_key: &[u8], name: &str) -> Result<String, MailError> {
    let key = proton_crypto_subtle::hkdf::derive_aes_gcm_key(session_key, &[0; 32], NAME_KEY_INFO).map_err(sdk)?;
    let sealed = key.encrypt(name.as_bytes(), Some(NAME_CONTEXT)).map_err(sdk)?;
    Ok(BASE64_STANDARD.encode(sealed.encode()))
}

/// `sealed` opened with the meeting's session key (`decryptMeetingName`).
pub(crate) fn open_name(session_key: &[u8], sealed: &str) -> Result<String, MailError> {
    let key = proton_crypto_subtle::hkdf::derive_aes_gcm_key(session_key, &[0; 32], NAME_KEY_INFO).map_err(sdk)?;
    let bytes = BASE64_STANDARD.decode(sealed).map_err(sdk)?;
    let ciphertext = proton_crypto_subtle::aead::AesGcmCiphertext::decode(&bytes).map_err(sdk)?;
    let opened = key.decrypt(ciphertext, Some(NAME_CONTEXT)).map_err(sdk)?;
    String::from_utf8(opened.to_vec()).map_err(sdk)
}

/// The meeting's session key from Proton's `SessionKey` and `Salt` and the link's password (`decryptSessionKey`).
pub(crate) fn open_session_key(sealed_key: &str, salt: &str, password: &str) -> Result<Vec<u8>, MailError> {
    let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
    let salt = BASE64_STANDARD.decode(salt).map_err(sdk)?;
    let passphrase = passphrase(password, &salt)?;
    let packets = BASE64_STANDARD.decode(sealed_key).map_err(sdk)?;
    let key = pgp.new_decryptor().with_passphrase(&passphrase).decrypt_session_key(packets).map_err(sdk)?;
    Ok(key.export().as_ref().to_vec())
}

/// A meeting about to be made: the request's body, and what only Cera keeps (the password, the session key).
struct Prepared {
    body: Value,
    password: String,
    session_key: Vec<u8>,
}

/// The sealed parts of a new meeting called `name` (`prepareMeetingCryptoData`), for the address `address_id`, its
/// password sealed to `user_key`; `modulus` is Proton's signed SRP modulus and `modulus_id` its ID.
fn prepare<P: PGPProviderSync>(
    pgp: &P,
    user_key: (&P::PrivateKey, &P::PublicKey),
    address_id: &str,
    name: &str,
    (modulus, modulus_id): (&str, &str),
) -> Result<Prepared, MailError> {
    let password = new_password();
    let salt = generate_secure_random_bytes::<16>();
    let passphrase = passphrase(&password, &salt)?;
    let session_key = pgp.session_key_generate(SessionKeyAlgorithm::Aes256).map_err(sdk)?;
    let sealed_key = pgp.new_encryptor().with_passphrase(&passphrase).encrypt_session_key(&session_key).map_err(sdk)?;
    let context = pgp.new_signing_context(PASSWORD_CONTEXT.to_owned(), true);
    let sealed_password = pgp
        .new_encryptor()
        .with_encryption_key(user_key.1)
        .with_signing_key(user_key.0)
        .with_signing_context(&context)
        .encrypt(password.as_bytes())
        .map_err(sdk)?
        .armor()
        .map_err(sdk)?;
    let verifier = mail_crypto_inbox::proton_crypto::new_srp_provider().generate_client_verifier(&password, modulus).map_err(sdk)?;
    let session_key = session_key.export().as_ref().to_vec();
    let body = json!({
        "Name": seal_name(&session_key, name)?,
        "Password": String::from_utf8(sealed_password).map_err(sdk)?,
        "Salt": BASE64_STANDARD.encode(salt),
        "SessionKey": BASE64_STANDARD.encode(sealed_key),
        "SRPModulusID": modulus_id,
        "SRPSalt": verifier.salt,
        "SRPVerifier": verifier.verifier,
        "AddressID": address_id,
        "StartTime": null,
        "EndTime": null,
        "RRule": null,
        "Timezone": null,
        "CustomPassword": NO_CUSTOM_PASSWORD,
        "Type": SCHEDULED,
        "ProtonCalendar": FROM_PROTON_CALENDAR,
    });
    Ok(Prepared { body, password, session_key })
}

impl OpenAccount {
    /// Makes a Proton Meet meeting for an event of the calendar `calendar_id` titled `title`, and gives the
    /// conference to put into the event (`createVideoConferenceMeeting`): two requests, as the web calendar's. The
    /// person's first address that sends makes it (`getMeetingDependencies`), the calendar's address hosts it.
    pub async fn create_meet_link(&self, calendar_id: &str, title: &str) -> Result<Conference, MailError> {
        let (made, _) = self.make_meeting(calendar_id, title).await?;
        Ok(made)
    }

    /// [`Self::create_meet_link`], with Proton's answer (the meeting's `ID` in it, for deleting it).
    pub(crate) async fn make_meeting(&self, calendar_id: &str, title: &str) -> Result<(Conference, Value), MailError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        let host = self.organizer(&bootstrap).await?.email;
        let user_keys = self.user_keys(&pgp).await?;
        let user_key = user_keys.first().ok_or_else(|| MailError::Sdk("the account has no user key".to_owned()))?;
        let address_id = match self.context().user_context().address_service().find_valid_sender_address().await.map_err(sdk)? {
            Some(Address { remote_id: Some(id), .. }) => id.to_string(),
            _ => bootstrap.member().address_id.to_string(),
        };
        let modulus = self.modulus().await?;
        let modulus = (
            modulus["Modulus"].as_str().ok_or_else(|| MailError::Sdk("Proton gave no SRP modulus".to_owned()))?,
            modulus["ModulusID"].as_str().ok_or_else(|| MailError::Sdk("Proton gave no SRP modulus ID".to_owned()))?,
        );
        let prepared = prepare(&pgp, (&user_key.private_key, &user_key.public_key), &address_id, title.trim(), modulus)?;
        let answer = self.meet_create(&prepared.body).await?;
        let meeting = &answer["Meeting"];
        let link_name = meeting["MeetingLinkName"].as_str().filter(|name| !name.is_empty());
        let Some(link_name) = link_name else {
            return Err(MailError::Sdk("Proton made the meeting but did not give its link".to_owned()));
        };
        self.meetings().keep(link_name, &prepared.session_key, title.trim());
        Ok((Conference::proton_meet(link_name, &prepared.password, &host), answer.clone()))
    }

    /// Proton's signed SRP modulus and its ID (`getModulus`), as asked for each new meeting.
    pub(crate) async fn modulus(&self) -> Result<Value, MailError> {
        let request = crate::api::get("/core/v4/auth/modulus", &[]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }

    /// Proton's answer to a new meeting, as it came.
    pub(crate) async fn meet_create(&self, body: &Value) -> Result<Value, MailError> {
        let request = HttpReq::new(Method::POST, "/meet/v1/meetings").body_json(body.clone()).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }

    /// The meeting a link names, as Proton keeps it (`getMeetingByLinkName`).
    pub(crate) async fn meeting_by_link(&self, link_name: &str) -> Result<Value, MailError> {
        self.meeting_by_link_path(&format!("/meet/v1/meetings/by-link/{link_name}")).await
    }

    /// Deletes the meeting `meeting_id` at Proton (`deleteMeetingCall`). Cera's windows never do, as the web calendar
    /// never does: Proton deletes a meeting no event holds. For cleaning up after a lab check.
    pub async fn delete_meeting(&self, meeting_id: &str) -> Result<Value, MailError> {
        let request = HttpReq::new(Method::DELETE, format!("/meet/v1/meetings/{meeting_id}"));
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }

    /// Whether Proton's setting asks for a Proton Meet link in `fields` now (`shouldAutoAddMeetingLink`, with
    /// `canAutoAddMeeting`): "Add Proton Meet Links Automatically" is on and the event is given its first invitees,
    /// `before` being those it had (none for a new event), the calendar's own address not counted. Asks Proton
    /// nothing while the calendar settings are kept.
    pub async fn adds_meet_link(&self, calendar_id: &str, before: &[super::Invitee], fields: &EventFields) -> Result<bool, MailError> {
        let others = |invitees: &[super::Invitee], own: &str| invitees.iter().filter(|invitee| !super::edit::same_address(&invitee.email, own)).count();
        if fields.attendees.is_empty() || fields.conference.is_some() {
            return Ok(false);
        }
        if !self.calendar_settings().await?.meet_links_automatically {
            return Ok(false);
        }
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        let own = self.organizer(&bootstrap).await?.email;
        Ok(cera_calendar::conference::adds_meet_link(
            fields.conference.as_ref(),
            &fields.location,
            &fields.description,
            others(before, &own),
            others(&fields.attendees, &own),
        ))
    }

    /// The meeting's new name to send with a change to the event (`VideoConferencingData.MeetEncryptedTitle`), when
    /// the event has a Proton Meet link the calendar's address hosts and its title is not the meeting's name. The key
    /// of a meeting made or opened before is kept; another is asked for only when the title changed (`previous`).
    /// The change goes without it if it cannot be made: the event matters more than the meeting's name.
    pub(crate) async fn meet_title(&self, host: &str, fields: &EventFields, previous: Option<&str>) -> Option<String> {
        let conference = fields.conference.as_ref().filter(|conference| conference.is_proton_meet())?;
        if !conference.host.as_deref().is_some_and(|by| super::edit::same_address(by, host)) {
            return None;
        }
        let title = fields.title.trim();
        if let Some(renamed) = self.meetings().renamed(&conference.id, title) {
            return renamed.and_then(|sealed| sealed.inspect_err(|error| tracing::warn!(%error, "the meeting's name could not be sealed")).ok());
        }
        if previous.is_none_or(|previous| previous.trim() == title) {
            return None;
        }
        let opened = async {
            let answer = self.meeting_by_link(&conference.id).await?;
            let meeting = &answer["Meeting"];
            let password = conference.meet_password().ok_or_else(|| MailError::Sdk("the link has no password".to_owned()))?;
            let key = open_session_key(
                meeting["SessionKey"].as_str().unwrap_or_default(),
                meeting["Salt"].as_str().unwrap_or_default(),
                password,
            )?;
            self.meetings().keep(&conference.id, &key, previous.unwrap_or_default().trim());
            Ok::<_, MailError>(())
        };
        if let Err(error) = opened.await {
            tracing::warn!(%error, "the meeting's key could not be opened to rename it");
            return None;
        }
        self.meetings().renamed(&conference.id, title).flatten().and_then(Result::ok)
    }
}

/// What [`OpenAccount::check_meet_link`] found, each check by name; never the link's password.
#[derive(Clone, Debug, Default)]
pub struct MeetCheck {
    pub checks: Vec<(&'static str, Result<(), String>)>,
    /// What was seen of Proton's own handling, which is not Cera's to pass or fail.
    pub notes: Vec<String>,
    /// Proton's answers, for their shapes (`crate::contract`): the meeting made, read by its link, and deleted.
    pub answers: Vec<(&'static str, Value)>,
}

impl MeetCheck {
    fn check(&mut self, name: &'static str, result: Result<(), String>) {
        self.checks.push((name, result));
    }
}

impl OpenAccount {
    /// Makes a Proton Meet link as an event's would be, and checks it as Proton's apps would use it, for the lab
    /// accounts only (AGENTS.md): its meeting read back by its link, its session key and name opened with the link's
    /// password, a guest's SRP proof of the password taken by Proton (`meetSrpRequests.ts`), and an event made with it
    /// in `calendar_id` more than a month ahead, read back with its conference and its notes without the block. The
    /// event and the meeting are deleted after, whatever the checks found.
    pub async fn check_meet_link(&self, calendar_id: &str) -> Result<MeetCheck, MailError> {
        let mut found = MeetCheck::default();
        let title = "Cera Meet link check";
        let (conference, made) = self.make_meeting(calendar_id, title).await?;
        let meeting_id = made["Meeting"]["ID"].as_str().unwrap_or_default().to_owned();
        found.answers.push(("meet-create", made));
        found.check("made", Ok(()));
        let password = conference.meet_password().unwrap_or_default().to_owned();

        let read = self.meeting_by_link(&conference.id).await;
        found.check("read by its link", read.as_ref().map(|_| ()).map_err(ToString::to_string));
        if let Ok(answer) = &read {
            found.answers.push(("meet-by-link", answer.clone()));
            let meeting = &answer["Meeting"];
            let opened = open_session_key(
                meeting["SessionKey"].as_str().unwrap_or_default(),
                meeting["Salt"].as_str().unwrap_or_default(),
                &password,
            )
            .and_then(|key| open_name(&key, meeting["MeetingName"].as_str().unwrap_or_default()));
            found.check(
                "its key and name opened with the link's password",
                match opened {
                    Ok(name) if name == title => Ok(()),
                    Ok(_) => Err("the name opened is not the title".to_owned()),
                    Err(error) => Err(error.to_string()),
                },
            );
        }
        found.check("a guest's proof of the password taken", self.guest_proof(&conference.id, &password).await.map_err(|error| error.to_string()));

        let start = jiff::Zoned::now().with_time_zone(jiff::tz::TimeZone::UTC).date().checked_add(jiff::Span::new().days(35)).map_err(sdk)?;
        let start = start.at(9, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).map_err(sdk)?;
        let end = start.checked_add(jiff::Span::new().hours(1)).map_err(sdk)?;
        let fields = EventFields {
            title: title.to_owned(),
            location: String::new(),
            description: "Made by cera-dev to check a Proton Meet link; deleted at once.".to_owned(),
            when: super::When::Timed { start, end },
            repeat: None,
            reminders: Some(Vec::new()),
            attendees: Vec::new(),
            conference: Some(conference.clone()),
        };
        match self.create_event(calendar_id, &fields).await {
            Ok(event_id) => {
                let back = self.event(calendar_id, &event_id).await;
                found.check(
                    "an event made with it reads back with it",
                    match back {
                        Ok(back) if back.conference == fields.conference && back.description == fields.description => Ok(()),
                        Ok(back) => Err(format!("read back as {:?}, notes {:?}", back.conference, back.description)),
                        Err(error) => Err(error.to_string()),
                    },
                );
                found.check(
                    "the meeting there while the event holds its link",
                    self.meeting_by_link(&conference.id).await.map(|_| ()).map_err(|error| error.to_string()),
                );
                let removed = EventFields { conference: None, ..fields.clone() };
                let taken = self.update_event(calendar_id, &event_id, &removed).await;
                let back = self.event(calendar_id, &event_id).await;
                found.check(
                    "its link removed from the event",
                    match (taken, back) {
                        (Ok(()), Ok(back)) if back.conference.is_none() && back.description == fields.description => Ok(()),
                        (Ok(()), Ok(back)) => Err(format!("read back as {:?}, notes {:?}", back.conference, back.description)),
                        (Err(error), _) | (_, Err(error)) => Err(error.to_string()),
                    },
                );
                let kept = self.meeting_by_link(&conference.id).await.is_ok();
                found.notes.push(format!("with its link removed from the event, the meeting {}", if kept { "stays at Proton" } else { "is gone" }));
                found.check("the event deleted", self.delete_event(calendar_id, &event_id).await.map_err(|error| error.to_string()));
            }
            Err(error) => found.check("an event made with it", Err(error.to_string())),
        }
        // Proton may delete a meeting with its event; one still there is deleted here.
        if self.meeting_by_link(&conference.id).await.is_ok() {
            let deleted = self.delete_meeting(&meeting_id).await;
            found.check("the meeting deleted", deleted.as_ref().map(|_| ()).map_err(ToString::to_string));
            if let Ok(answer) = deleted {
                found.answers.push(("meet-delete", answer));
            }
        } else {
            found.notes.push("the meeting went with its event".to_owned());
        }
        found.check("no meeting left at Proton", if self.meeting_by_link(&conference.id).await.is_ok() { Err("it is still there".to_owned()) } else { Ok(()) });
        Ok(found)
    }

    /// A guest's SRP login to the meeting `link_name` with `password` (`requestHandshakeInfo`, `requestSessionToken`),
    /// its server's proof checked.
    async fn guest_proof(&self, link_name: &str, password: &str) -> Result<(), MailError> {
        let info = self.meeting_by_link_path(&format!("/meet/v1/meetings/links/{link_name}/info")).await?;
        let text = |key: &str| info[key].as_str().map(str::to_owned).ok_or_else(|| MailError::Sdk(format!("the handshake has no {key}")));
        let version = u8::try_from(info["Version"].as_u64().unwrap_or(4)).map_err(sdk)?;
        let proof = mail_crypto_inbox::proton_crypto::new_srp_provider()
            .generate_client_proof("", password, version, &text("Salt")?, &text("Modulus")?, &text("ServerEphemeral")?)
            .map_err(sdk)?;
        let body = json!({ "ClientEphemeral": proof.ephemeral, "ClientProof": proof.proof, "SRPSession": text("SRPSession")? });
        let request = HttpReq::new(Method::POST, format!("/meet/v1/meetings/links/{link_name}/auth")).body_json(body).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        if proof.compare_server_proof(answer["ServerProof"].as_str().unwrap_or_default()) {
            Ok(())
        } else {
            Err(MailError::Sdk("Proton's proof is not the one expected".to_owned()))
        }
    }

    async fn meeting_by_link_path(&self, path: &str) -> Result<Value, MailError> {
        let request = crate::api::get(path, &[]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_twelve_letters_and_digits() {
        let passwords: Vec<String> = (0..50).map(|_| new_password()).collect();
        for password in &passwords {
            assert_eq!(password.len(), PASSWORD_LENGTH);
            assert!(password.bytes().all(|byte| PASSWORD_LETTERS.contains(&byte)));
        }
        assert!(passwords.windows(2).any(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn a_name_sealed_opens_with_the_same_key_only() {
        let key = [7u8; 32];
        let sealed = seal_name(&key, "Design review").expect("sealed");
        assert_eq!(open_name(&key, &sealed).expect("opened"), "Design review");
        assert!(open_name(&[8u8; 32], &sealed).is_err());
        // The IV (12 bytes), the name and the tag (16 bytes).
        assert_eq!(BASE64_STANDARD.decode(&sealed).expect("base64").len(), 12 + "Design review".len() + 16);
    }
}
