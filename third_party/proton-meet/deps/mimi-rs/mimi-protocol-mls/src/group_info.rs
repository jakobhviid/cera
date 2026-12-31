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
    crypto::HpkeCiphertext,
    defs::CiphersuiteId,
    drafts::ratchet_tree_options::RatchetTreeOption,
    group::{ExternalSender, group_info::GroupInfo},
    reexports::tls_codec,
};
use tls_codec::{Deserialize as _, Serialize as _, Size};

use crate::Protocol;

pub const GROUP_INFO_REQUEST_SIGNATURE_LABEL: &str = "MLS 1.0 GroupInfoRequestTBS";

#[derive(Debug, Clone, Copy, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct GroupInfoRequestPayloadTbs<'a> {
    cipher_suite: &'a CiphersuiteId,
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    requesting_signature_key: &'a [u8],
    requesting_credential: &'a Credential,
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    group_info_public_key: &'a [u8],
    #[tls_codec(with = "mls_spec::tlspl::optbytes")]
    joining_code: Option<&'a [u8]>,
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
pub struct GroupInfoRequestPayload {
    pub cipher_suite: CiphersuiteId,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub requesting_signature_key: Vec<u8>,
    pub requesting_credential: Credential,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub group_info_public_key: Vec<u8>,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::optbytes")]
    pub joining_code: Option<Vec<u8>>,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub signature: Vec<u8>,
}

#[derive(Debug, Clone, Copy, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[repr(u8)]
#[non_exhaustive]
pub enum GroupInfoRequestTbs<'a> {
    #[tls_codec(discriminant = "Protocol::Mls10")]
    Mls10(GroupInfoRequestPayloadTbs<'a>),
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
#[repr(u8)]
#[non_exhaustive]
pub enum GroupInfoRequest {
    #[tls_codec(discriminant = "Protocol::Mls10")]
    Mls10(GroupInfoRequestPayload),
}

impl GroupInfoRequest {
    pub fn to_tbs(&self) -> GroupInfoRequestTbs<'_> {
        match self {
            Self::Mls10(GroupInfoRequestPayload {
                cipher_suite,
                requesting_signature_key,
                requesting_credential,
                group_info_public_key,
                joining_code,
                ..
            }) => GroupInfoRequestTbs::Mls10(GroupInfoRequestPayloadTbs {
                cipher_suite,
                requesting_signature_key,
                requesting_credential,
                group_info_public_key,
                joining_code: joining_code.as_deref(),
            }),
        }
    }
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
pub enum GroupInfoCode {
    Success = 1,
    NotAuthorized = 2,
    NoSuchRoom = 3,
}

pub const GROUP_INFO_RATCHET_TREE_TBE_ENCRYPTION_LABEL: &str =
    "MLS 1.0 GroupInfo and ratchet_tree encryption";

#[derive(Debug, Clone, Copy, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct GroupInfoRatchetTreeTbeRef<'a> {
    pub group_info: &'a GroupInfo,
    pub ratchet_tree_option: &'a RatchetTreeOption,
}

#[derive(Debug, Clone, tls_codec::TlsSerialize, tls_codec::TlsDeserialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GroupInfoRatchetTreeTbe {
    pub group_info: GroupInfo,
    pub ratchet_tree_option: RatchetTreeOption,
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
pub struct GroupInfoResponsePayloadMls10Data {
    pub cipher_suite: CiphersuiteId,
    pub hub_sender: ExternalSender,
    pub encrypted_groupinfo_and_tree: HpkeCiphertext,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub signature: Vec<u8>,
}

