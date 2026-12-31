// Copyright 2025 Nexun Foundation
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//      http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use crate::{MimiContent, MimiContentAsRef, MimiContentError, MimiContentSerialize, TstrRef};

/// From IANA Named Hash Algorithm Registry <https://www.iana.org/assignments/named-information/named-information.xhtml#hash-alg>
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(transparent)]
#[serde(transparent)]
pub struct MessageIdHashAlg(u8);

impl MessageIdHashAlg {
    pub const SHA256: Self = Self(0x01);
    pub const SHA256_128: Self = Self(0x02);
    pub const SHA256_120: Self = Self(0x03);
    pub const SHA256_96: Self = Self(0x04);
    pub const SHA256_64: Self = Self(0x05);
    pub const SHA256_32: Self = Self(0x06);
    pub const SHA384: Self = Self(0x07);
    pub const SHA512: Self = Self(0x08);
    pub const SHA3_224: Self = Self(0x09);
    pub const SHA3_256: Self = Self(0x0A);
    pub const SHA3_384: Self = Self(0x0B);
    pub const SHA3_512: Self = Self(0x0C);
    const CUSTOM_RANGE: std::ops::RangeInclusive<u8> = 64..=u8::MAX;

    /// This method will return `None` if the provided identifier is not within the custom range (64..u8::MAX)
    pub const fn custom(alg: u8) -> Result<Self, MimiContentError> {
        if *Self::CUSTOM_RANGE.start() <= alg && alg <= *Self::CUSTOM_RANGE.end() {
            Ok(Self(alg))
        } else {
            Err(MimiContentError::CustomMessageIdHashAlgOutOfRange(alg))
        }
    }
}

impl std::fmt::Debug for MessageIdHashAlg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("MessageIdHashAlg")
            .field(&format!(
                "{} ({})",
                self.0,
                match *self {
                    Self::SHA256 => "SHA256",
                    Self::SHA256_128 => "SHA256_128",
                    Self::SHA256_120 => "SHA256_120",
                    Self::SHA256_96 => "SHA256_96",
                    Self::SHA256_64 => "SHA256_64",
                    Self::SHA256_32 => "SHA256_32",
                    Self::SHA384 => "SHA384",
                    Self::SHA512 => "SHA512",
                    Self::SHA3_224 => "SHA3_224",
                    Self::SHA3_256 => "SHA3_256",
                    Self::SHA3_384 => "SHA3_384",
                    Self::SHA3_512 => "SHA3_512",
                    _ => "CUSTOM",
                }
            ))
            .finish()
    }
}

impl TryFrom<u8> for MessageIdHashAlg {
    type Error = MimiContentError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Ok(match value {
            0x01 => Self::SHA256,
            0x02 => Self::SHA256_128,
            0x03 => Self::SHA256_120,
            0x04 => Self::SHA256_96,
            0x05 => Self::SHA256_64,
            0x06 => Self::SHA256_32,
            0x07 => Self::SHA384,
            0x08 => Self::SHA512,
            0x09 => Self::SHA3_224,
            0x0A => Self::SHA3_256,
            0x0B => Self::SHA3_384,
            0x0C => Self::SHA3_512,
            custom_range if Self::CUSTOM_RANGE.contains(&custom_range) => Self::custom(value)?,
            value => return Err(MimiContentError::UnknownMessageIdHashAlg(Some(value))),
        })
    }
}

const MESSAGE_ID_SIZE: usize = 32;

/// See https://www.ietf.org/archive/id/draft-ietf-mimi-content-04.html#name-message-id-and-accepted-tim
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(transparent)]
#[serde(transparent)]
pub struct MessageId(serde_bytes::ByteArray<MESSAGE_ID_SIZE>);

#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize)]
#[repr(transparent)]
#[serde(transparent)]
pub struct MessageIdRef<'a>(#[serde(with = "serde_bytes")] &'a [u8; MESSAGE_ID_SIZE]);

impl MimiContentAsRef for MessageId {
    type Target<'a> = MessageIdRef<'a>;
    fn as_ref(&self) -> Self::Target<'_> {
        MessageIdRef(self.0.as_ref())
    }
}

impl std::ops::Deref for MessageId {
    type Target = [u8; MESSAGE_ID_SIZE];
    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

impl std::ops::Deref for MessageIdRef<'_> {
    type Target = [u8; MESSAGE_ID_SIZE];
    fn deref(&self) -> &Self::Target {
        self.0
    }
}

impl MessageIdRef<'_> {
    /// Returns `None` if the message ID Alg is not recognized
    pub fn hash_alg(&self) -> Option<MessageIdHashAlg> {
        self.0[0].try_into().ok()
    }
}

