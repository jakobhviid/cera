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
    defs::{CiphersuiteId, WireFormat},
    drafts::ratchet_tree_options::RatchetTreeOption,
    messages::{ContentType, MlsMessage},
    reexports::tls_codec,
};

use crate::{IdentifierUri, IdentifierUriRef, Protocol};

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
pub enum SubmitMessageRequest {
    #[tls_codec(discriminant = "Protocol::Mls10")]
    Mls10 {
        app_message: MlsMessage,
        sending_uri: IdentifierUri,
    },
}

#[derive(Debug, Clone, tls_codec::TlsSerialize, tls_codec::TlsDeserialize, tls_codec::TlsSize)]
#[cfg_attr(
    feature = "serde",
    derive(serde_repr::Serialize_repr, serde_repr::Deserialize_repr)
)]
#[repr(u8)]
#[non_exhaustive]
pub enum SubmitResponseCode {
    Accepted = 0,
    NotAllowed = 1,
    EpochTooOld = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ServerFrankingContext<'a> {
    pub sender_uri: IdentifierUriRef<'a>,
    pub room_uri: IdentifierUriRef<'a>,
    pub accepted_timestamp: &'a u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct FrankingIntegrityTbs<'a> {
    pub server_frank: &'a [u8; 32],
    pub franking_signature_ciphersuite: &'a CiphersuiteId,
    pub context: ServerFrankingContext<'a>,
}

impl FrankingIntegrityTbs<'_> {
    pub const SIGNATURE_LABEL: &'static str = "FrankingIntegrityTBS";
}

pub const FRANKING_INTEGRITY_TBS_SIGNATURE_LABEL: &str =
    const_format::concatcp!("MLS 1.0", FrankingIntegrityTbs::SIGNATURE_LABEL);

impl tls_codec::Size for FrankingIntegrityTbs<'_> {
    fn tls_serialized_len(&self) -> usize {
        self.server_frank.tls_serialized_len()
            + self.franking_signature_ciphersuite.tls_serialized_len()
            + self.context.tls_serialized_len()
    }
}

impl tls_codec::Serialize for FrankingIntegrityTbs<'_> {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        Ok(self.server_frank.tls_serialize(writer)?
            + self.franking_signature_ciphersuite.tls_serialize(writer)?
            + self.context.tls_serialize(writer)?)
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
pub struct Frank {
    pub server_frank: [u8; 32],
    pub franking_signature_ciphersuite: CiphersuiteId,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub franking_integrity_signature: Vec<u8>,
}

impl Frank {
    pub fn to_tbs_with_context<'a>(
        &'a self,
        context: ServerFrankingContext<'a>,
    ) -> FrankingIntegrityTbs<'a> {
        FrankingIntegrityTbs {
            server_frank: &self.server_frank,
            franking_signature_ciphersuite: &self.franking_signature_ciphersuite,
            context,
        }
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
#[repr(u8)]
#[non_exhaustive]
pub enum SubmitMessageResponseMls10 {
    #[tls_codec(discriminant = "SubmitResponseCode::Accepted")]
    Accepted {
        accepted_timestamp: u64,
        server_frank: Option<Frank>,
    },
    #[tls_codec(discriminant = "SubmitResponseCode::NotAllowed")]
    NotAllowed,
    #[tls_codec(discriminant = "SubmitResponseCode::EpochTooOld")]
    EpochTooOld { current_epoch: u64 },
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
pub enum SubmitMessageResponse {
    #[tls_codec(discriminant = "Protocol::Mls10")]
    Mls10(SubmitMessageResponseMls10),
}

impl SubmitMessageResponse {
    pub fn accepted_at(accepted_timestamp: u64) -> Self {
        Self::Mls10(SubmitMessageResponseMls10::Accepted {
            accepted_timestamp,
            server_frank: None,
        })
    }

    pub fn with_server_frank(mut self, frank: Frank) -> Self {
        if let Self::Mls10(SubmitMessageResponseMls10::Accepted { server_frank, .. }) = &mut self {
            server_frank.replace(frank);
        }
        self
    }