impl GroupInfoResponsePayloadMls10Data {
    fn to_tbs(&self) -> GroupInfoResponsePayloadMls10DataTbs<'_> {
        GroupInfoResponsePayloadMls10DataTbs {
            cipher_suite: &self.cipher_suite,
            hub_sender: &self.hub_sender,
            encrypted_groupinfo_and_tree: &self.encrypted_groupinfo_and_tree,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct GroupInfoResponsePayloadMls10DataTbs<'a> {
    pub cipher_suite: &'a CiphersuiteId,
    pub hub_sender: &'a ExternalSender,
    pub encrypted_groupinfo_and_tree: &'a HpkeCiphertext,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
#[non_exhaustive]
pub enum GroupInfoResponsePayloadData {
    Mls10(GroupInfoResponsePayloadMls10Data),
}

impl GroupInfoResponsePayloadData {
    fn tls_serialized_len_with_protocol(&self, version: &Protocol) -> usize {
        match (version, self) {
            (Protocol::Mls10, Self::Mls10(payload)) => payload.tls_serialized_len(),
            #[allow(unreachable_patterns)]
            _ => 0,
        }
    }

    fn tls_serialize_with_protocol<W: std::io::Write>(
        &self,
        version: &Protocol,
        writer: &mut W,
    ) -> Result<usize, tls_codec::Error> {
        Ok(match (version, self) {
            (Protocol::Mls10, Self::Mls10(payload)) => payload.tls_serialize(writer)?,
            #[allow(unreachable_patterns)]
            _ => {
                return Err(tls_codec::Error::EncodingError(
                    "There's no compatible payload".into(),
                ));
            }
        })
    }

    fn tls_deserialize_with_protocol<R: std::io::Read>(
        version: &Protocol,
        bytes: &mut R,
    ) -> Result<Self, tls_codec::Error> {
        Ok(match version {
            Protocol::Mls10 => {
                Self::Mls10(GroupInfoResponsePayloadMls10Data::tls_deserialize(bytes)?)
            }
            #[allow(unreachable_patterns)]
            _ => return Err(tls_codec::Error::DecodingError("No such protocol".into())),
        })
    }

    fn to_tbs(&self) -> GroupInfoResponsePayloadDataTbs<'_> {
        match self {
            Self::Mls10(group_info_response_payload_mls10_data) => {
                GroupInfoResponsePayloadDataTbs::Mls10(
                    group_info_response_payload_mls10_data.to_tbs(),
                )
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[repr(u8)]
pub enum GroupInfoResponsePayloadDataTbs<'a> {
    Mls10(GroupInfoResponsePayloadMls10DataTbs<'a>),
}

impl GroupInfoResponsePayloadDataTbs<'_> {
    fn tls_serialized_len_with_protocol(&self, version: &Protocol) -> usize {
        match (version, self) {
            (Protocol::Mls10, Self::Mls10(payload_tbs)) => payload_tbs.tls_serialized_len(),
            #[allow(unreachable_patterns)]
            _ => 0,
        }
    }

    fn tls_serialize_with_protocol<W: std::io::Write>(
        &self,
        version: &Protocol,
        writer: &mut W,
    ) -> Result<usize, tls_codec::Error> {
        Ok(match (version, self) {
            (Protocol::Mls10, Self::Mls10(payload_tbs)) => payload_tbs.tls_serialize(writer)?,
            #[allow(unreachable_patterns)]
            _ => {
                return Err(tls_codec::Error::EncodingError(
                    "There's no compatible payload".into(),
                ));
            }
        })
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
#[non_exhaustive]
pub enum GroupInfoResponseStatus {
    Success(GroupInfoResponsePayloadData),
    NotAuthorized,
    NoSuchRoom,
}

impl GroupInfoResponseStatus {
    pub fn code(&self) -> GroupInfoCode {
        match self {
            Self::Success { .. } => GroupInfoCode::Success,
            Self::NotAuthorized => GroupInfoCode::NotAuthorized,
            Self::NoSuchRoom => GroupInfoCode::NoSuchRoom,
        }
    }

    pub fn success_payload(&self) -> Option<&GroupInfoResponsePayloadData> {
        match self {
            Self::Success(group_info_response_payload_data) => {
                Some(group_info_response_payload_data)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct GroupInfoResponseTbs<'a> {
    pub version: &'a Protocol,
    pub room_id: &'a [u8],
    pub status: GroupInfoCode,
    pub payload: GroupInfoResponsePayloadDataTbs<'a>,
}

impl tls_codec::Size for GroupInfoResponseTbs<'_> {
    fn tls_serialized_len(&self) -> usize {
        self.version.tls_serialized_len()
            + mls_spec::tlspl::bytes::tls_serialized_len(self.room_id)
            + self.status.tls_serialized_len()
            + self.payload.tls_serialized_len_with_protocol(self.version)
    }
}

impl tls_codec::Serialize for GroupInfoResponseTbs<'_> {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        let mut written = self.version.tls_serialize(writer)?;
        written += mls_spec::tlspl::bytes::tls_serialize(self.room_id, writer)?;
        written += self.status.tls_serialize(writer)?;
        written += self
            .payload
            .tls_serialize_with_protocol(self.version, writer)?;
        Ok(written)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GroupInfoResponse {
    pub version: Protocol,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    pub room_id: Vec<u8>,
    pub status: GroupInfoResponseStatus,
}

impl tls_codec::Size for GroupInfoResponse {
    fn tls_serialized_len(&self) -> usize {
        self.version.tls_serialized_len()
            + mls_spec::tlspl::bytes::tls_serialized_len(&self.room_id)
            + self.status.code().tls_serialized_len()
            + self
                .status
                .success_payload()
                .map(|p| p.tls_serialized_len_with_protocol(&self.version))
                .unwrap_or_default()
    }
}

impl tls_codec::Serialize for GroupInfoResponse {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        let mut written = self.version.tls_serialize(writer)?;
        written += mls_spec::tlspl::bytes::tls_serialize(&self.room_id, writer)?;
        written += self.status.code().tls_serialize(writer)?;
        if let Some(payload) = self.status.success_payload() {
            written += payload.tls_serialize_with_protocol(&self.version, writer)?;
        }
        Ok(written)
    }
}

impl tls_codec::Deserialize for GroupInfoResponse {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let version = Protocol::tls_deserialize(bytes)?;
        let room_id = mls_spec::tlspl::bytes::tls_deserialize(bytes)?;
        let status_code = GroupInfoCode::tls_deserialize(bytes)?;
        let status = match status_code {
            GroupInfoCode::Success => GroupInfoResponseStatus::Success(
                GroupInfoResponsePayloadData::tls_deserialize_with_protocol(&version, bytes)?,
            ),
            GroupInfoCode::NotAuthorized => GroupInfoResponseStatus::NotAuthorized,
            GroupInfoCode::NoSuchRoom => GroupInfoResponseStatus::NoSuchRoom,
        };
        Ok(Self {
            version,
            room_id,
            status,
        })
    }
}

impl GroupInfoResponse {
    pub fn to_tbs(&self) -> Option<GroupInfoResponseTbs<'_>> {
        let payload = self.status.success_payload()?.to_tbs();
        Some(GroupInfoResponseTbs {
            version: &self.version,
            room_id: &self.room_id,
            status: self.status.code(),
            payload,
        })
    }
}
