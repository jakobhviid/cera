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

use crate::tls_codec;
use mls_spec::{
    defs::WireFormat,
    drafts::mls_extensions::{content_advertisement::MediaType, safe_application::ComponentId},
    messages::ContentType,
};

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-6.1-2
pub struct ExtendedCapabilities {
    pub versions: Vec<mls_spec::defs::ProtocolVersion>,
    pub cipher_suites: Vec<mls_spec::defs::CiphersuiteId>,
    pub extensions: Vec<mls_spec::defs::ExtensionType>,
    pub proposals: Vec<mls_spec::defs::ProposalType>,
    pub credentials: Vec<mls_spec::defs::CredentialType>,
    pub wire_formats: Vec<mls_spec::defs::WireFormat>,
    pub component_ids: Vec<ComponentId>,
    pub safe_aad_types: Vec<ComponentId>,
    pub media_types: Vec<MediaType>,
    pub content_types: Vec<ContentType>,
}

#[repr(u8)]
#[fwd_comp::fwd]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-6.1-2
pub enum PendingProposalStrategy {
    Unspecified = 0x00,
    ImmediateCommit = 0x01,
    RandomDelay = 0x02,
    PreferenceWheel = 0x03,
    DesignatedCommitter = 0x04,
    TreeProximity = 0x05,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-6.1-2
pub struct PendingProposalPolicy {
    pub pending_proposal_strategy: PendingProposalStrategy,
    pub minimum_delay_ms: u64,
    pub maximum_delay_ms: u64,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-6.1-2
pub struct MinDefaultMaxTime {
    pub minimum_time: u64,
    pub default_time: u64,
    pub maximum_time: u64,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-6.1-2
pub struct AppMessagePolicy {
    pub epoch_tolerance: u8,
    pub pad_to_size: u16,
    pub max_generations_skipahead: u32,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-6.1-2
pub struct OperationalParameters {
    pub mandatory_capabilities: ExtendedCapabilities,
    pub default_capabilities: ExtendedCapabilities,
    pub forbidden_capabilities: ExtendedCapabilities,
    pub handshake_formats: Vec<WireFormat>,
    #[tls_codec(with = "crate::spec::bool")]
    pub external_proposal_allowed: bool,
    #[tls_codec(with = "crate::spec::bool")]
    pub external_commit_allowed: bool,
    pub pending_proposal_policy: PendingProposalPolicy,
    pub leaf_node_update_time: MinDefaultMaxTime,
    pub app_message_policy: AppMessagePolicy,
    pub max_kp_lifetime: u64,
    pub max_credential_lifetime: u64,
    pub resumption_psk_lifetime: u64,
    pub sender_nonce_keypair_lifetime: MinDefaultMaxTime,
    pub max_keypairs: u32,
    pub buffer_incoming_message_time: MinDefaultMaxTime,
    pub max_buffered_messages: u32,
}