    pub fn not_allowed() -> Self {
        Self::Mls10(SubmitMessageResponseMls10::NotAllowed)
    }

    pub fn epoch_too_old(current_epoch: u64) -> Self {
        Self::Mls10(SubmitMessageResponseMls10::EpochTooOld { current_epoch })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FanoutMessagePayloadMls10Contents {
    Application {
        frank: Option<Frank>,
    },
    Welcome {
        ratchet_tree_option: RatchetTreeOption,
    },
    Proposal {
        more_proposals: Vec<MlsMessage>,
    },
    Commit {
        external_proposals: Vec<MlsMessage>,
    },
    #[default]
    None,
}

impl tls_codec::Size for FanoutMessagePayloadMls10Contents {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Application { frank } => frank.tls_serialized_len(),
            Self::Welcome {
                ratchet_tree_option,
            } => ratchet_tree_option.tls_serialized_len(),
            Self::Proposal { more_proposals } => more_proposals.tls_serialized_len(),
            Self::Commit { external_proposals } => external_proposals.tls_serialized_len(),
            Self::None => 0,
        }
    }
}

impl tls_codec::Serialize for FanoutMessagePayloadMls10Contents {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        match self {
            Self::Application { frank } => frank.tls_serialize(writer),
            Self::Welcome {
                ratchet_tree_option,
            } => ratchet_tree_option.tls_serialize(writer),
            Self::Proposal { more_proposals } => more_proposals.tls_serialize(writer),
            Self::Commit { external_proposals } => external_proposals.tls_serialize(writer),
            Self::None => Ok(0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FanoutMessagePayloadMls10 {
    pub message: MlsMessage,
    pub additional_contents: FanoutMessagePayloadMls10Contents,
}

impl tls_codec::Size for FanoutMessagePayloadMls10 {
    fn tls_serialized_len(&self) -> usize {
        self.message.tls_serialized_len() + self.additional_contents.tls_serialized_len()
    }
}

impl tls_codec::Serialize for FanoutMessagePayloadMls10 {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        let mut written = self.message.tls_serialize(writer)?;
        let ct = self.message.content.content_type();
        let message_wire_format: WireFormat = (&self.message.content).into();

        fn check_wf_for_handshake(wf: &WireFormat) -> bool {
            matches!(
                **wf,
                WireFormat::MLS_PUBLIC_MESSAGE | WireFormat::MLS_SEMIPRIVATE_MESSAGE
            )
        }

        match &self.additional_contents {
            FanoutMessagePayloadMls10Contents::Application { frank } => {
                if !ct
                    .map(|ct| ct == ContentType::Application)
                    .unwrap_or_default()
                {
                    return Err(tls_codec::Error::EncodingError(
                        "Content type isn't Application but contents are targeting Application"
                            .into(),
                    ));
                }

                if !matches!(*message_wire_format, WireFormat::MLS_PRIVATE_MESSAGE) {
                    return Err(tls_codec::Error::EncodingError(
                        "The ApplicationMessage isn't wrapped in a PrivateMessage, this violates the MLS spec".into(),
                    ));
                }

                written += frank.tls_serialize(writer)?;
            }
            FanoutMessagePayloadMls10Contents::Welcome {
                ratchet_tree_option,
            } => {
                if *message_wire_format != WireFormat::MLS_WELCOME {
                    return Err(tls_codec::Error::EncodingError(
                        "WireFormat isn't Welcome but contents are targeting Welcome".into(),
                    ));
                }

                written += ratchet_tree_option.tls_serialize(writer)?;
            }
            FanoutMessagePayloadMls10Contents::Proposal { more_proposals } => {
                if !ct.map(|ct| ct == ContentType::Proposal).unwrap_or_default() {
                    return Err(tls_codec::Error::EncodingError(
                        "Content type isn't Proposal but contents are targeting Proposal".into(),
                    ));
                }

                if !check_wf_for_handshake(&message_wire_format) {
                    return Err(tls_codec::Error::EncodingError(
                        "WireFormat isn't any of PublicMessage or SemiPrivateMessage".into(),
                    ));
                }

                written += more_proposals.tls_serialize(writer)?;
            }
            FanoutMessagePayloadMls10Contents::Commit { external_proposals } => {
                if !ct.map(|ct| ct == ContentType::Commit).unwrap_or_default() {
                    return Err(tls_codec::Error::EncodingError(
                        "Content type isn't Commit but contents are targeting Commit".into(),
                    ));
                }

                if !check_wf_for_handshake(&message_wire_format) {
                    return Err(tls_codec::Error::EncodingError(
                        "WireFormat isn't any of PublicMessage or SemiPrivateMessage".into(),
                    ));
                }

                written += external_proposals.tls_serialize(writer)?;
            }
            FanoutMessagePayloadMls10Contents::None => {}
        }

        Ok(written)
    }
}

crate::macros::ref_forward_tls_impl!(FanoutMessagePayloadMls10);

impl tls_codec::Deserialize for FanoutMessagePayloadMls10 {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let message = MlsMessage::tls_deserialize(bytes)?;
        let message_wire_format: WireFormat = (&message.content).into();

