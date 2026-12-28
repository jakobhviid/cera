//! Making a calendar, as the web calendar makes one (`setupCalendarHelper.ts`, `useGetCalendarActions.ts`,
//! `calendarKeys.ts`): the calendar made for one of the person's addresses (`POST calendar/v1`), then its key given
//! to Proton (`POST calendar/v1/{id}/keys`): a new key locked with a random passphrase, the passphrase signed with the
//! address's key and encrypted to it, its data and key packets apart. A person with no calendar gets their first as
//! the web calendar makes it the first time it opens for them.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use jiff::tz::TimeZone;
use mail_core_common::models::Address;
use mail_crypto_calendar::UnlockedCalendarKey;
use mail_crypto_inbox::proton_crypto::crypto::{
    AsPublicKeyRef as _, DataEncoding, Encryptor as _, EncryptorSync as _, PGPMessage as _, PGPProviderSync,
    SessionKeyAlgorithm, Signer as _, SignerSync as _,
};
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde_json::{Value, json};

use super::address_keys;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// The web calendar's `DEFAULT_CALENDAR`.
pub const FIRST_CALENDAR_NAME: &str = "My calendar";

/// Proton's accent colours (`ACCENT_COLORS`), from which a new calendar takes one.
pub const CALENDAR_COLOURS: [&str; 20] = [
    "#8080FF", "#DB60D6", "#EC3E7C", "#F78400", "#936D58", "#5252CC", "#A839A4", "#BA1E55", "#C44800", "#54473F",
    "#415DF0", "#179FD9", "#1DA583", "#3CBB3A", "#B4A40E", "#273EB2", "#0A77A6", "#0F735A", "#258723", "#807304",
];

impl OpenAccount {
    /// Makes a calendar named `name` in `colour` (`#rrggbb`) for the person's first address, and gives its ID.
    pub async fn create_calendar(&self, name: &str, colour: &str) -> Result<String, MailError> {
        self.make_calendar(json!({ "Name": name, "Color": colour, "Description": "", "Display": 1 })).await
    }

    /// Makes a calendar of `fields` (its name, colour, description, display, and a subscription's URL) for the
    /// person's first address, and gives its key to Proton, as the web calendar's `handleCreateCalendar` does. A
    /// calendar whose key Proton refuses is taken back. Gives its ID.
    pub(super) async fn make_calendar(&self, mut fields: Value) -> Result<String, MailError> {
        let address_id = {
            let tether = self.context().user_stash().connection();
            let addresses = Address::all_send_enabled(&tether).await.map_err(sdk)?;
            addresses
                .into_iter()
                .find_map(|address| address.remote_id)
                .ok_or_else(|| MailError::Sdk("the account has no address a calendar can belong to".to_owned()))?
        };
        // The list kept is out of date once Proton has the new one.
        self.forget_calendars().await;
        let made = self
            .calendar_send(Method::POST, "/calendar/v1", {
                fields["AddressID"] = json!(address_id.to_string());
                fields
            })
            .await?;
        let id = made["Calendar"]["ID"]
            .as_str()
            .ok_or_else(|| MailError::Sdk("Proton gave the new calendar no ID".to_owned()))?
            .to_owned();
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keyed = match key_payload(&pgp, &address_keys(self, &pgp, &address_id).await?, &address_id.to_string()) {
            Ok(payload) => self.calendar_send(Method::POST, &format!("/calendar/v1/{id}/keys"), payload).await,
            Err(error) => Err(error),
        };
        if let Err(error) = keyed {
            // A calendar without its key cannot hold events: take it back rather than leave it half made.
            let _ = self.calendar_send(Method::DELETE, &format!("/calendar/v1/{id}"), Value::Null).await;
            return Err(error);
        }
        Ok(id)
    }

    /// The person's first calendar, made as the web calendar makes it the first time it opens for a person with
    /// none: [`FIRST_CALENDAR_NAME`], in one of Proton's colours, and the zone the person is in taken as their
    /// calendar's zone, kept following them. Gives its ID. A window calls it when [`Self::calendars`] finds none.
    pub async fn create_first_calendar(&self) -> Result<String, MailError> {
        let pick = usize::from(generate_secure_random_bytes::<1>()[0]) % CALENDAR_COLOURS.len();
        let id = self.create_calendar(FIRST_CALENDAR_NAME, CALENDAR_COLOURS[pick]).await?;
        let mut settings = json!({ "AutoDetectPrimaryTimezone": 1 });
        if let Some(zone) = TimeZone::system().iana_name() {
            settings["PrimaryTimezone"] = json!(cera_calendar::zones::proton_zone(zone));
        }
        self.calendar_send(Method::PUT, "/calendar/v1/user-settings", settings).await?;
        Ok(id)
    }

    /// One request Cera builds to Proton's calendar, and its answer.
    pub(super) async fn calendar_send(&self, method: Method, path: &str, body: Value) -> Result<Value, MailError> {
        let mut request = HttpReq::new(method, path);
        if !body.is_null() {
            request = request.body_json(body).map_err(sdk)?;
        }
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }
}

/// A new calendar key as Proton takes it (`generateCalendarKeyPayload`).
fn key_payload<P: PGPProviderSync>(
    pgp: &P,
    address: &mail_crypto_inbox::proton_crypto_account::keys::UnlockedAddressKeys<P>,
    address_id: &str,
) -> Result<Value, MailError> {
    let key = address.primary_default().ok_or_else(|| MailError::Sdk("the address has no key".to_owned()))?;
    let calendar = UnlockedCalendarKey::generate(pgp).map_err(sdk)?;
    let passphrase = BASE64_STANDARD.encode(generate_secure_random_bytes::<32>());
    let private_key = pgp.private_key_export(&calendar.private_key, &passphrase, DataEncoding::Armor).map_err(sdk)?;
    let private_key = String::from_utf8(private_key.as_ref().to_vec()).map_err(sdk)?;
    let signature = pgp
        .new_signer()
        .with_signing_key(&key.private_key)
        .with_utf8()
        .sign_detached(passphrase.as_bytes(), DataEncoding::Armor)
        .map_err(sdk)?;
    let signature = String::from_utf8(signature).map_err(sdk)?;
    // The passphrase encrypted with a session key of its own, so the data packet stands alone, and that key
    // encrypted to the address apart (`encryptPassphrase`).
    let session_key = pgp.session_key_generate(SessionKeyAlgorithm::default()).map_err(sdk)?;
    let data = pgp.new_encryptor().with_session_key_ref(&session_key).with_utf8().encrypt(&passphrase).map_err(sdk)?;
    let key_packet =
        pgp.new_encryptor().with_encryption_key(key.as_public_key()).encrypt_session_key(&session_key).map_err(sdk)?;
    Ok(json!({
        "AddressID": address_id,
        "Signature": signature,
        "PrivateKey": private_key,
        "Passphrase": {
            "DataPacket": BASE64_STANDARD.encode(data.as_data_packet()),
            "KeyPacket": BASE64_STANDARD.encode(key_packet),
        },
    }))
}
