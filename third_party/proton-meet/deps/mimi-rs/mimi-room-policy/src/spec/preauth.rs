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
use mls_spec::{self, defs::CredentialType, drafts::mls_extensions::safe_application};
use std::fmt::Formatter;

use super::rbac::Role;

pub const PREAUTH_COMPONENT_ID: safe_application::ComponentId = 0x0026;

#[derive(
    Clone, Eq, PartialEq, tls_codec::TlsSerialize, tls_codec::TlsDeserialize, tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ClaimId {
    /// MLS Credential Type of the "claim"
    pub credential_type: CredentialType,
    /// the binary representation of an X.509 OID, a JWT claim name string,
    ///   or the CBOR representation of a CWT claim (an int or tstr)
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub id: Vec<u8>,
}

impl std::fmt::Debug for ClaimId {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClaimId")
            .field("credential_type", &self.credential_type)
            .field("id", &hex::encode(&self.id))
            .finish()
    }
}

#[derive(
    Clone, Eq, PartialEq, tls_codec::TlsSerialize, tls_codec::TlsDeserialize, tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Claim {
    pub claim_id: ClaimId,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub claim_value: Vec<u8>,
}

impl std::fmt::Debug for Claim {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Claim")
            .field("id", &self.claim_id)
            .field("value", &hex::encode(&self.claim_value))
            .finish()
    }
}

#[derive(
    Debug,
    Clone,
    Eq,
    PartialEq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PreAuthRoleEntry {
    /// when all claims in the claimset are satisfied, claimset is satisfied
    pub claimset: Vec<Claim>,
    pub target_role: Role,
}

#[derive(
    Debug,
    Clone,
    Default,
    Eq,
    PartialEq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PreAuthData {
    pub preauthorized_entries: Vec<PreAuthRoleEntry>,
}

impl safe_application::Component for PreAuthData {
    fn component_id() -> safe_application::ComponentId {
        PREAUTH_COMPONENT_ID
    }
}

impl PreAuthData {
    pub fn referenced_roles(&self) -> impl Iterator<Item = &Role> + use<'_> {
        self.preauthorized_entries
            .iter()
            .map(|entry| &entry.target_role)
    }
}

pub type PreAuthUpdate = PreAuthData;