        let additional_contents = if *message_wire_format == WireFormat::MLS_WELCOME {
            FanoutMessagePayloadMls10Contents::Welcome {
                ratchet_tree_option: <_>::tls_deserialize(bytes)?,
            }
        } else if let Some(ct) = message.content.content_type() {
            match ct {
                ContentType::Application => FanoutMessagePayloadMls10Contents::Application {
                    frank: <_>::tls_deserialize(bytes)?,
                },
                ContentType::Proposal => FanoutMessagePayloadMls10Contents::Proposal {
                    more_proposals: <_>::tls_deserialize(bytes)?,
                },
                ContentType::Commit => FanoutMessagePayloadMls10Contents::Commit {
                    external_proposals: {
                        #[cfg(feature = "fanout-draft-03-compat")]
                        let ext_props = <_>::tls_deserialize(bytes).unwrap_or_default();
                        #[cfg(not(feature = "fanout-draft-03-compat"))]
                        let ext_props = <_>::tls_deserialize(bytes)?;

                        ext_props
                    },
                },
                _ => FanoutMessagePayloadMls10Contents::None,
            }
        } else {
            FanoutMessagePayloadMls10Contents::None
        };

        Ok(Self {
            message,
            additional_contents,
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
#[repr(u8)]
#[non_exhaustive]
pub enum FanoutMessagePayload {
    #[tls_codec(discriminant = "Protocol::Mls10")]
    Mls10(FanoutMessagePayloadMls10),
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
pub struct FanoutMessage {
    pub timestamp: u64,
    pub payload: FanoutMessagePayload,
}

impl FanoutMessage {
    pub fn from_message_at(message: MlsMessage, timestamp: u64) -> Self {
        Self {
            timestamp,
            payload: FanoutMessagePayload::Mls10(FanoutMessagePayloadMls10 {
                message,
                additional_contents: Default::default(),
            }),
        }
    }

    pub fn with_ratchet_tree_option(mut self, ratchet_tree_option: RatchetTreeOption) -> Self {
        let FanoutMessagePayload::Mls10(payload) = &mut self.payload;
        payload.additional_contents = FanoutMessagePayloadMls10Contents::Welcome {
            ratchet_tree_option,
        };
        self
    }

    pub fn group_id(&self) -> Option<&[u8]> {
        let FanoutMessagePayload::Mls10(FanoutMessagePayloadMls10 { message, .. }) = &self.payload;
        Some(match &message.content {
            mls_spec::messages::MlsMessageContent::MlsPublicMessage(public_message) => {
                &public_message.content.group_id
            }
            mls_spec::messages::MlsMessageContent::MlsPrivateMessage(private_message) => {
                &private_message.group_id
            }
            mls_spec::messages::MlsMessageContent::MlsSemiPrivateMessage(sp_message) => {
                &sp_message.group_id
            }
            mls_spec::messages::MlsMessageContent::GroupInfo(group_info) => {
                group_info.group_context.group_id()
            }
            _ => return None,
        })
    }
}
