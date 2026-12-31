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
    drafts::ratchet_tree_options::{PartialGroupInfo, RatchetTreeOption},
    group::{ProposalRef, group_info::GroupInfo, welcome::Welcome},
    messages::{ContentType, MlsMessage},
    reexports::tls_codec,
};
use tls_codec::Deserialize;

use crate::Protocol;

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
pub enum GroupInfoRepresentation {
    Full = 1,
    Partial = 2,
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
pub enum GroupInfoOption {
    #[tls_codec(discriminant = "GroupInfoRepresentation::Full")]
    Full { group_info: GroupInfo },
    #[tls_codec(discriminant = "GroupInfoRepresentation::Partial")]
    Partial {
        partial_group_info: PartialGroupInfo,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
#[allow(clippy::large_enum_variant)]
pub enum HandshakeBundleContentsMls10 {
    Commit {
        welcome: Option<Welcome>,
        group_info_option: GroupInfoOption,
        ratchet_tree_option: RatchetTreeOption,
    },
    Proposal {
        more_proposals: Vec<MlsMessage>,
    },
}

impl tls_codec::Size for HandshakeBundleContentsMls10 {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Commit {
                welcome,
                group_info_option,
                ratchet_tree_option,
            } => {
                welcome.tls_serialized_len()
                    + group_info_option.tls_serialized_len()
                    + ratchet_tree_option.tls_serialized_len()
            }
            Self::Proposal { more_proposals } => more_proposals.tls_serialized_len(),
        }
    }
}

impl tls_codec::Serialize for HandshakeBundleContentsMls10 {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        match self {
            Self::Commit {
                welcome,
                group_info_option,
                ratchet_tree_option,
            } => {
                let mut written = welcome.tls_serialize(writer)?;
                written += group_info_option.tls_serialize(writer)?;
                written += ratchet_tree_option.tls_serialize(writer)?;
                Ok(written)
            }
            Self::Proposal { more_proposals } => more_proposals.tls_serialize(writer),
        }
    }
}

crate::macros::ref_forward_tls_impl!(HandshakeBundleContentsMls10);

impl HandshakeBundleContentsMls10 {
    pub fn tls_deserialize_from_content_type<R: std::io::Read>(
        content_type: &ContentType,
        bytes: &mut R,
    ) -> Result<Self, tls_codec::Error> {
        use tls_codec::Deserialize as _;
        Ok(match content_type {
            ContentType::Application => {
                return Err(tls_codec::Error::DecodingError(
                    "UpdateRequest cannot contain an ApplicationMessage".to_string(),
                ));
            }
            ContentType::Commit => {
                let welcome = Option::<Welcome>::tls_deserialize(bytes)?;
                let group_info_option = GroupInfoOption::tls_deserialize(bytes)?;
                let ratchet_tree_option = RatchetTreeOption::tls_deserialize(bytes)?;
                Self::Commit {
                    welcome,
                    group_info_option,
                    ratchet_tree_option,
                }
            }
            ContentType::Proposal => Self::Proposal {
                more_proposals: <_>::tls_deserialize(bytes)?,
            },
            ct => {
                return Err(tls_codec::Error::DecodingError(format!(
                    "Cannot deserialize HandshakeBundle with ContentType {ct}"
                )));
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HandshakeBundleMls10 {
    pub proposal_or_commit: MlsMessage,
    pub update_contents: HandshakeBundleContentsMls10,
}

impl tls_codec::Size for HandshakeBundleMls10 {
    fn tls_serialized_len(&self) -> usize {
        let mut size = self.proposal_or_commit.tls_serialized_len();
        if matches!(
            self.proposal_or_commit.content.content_type(),
            Some(ContentType::Commit | ContentType::Proposal)
        ) {
            size += self.update_contents.tls_serialized_len();
        }
        size
    }
}

impl tls_codec::Serialize for HandshakeBundleMls10 {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        let mut written = self.proposal_or_commit.tls_serialize(writer)?;
        if matches!(
            self.proposal_or_commit.content.content_type(),
            Some(ContentType::Commit | ContentType::Proposal)
        ) {
            written += self.update_contents.tls_serialize(writer)?;
        }
        Ok(written)
    }
}

crate::macros::ref_forward_tls_impl!(HandshakeBundleMls10);

impl tls_codec::Deserialize for HandshakeBundleMls10 {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let proposal_or_commit = MlsMessage::tls_deserialize(bytes)?;
        let Some(content_type) = proposal_or_commit.content.content_type() else {
            return Err(tls_codec::Error::DecodingError(
                "The MLS message doesn't have a ContentType, it is not a handshake bundle".into(),
            ));
        };

        let update_contents =
            HandshakeBundleContentsMls10::tls_deserialize_from_content_type(&content_type, bytes)?;

        Ok(Self {
            proposal_or_commit,
            update_contents,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum UpdateRequest {
    Mls10 { bundle: HandshakeBundleMls10 },
}

impl tls_codec::Size for UpdateRequest {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Mls10 { bundle } => bundle.tls_serialized_len(),
        }
    }
}

impl tls_codec::Serialize for UpdateRequest {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        match self {
            Self::Mls10 { bundle } => bundle.tls_serialize(writer),
        }
    }
}

crate::macros::ref_forward_tls_impl!(UpdateRequest);

impl tls_codec::Deserialize for UpdateRequest {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let bundle = HandshakeBundleMls10::tls_deserialize(bytes)?;
        Ok(Self::Mls10 { bundle })
    }
}

impl UpdateRequest {
    pub fn tls_deserialize_from_protocol<R: std::io::Read>(
        protocol: Protocol,
        bytes: &mut R,
    ) -> Result<Self, tls_codec::Error> {
        Ok(match protocol {
            Protocol::Mls10 => Self::Mls10 {
                bundle: HandshakeBundleMls10::tls_deserialize(bytes)?,
            },
        })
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
pub enum UpdateResponseCode {
    Success = 0,
    WrongEpoch = 1,
    NotAllowed = 2,
    InvalidProposal = 3,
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
pub enum UpdateRoomResponseDetails {
    #[tls_codec(discriminant = "UpdateResponseCode::Success")]
    Success { accepted_timestamp: u64 },
    #[tls_codec(discriminant = "UpdateResponseCode::WrongEpoch")]
    WrongEpoch { current_epoch: u64 },
    #[tls_codec(discriminant = "UpdateResponseCode::InvalidProposal")]
    InvalidProposal { invalid_proposals: Vec<ProposalRef> },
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
pub struct UpdateRoomResponse {
    pub response_code: UpdateResponseCode,
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub error_description: String,
    pub details: UpdateRoomResponseDetails,
}

impl UpdateRoomResponse {
    pub fn success(accepted_timestamp: u64, error_description: Option<String>) -> Self {
        Self {
            response_code: UpdateResponseCode::Success,
            details: UpdateRoomResponseDetails::Success { accepted_timestamp },
            error_description: error_description.unwrap_or_default(),
        }
    }

    pub fn wrong_epoch(current_epoch: u64, error_description: Option<String>) -> Self {
        Self {
            response_code: UpdateResponseCode::WrongEpoch,
            details: UpdateRoomResponseDetails::WrongEpoch { current_epoch },
            error_description: error_description.unwrap_or_default(),
        }
    }

    pub fn invalid_proposal(
        invalid_proposals: Vec<ProposalRef>,
        error_description: Option<String>,
    ) -> Self {
        Self {
            response_code: UpdateResponseCode::InvalidProposal,
            details: UpdateRoomResponseDetails::InvalidProposal { invalid_proposals },
            error_description: error_description.unwrap_or_default(),
        }
    }
}