/// Blanket impl for the requirements of Message ID digests
pub trait MessageIdDigest: digest::Digest + digest::const_oid::AssociatedOid {
    fn message_id_hash_alg_from_oid() -> Result<MessageIdHashAlg, MimiContentError> {
        use digest::const_oid::ObjectIdentifier;

        // From <https://csrc.nist.gov/projects/computer-security-objects-register/algorithm-registration#Hash>
        // section on SHA-2 / SHA-3 families
        pub const ID_SHA_256: ObjectIdentifier =
            ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
        pub const ID_SHA_384: ObjectIdentifier =
            ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.2");
        pub const ID_SHA_512: ObjectIdentifier =
            ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.3");
        const ID_SHA3_224: ObjectIdentifier =
            ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.7");
        const ID_SHA3_256: ObjectIdentifier =
            ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.8");
        const ID_SHA3_384: ObjectIdentifier =
            ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.9");
        const ID_SHA3_512: ObjectIdentifier =
            ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.10");

        Ok(match Self::OID {
            ID_SHA_256 => MessageIdHashAlg::SHA256,
            ID_SHA_384 => MessageIdHashAlg::SHA384,
            ID_SHA_512 => MessageIdHashAlg::SHA512,
            ID_SHA3_224 => MessageIdHashAlg::SHA3_224,
            ID_SHA3_256 => MessageIdHashAlg::SHA3_256,
            ID_SHA3_384 => MessageIdHashAlg::SHA3_384,
            ID_SHA3_512 => MessageIdHashAlg::SHA3_512,
            oid => {
                if let Some(last_oid_arc) =
                    oid.arcs().last().and_then(|value| value.try_into().ok())
                {
                    MessageIdHashAlg::custom(last_oid_arc)?
                } else {
                    return Err(MimiContentError::UnknownMessageIdHashAlg(None));
                }
            }
        })
    }
}
impl<T> MessageIdDigest for T where T: digest::Digest + digest::const_oid::AssociatedOid {}

impl MessageId {
    /// Construct a MessageId with a well-known algorithm. See `MessageIdAlg`'s constants
    ///
    /// This requires the Hash algorithm to implement `const_oid::AssociatedOid` and be a well-known algorithm.
    ///
    /// # Arguments
    ///
    /// * `sender_uri` - The sender's MIMI URI as a valid UTF-8 string
    /// * `room_uri` - The room's MIMI URI as a valid UTF-8 string
    /// * `mimi_content` - The MIMI-content message serialized as CBOR
    ///
    /// # Examples
    ///
    /// ```rust
    /// let mimi_content = mimi_content::MimiContent::builder()
    ///     .salt_from_outside_entropy(Default::default())
    ///     .topic_id(Default::default())
    ///     .nested_part(mimi_content::NestedPart::default())
    ///     .build();
    ///
    /// mimi_content::MessageId::construct::<sha2::Sha256>(
    ///     "mimi://example.domain/u/alice.smith".into(),
    ///     "mimi://example.domain/r/my.super.room".into(),
    ///     &mimi_content,
    /// ).unwrap();
    /// ```
    pub fn construct<H: MessageIdDigest>(
        sender_uri: TstrRef,
        room_uri: TstrRef,
        mimi_content: &MimiContent,
    ) -> Result<Self, MimiContentError> {
        let hash_alg = H::message_id_hash_alg_from_oid()?;
        Self::construct_with_custom_alg::<H>(hash_alg, sender_uri, room_uri, mimi_content)
    }

    /// Construct a MessageId with a custom algorithm (for example one that doesn't have a well-known OID)
    ///
    /// ❗ Warning: ❗
    ///
    /// ## Directly using this is discouraged, as you might do absolutely random things that will break, for example mistmatching your digest algorithm and its identifier
    ///
    /// # Arguments
    ///
    /// * `hash_alg` - A MessageID hash algorithm identifier
    ///
    /// For the other arguments, see [`Self::construct`]
    #[inline]
    pub fn construct_with_custom_alg<H: digest::Digest>(
        hash_alg: MessageIdHashAlg,
        sender_uri: TstrRef,
        room_uri: TstrRef,
        mimi_content: &MimiContent,
    ) -> Result<Self, MimiContentError> {
        Ok(Self::compute_from_parts_custom_alg::<H>(
            hash_alg,
            sender_uri,
            room_uri,
            &mimi_content.to_cbor_bytes()?,
            &mimi_content.salt,
        ))
    }

    /// Construct a MessageId arbitrary parts off a well-known hash algorithm
    ///
    /// ❗ Warning: ❗
    ///
    /// ## Same warnings as [`Self::construct_with_custom_alg`] apply, additionally, you can mismatch the mimi-content bytes and its salt
    ///
    /// # Arguments
    ///
    /// * `mimi_content_bytes` - The CBOR-serialized version of the MIMI-content message
    /// * `mimi_content_salt` - The salt of the MIMI-content message
    ///
    /// For the other arguments, see [`Self::construct_with_custom_alg`] and [`Self::construct`]
    pub fn compute_from_parts<H: MessageIdDigest>(
        sender_uri: TstrRef,
        room_uri: TstrRef,
        mimi_content_bytes: &[u8],
        mimi_content_salt: &[u8],
    ) -> Result<Self, MimiContentError> {
        let hash_alg = H::message_id_hash_alg_from_oid()?;
        Ok(Self::compute_from_parts_custom_alg::<H>(
            hash_alg,
            sender_uri,
            room_uri,
            mimi_content_bytes,
            mimi_content_salt,
        ))
    }

