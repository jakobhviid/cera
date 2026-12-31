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
    credential::Credential, drafts::mls_extensions::safe_application, reexports::tls_codec,
};

// TODO: Once available, use the official IANA component ID and deprecate
// this one
pub const FRANK_AAD_COMPONENT_ID: safe_application::ComponentId = 0x0020;
// TODO: Once available, use the official IANA component ID and deprecate
// this one
pub const FRANKING_AGENT_COMPONENT_ID: safe_application::ComponentId = 0x0021;

#[derive(
    Debug,
    Copy,
    Clone,
    Eq,
    PartialEq,
    Hash,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FrankAad {
    pub franking_tag: [u8; 32],
}

impl From<[u8; 32]> for FrankAad {
    fn from(value: [u8; 32]) -> Self {
        Self {
            franking_tag: value,
        }
    }
}

impl FrankAad {
    #[inline]
    pub fn into_inner(self) -> [u8; 32] {
        self.franking_tag
    }

    #[inline]
    pub fn to_vec(self) -> Vec<u8> {
        self.franking_tag.to_vec()
    }
}

impl safe_application::Component for FrankAad {
    fn component_id() -> safe_application::ComponentId {
        FRANK_AAD_COMPONENT_ID
    }
}

#[derive(
    Debug,
    Clone,
    Eq,
    PartialEq,
    Hash,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FrankingAgentData {
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub franking_signature_key: Vec<u8>,
    pub credential: Credential,
}

impl safe_application::Component for FrankingAgentData {
    fn component_id() -> safe_application::ComponentId {
        FRANKING_AGENT_COMPONENT_ID
    }
}

#[derive(
    Debug,
    Clone,
    Eq,
    PartialEq,
    Hash,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(transparent)]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct FrankingAgentUpdate(pub FrankingAgentData);

impl safe_application::Component for FrankingAgentUpdate {
    fn component_id() -> safe_application::ComponentId {
        FrankingAgentData::component_id()
    }
}
