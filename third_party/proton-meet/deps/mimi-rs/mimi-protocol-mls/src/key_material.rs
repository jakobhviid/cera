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

use mls_spec::{
    credential::Credential,
    defs::{Capabilities, CiphersuiteId},
    group::RequiredCapabilities,
    key_package::KeyPackage,
    reexports::tls_codec,
};

use crate::{IdentifierUri, Protocol};

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyMaterialRequestPayload {
    pub acceptable_ciphersuites: Vec<CiphersuiteId>,
    pub required_capabilities: RequiredCapabilities,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub requester_signature_key: Vec<u8>,
    pub requester_credential: Credential,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub key_material_request_signature: Vec<u8>,
}

impl KeyMaterialRequestPayload {
    fn to_tbs(&self) -> KeyMaterialRequestPayloadTbs<'_> {
        KeyMaterialRequestPayloadTbs {
            acceptable_ciphersuites: &self.acceptable_ciphersuites,
            required_capabilities: &self.required_capabilities,
            requester_signature_key: &self.requester_signature_key,
            requester_credential: &self.requester_credential,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct KeyMaterialRequestPayloadTbs<'a> {
    pub acceptable_ciphersuites: &'a [CiphersuiteId],
    pub required_capabilities: &'a RequiredCapabilities,
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub requester_signature_key: &'a [u8],
    pub requester_credential: &'a Credential,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyMaterialRequest {
    pub protocol: Protocol,
    pub requesting_user: IdentifierUri,
    pub target_user: IdentifierUri,
    pub room_id: IdentifierUri,
    pub payload: KeyMaterialRequestPayload,
}

impl KeyMaterialRequest {
    pub fn to_tbs(&self) -> KeyMaterialRequestTbs<'_> {
        KeyMaterialRequestTbs {
            protocol: &self.protocol,
            requesting_user: &self.requesting_user,
            target_user: &self.target_user,
            room_id: &self.room_id,
            payload: self.payload.to_tbs(),
        }
    }
}

pub const KEY_MATERIAL_REQUEST_TBS_LABEL: &str = "KeyMaterialRequestTBS";
#[deprecated = "This was a typo, don't use it."]
pub const KEY_MATERIAL_REQUEST_TBA_LABEL: &str = KEY_MATERIAL_REQUEST_TBS_LABEL;

#[derive(Debug, Clone, PartialEq, Eq, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct KeyMaterialRequestTbs<'a> {
    pub protocol: &'a Protocol,
    pub requesting_user: &'a IdentifierUri,
    pub target_user: &'a IdentifierUri,
    pub room_id: &'a IdentifierUri,
    pub payload: KeyMaterialRequestPayloadTbs<'a>,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(
    feature = "serde",
    derive(serde_repr::Serialize_repr, serde_repr::Deserialize_repr)
)]
#[repr(u8)]
#[non_exhaustive]
pub enum KeyMaterialUserCode {
    Success = 0,
    PartialSuccess = 1,
    IncompatibleProtocol = 2,
    NoCompatibleMaterial = 3,
    UserUnknown = 4,
    NoConsent = 5,
    NoConsentForThisRoom = 6,
    UserDeleted = 7,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(
    feature = "serde",
    derive(serde_repr::Serialize_repr, serde_repr::Deserialize_repr)
)]
#[repr(u8)]
#[non_exhaustive]
pub enum KeyMaterialClientCode {
    Success = 0,
    KeyMaterialExhausted = 1,
    NothingCompatible = 2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
#[allow(clippy::large_enum_variant)]
pub enum ClientKeyMaterialPayload {
    Success {
        key_package: KeyPackage,
    },
    KeyMaterialExhausted,
    NothingCompatible {
        client_capabilities: Option<Capabilities>,
    },
}

impl tls_codec::Size for ClientKeyMaterialPayload {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Success { key_package } => key_package.tls_serialized_len(),
            Self::KeyMaterialExhausted => 0,
            Self::NothingCompatible {
                client_capabilities,
            } => client_capabilities.tls_serialized_len(),
        }
    }
}

impl tls_codec::Serialize for ClientKeyMaterialPayload {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        match self {
            Self::Success { key_package } => key_package.tls_serialize(writer),
            Self::KeyMaterialExhausted => Ok(0),
            Self::NothingCompatible {
                client_capabilities,
            } => client_capabilities.tls_serialize(writer),
        }
    }
}

crate::macros::ref_forward_tls_impl!(ClientKeyMaterialPayload);

impl ClientKeyMaterialPayload {
    pub fn tls_deserialize_from_status<R: std::io::Read>(
        client_status: &KeyMaterialClientCode,
        bytes: &mut R,
    ) -> Result<Self, tls_codec::Error> {
        use tls_codec::Deserialize as _;
        match client_status {
            KeyMaterialClientCode::Success => Ok(Self::Success {
                key_package: <_>::tls_deserialize(bytes)?,
            }),
            KeyMaterialClientCode::NothingCompatible => Ok(Self::NothingCompatible {
                client_capabilities: <_>::tls_deserialize(bytes)?,
            }),
            KeyMaterialClientCode::KeyMaterialExhausted => Ok(Self::KeyMaterialExhausted),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, tls_codec::TlsSize, tls_codec::TlsSerialize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ClientKeyMaterial {
    pub client_status: KeyMaterialClientCode,
    pub client_uri: IdentifierUri,
    pub payload: ClientKeyMaterialPayload,
}

impl tls_codec::Deserialize for ClientKeyMaterial {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let client_status = KeyMaterialClientCode::tls_deserialize(bytes)?;
        let client_uri = IdentifierUri::tls_deserialize(bytes)?;
        let payload = ClientKeyMaterialPayload::tls_deserialize_from_status(&client_status, bytes)?;

        Ok(Self {
            client_status,
            client_uri,
            payload,
        })
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyMaterialResponse {
    pub protocol: Protocol,
    pub user_status: KeyMaterialUserCode,
    pub user_uri: IdentifierUri,
    pub clients: Vec<ClientKeyMaterial>,
}

impl KeyMaterialResponse {
    pub fn from_user_status(user_uri: IdentifierUri, user_status: KeyMaterialUserCode) -> Self {
        Self {
            protocol: Protocol::Mls10,
            user_status,
            user_uri,
            clients: vec![],
        }
    }

    pub fn with_keypackages_for_clients(
        mut self,
        values: impl Iterator<Item = (IdentifierUri, Option<KeyPackage>)>,
    ) -> Self {
        self.clients = values
            .map(|(client_uri, maybe_key_package)| ClientKeyMaterial {
                client_status: if maybe_key_package.is_some() {
                    KeyMaterialClientCode::Success
                } else {
                    KeyMaterialClientCode::KeyMaterialExhausted
                },
                client_uri,
                payload: maybe_key_package.map_or(
                    ClientKeyMaterialPayload::KeyMaterialExhausted,
                    |key_package| ClientKeyMaterialPayload::Success { key_package },
                ),
            })
            .collect();

        self
    }
}
