use base64::prelude::*;
use proton_crypto_subtle::SubtleError;
use proton_crypto_subtle::aead::{AES_GCM_256_IV_SIZE_LEGACY, AesGcmCiphertext, AesGcmKey};
use serde::Deserialize;
use thiserror::Error;
use tracing::debug;

#[derive(Debug, Error)]
pub enum ForkPayloadError {
    #[error("invalid key: {0}")]
    InvalidKey(#[source] SubtleError),

    #[error("decrypt: {0}")]
    Decrypt(#[source] SubtleError),

    #[error("decrypt legacy: {0}")]
    DecryptLegacy(#[source] SubtleError),

    #[error("base64 decode: {0}")]
    Base64Decode(#[from] base64::DecodeError),

    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ForkPayload {
    key_password: String,
}

pub fn decode_fork_payload_base64(payload: &str, key: &[u8]) -> Result<Vec<u8>, ForkPayloadError> {
    decode_fork_payload(&BASE64_STANDARD.decode(payload)?, key)
}

/// The associated data Proton's sign-in page binds to fork payloads of versions 2 and 3 (WebClients,
/// `packages/shared/lib/authentication/fork/blob.ts`).
const FORK_CONTEXT: &str = "fork";

/// Decrypts a fork payload of any version Proton's sign-in page makes: version 1 (a 16-byte IV, no associated
/// data), 2 (a 16-byte IV and "fork") and 3 (a 12-byte IV and "fork"), and a 12-byte IV without associated data.
/// The payload does not say its version, so each is tried; AES-GCM's tag makes a wrong guess fail, never succeed.
pub fn decode_fork_payload(payload: &[u8], key: &[u8]) -> Result<Vec<u8>, ForkPayloadError> {
    let key = AesGcmKey::from_bytes(key).map_err(ForkPayloadError::InvalidKey)?;

    let payload_bytes = decode_decrypt_legacy(payload, &key, None)
        .or_else(|_| decode_decrypt_legacy(payload, &key, Some(FORK_CONTEXT)))
        .inspect_err(|_| debug!("legacy decryption failed, trying non-legacy"))
        .or_else(|_| decode_decrypt(payload, &key, Some(FORK_CONTEXT)))
        .or_else(|_| decode_decrypt(payload, &key, None))?;

    let password = serde_json::from_slice::<ForkPayload>(&payload_bytes)
        .map(|res| res.key_password)
        .map(|res| res.into_bytes())?;

    Ok(password)
}

fn decode_decrypt(
    payload: &[u8],
    key: &AesGcmKey,
    context: Option<&str>,
) -> Result<Vec<u8>, ForkPayloadError> {
    AesGcmCiphertext::decode(payload)
        .and_then(|ciphertext| key.decrypt(ciphertext, context))
        .map_err(ForkPayloadError::Decrypt)
}

fn decode_decrypt_legacy(
    payload: &[u8],
    key: &AesGcmKey,
    context: Option<&str>,
) -> Result<Vec<u8>, ForkPayloadError> {
    if payload.len() <= AES_GCM_256_IV_SIZE_LEGACY {
        return Err(ForkPayloadError::DecryptLegacy(SubtleError::InvalidCiphertext));
    }
    AesGcmCiphertext::decode_legacy(payload)
        .and_then(|ciphertext| key.decrypt_legacy(ciphertext, context))
        .map_err(ForkPayloadError::DecryptLegacy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use serde_json::json;

    const KEY: &[u8; 32] = &[0x42; 32];
    const WRONG_KEY: &[u8; 32] = &[0x13; 32];

    fn encrypt(passphrase: &str) -> Result<Vec<u8>> {
        let key = AesGcmKey::from_bytes(KEY)?;
        let json = json!({ "keyPassword": passphrase });
        let bytes = json.to_string().into_bytes();
        Ok(key.encrypt(bytes, None)?.encode())
    }

    fn encrypt_legacy(passphrase: &str) -> Result<Vec<u8>> {
        let key = AesGcmKey::from_bytes(KEY)?;
        let json = json!({ "keyPassword": passphrase });
        let bytes = json.to_string().into_bytes();
        Ok(key.encrypt_legacy(bytes, None)?.encode())
    }

    #[test]
    fn test_roundtrip() -> Result<()> {
        let passphrase = "another-secret-passphrase";
        let decoded = decode_fork_payload(&encrypt(passphrase)?, KEY)?;
        assert_eq!(decoded, passphrase.as_bytes());
        Ok(())
    }

    #[test]
    fn test_roundtrip_legacy() -> Result<()> {
        let passphrase = "my-super-secret-passphrase";
        let decoded = decode_fork_payload(&encrypt_legacy(passphrase)?, KEY)?;
        assert_eq!(decoded, passphrase.as_bytes());
        Ok(())
    }

    #[test]
    fn test_wrong_key() -> Result<()> {
        let res = decode_fork_payload(&encrypt_legacy("whatever")?, WRONG_KEY);
        assert!(res.is_err());
        Ok(())
    }

    /// Payloads made as Proton's sign-in page makes them, by Proton's own AES-GCM code
    /// (`@protontech/crypto` 2.2.0, `subtle/aesGcm.ts`), with WebClients' choice of IV and associated data per
    /// version (`fork/blob.ts`). Cera's `tools/fork-vectors/generate.mjs` made them.
    const WEB_KEY: &[u8; 32] = &[0x42; 32];
    const WEB_KEY_PASSWORD: &str = "Ow2Bsd7XyQnLmT1pHkV9aZcR4eUfJ8g";
    const WEB_V1: &str = "9Bl7QhFDJvq6/dzN2cbK8ONZYHUNQALGjzmWhitk1OmOZlbwEcCIwovSRjcyZy7X2M15Kc+W6JxTmUxymqEmGhezjvJxAafmySMFhDTGwyKrAHaNO1z9849UWxwZ61fJWPs=";
    const WEB_V2: &str = "8W+nrW3xctHFT0SSZONqOKCeHz7FeKc7H4d+aR0i51EuRiWgRLtIIM+iabMSl+6hV2WHBN262E/sFdQ2s7JstLjOTSygn1RY086h+ICtaoPpidwKoQcia+uvn3b0yntm0F4=";
    const WEB_V3: &str = "C2k9lWS+t+PNN/CkO0Cu9O37MxKMfvwV53xw831R2tcRACncBh60BzByxnY543HHPls/MVE8+6YtRH0f+eXoWPN8NQ7xO6pf6v2fs21tCiO2iNs4zWB1YNkA+2Hjaw==";

    #[test]
    fn test_web_payload_v1() -> Result<()> {
        assert_eq!(decode_fork_payload_base64(WEB_V1, WEB_KEY)?, WEB_KEY_PASSWORD.as_bytes());
        Ok(())
    }

    #[test]
    fn test_web_payload_v2() -> Result<()> {
        assert_eq!(decode_fork_payload_base64(WEB_V2, WEB_KEY)?, WEB_KEY_PASSWORD.as_bytes());
        Ok(())
    }

    #[test]
    fn test_web_payload_v3() -> Result<()> {
        assert_eq!(decode_fork_payload_base64(WEB_V3, WEB_KEY)?, WEB_KEY_PASSWORD.as_bytes());
        Ok(())
    }

    #[test]
    fn test_short_payload_is_an_error() {
        assert!(decode_fork_payload(&[0; 8], KEY).is_err());
    }

    #[test]
    fn test_web_payload_wrong_key() {
        for payload in [WEB_V1, WEB_V2, WEB_V3] {
            assert!(decode_fork_payload_base64(payload, WRONG_KEY).is_err());
        }
    }
}