    #[allow(clippy::indexing_slicing)]
    /// Construct a MessageId arbitrary parts
    ///
    /// ❗ Warning: ❗
    ///
    /// ## Same warnings as [`Self::construct_with_custom_alg`] apply, additionally, you can mismatch the mimi-content bytes and its salt
    ///
    /// # Arguments
    ///
    /// * `hash_alg` - A MessageID hash algorithm identifier
    /// * `mimi_content_bytes` - The CBOR-serialized version of the MIMI-content message
    /// * `mimi_content_salt` - The salt of the MIMI-content message
    ///
    /// For the other arguments, see [`Self::construct_with_custom_alg`] and [`Self::construct`]
    pub fn compute_from_parts_custom_alg<H: digest::Digest>(
        hash_alg: MessageIdHashAlg,
        sender_uri: TstrRef,
        room_uri: TstrRef,
        mimi_content_bytes: &[u8],
        mimi_content_salt: &[u8],
    ) -> Self {
        let digest = H::new()
            .chain_update((sender_uri.len() as u16).to_be_bytes())
            .chain_update(sender_uri.as_bytes())
            .chain_update((room_uri.len() as u16).to_be_bytes())
            .chain_update(room_uri.as_bytes())
            .chain_update(mimi_content_bytes)
            .chain_update(mimi_content_salt)
            .finalize();

        let digest_read_len = std::cmp::min(MESSAGE_ID_SIZE - 1, digest.len());
        let mut message_id = [0u8; MESSAGE_ID_SIZE];
        let (message_id_hash_alg, message_id_digest) = message_id.split_at_mut(1);
        // Set HashAlg
        message_id_hash_alg[0] = hash_alg.0;
        // Write the truncated hash output
        message_id_digest[..digest_read_len].copy_from_slice(&digest[..digest_read_len]);

        Self::from_raw_unchecked(message_id)
    }

    pub fn from_raw_unchecked(raw_message_id: [u8; MESSAGE_ID_SIZE]) -> Self {
        Self(serde_bytes::ByteArray::from(raw_message_id))
    }
}

#[cfg(test)]
mod tests {
    use crate::{MimiContent, MimiContentAsRef, Tstr};

    use super::{MessageId, MessageIdDigest, MessageIdHashAlg};

    fn build_message_id<H: MessageIdDigest>(mimi_content: &MimiContent) {
        let _message_id = MessageId::construct::<H>(
            Tstr::from("mimi://u/alice.smith").as_ref(),
            Tstr::from("mimi://r/conversation").as_ref(),
            mimi_content,
        )
        .unwrap();
    }

    fn build_message_id_custom<H: digest::Digest>(
        mimi_content: &MimiContent,
        hash_alg: MessageIdHashAlg,
    ) {
        let _message_id = MessageId::construct_with_custom_alg::<H>(
            hash_alg,
            Tstr::from("mimi://u/alice.smith").as_ref(),
            Tstr::from("mimi://r/conversation").as_ref(),
            mimi_content,
        )
        .unwrap();
    }

    #[test]
    fn message_id_constructs_correctly() {
        let mimi_content = MimiContent {
            salt: [0; 16],
            replaces: None,
            topic_id: vec![].into(),
            expires: None,
            in_reply_to: None,
            extensions: Default::default(),
            nested_part: Default::default(),
        };

        build_message_id::<sha2::Sha256>(&mimi_content);
        build_message_id::<sha2::Sha384>(&mimi_content);
        build_message_id::<sha2::Sha512>(&mimi_content);
        build_message_id::<sha3::Sha3_224>(&mimi_content);
        build_message_id::<sha3::Sha3_256>(&mimi_content);
        build_message_id::<sha3::Sha3_384>(&mimi_content);
        build_message_id::<sha3::Sha3_512>(&mimi_content);

        // custom algs in the custom range
        build_message_id_custom::<sha2::Sha224>(
            &mimi_content,
            MessageIdHashAlg::custom(80).unwrap(),
        );
        build_message_id_custom::<sha2::Sha512_224>(
            &mimi_content,
            MessageIdHashAlg::custom(81).unwrap(),
        );
        build_message_id_custom::<sha2::Sha512_256>(
            &mimi_content,
            MessageIdHashAlg::custom(82).unwrap(),
        );
    }
}
