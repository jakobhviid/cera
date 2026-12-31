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

use crate::{
    MimiPolicyResult,
    spec::preauth::{Claim, ClaimId, PreAuthData, PreAuthRoleEntry},
};
use mimi_common::UserIdentifier;
use mls_spec::{
    defs::CredentialType, group::proposals::GroupContextExtensionsProposal,
    key_schedule::GroupContext,
};

impl PreAuthData {
    pub fn get_role<'a, Extractor: ClaimExtractor>(
        &'a self,
        credential: &'a Extractor,
    ) -> Option<u32> {
        self.preauthorized_entries
            .iter()
            .find_map(move |entry| entry.get_role(credential))
    }
}

impl PreAuthRoleEntry {
    fn get_role<Extractor: ClaimExtractor>(&self, credential: &Extractor) -> Option<u32> {
        if self
            .claimset
            .iter()
            .all(|claim| claim.match_credential(credential))
        {
            Some(self.target_role.role_index)
        } else {
            None
        }
    }
}

impl Claim {
    pub fn new<T: Into<Vec<u8>>, U: Into<Vec<u8>>>(
        credential_type: CredentialType,
        id: T,
        value: U,
    ) -> Self {
        Self {
            claim_id: ClaimId {
                credential_type,
                id: id.into(),
            },
            claim_value: value.into(),
        }
    }

    fn match_credential<Extractor: ClaimExtractor>(&self, credential: &Extractor) -> bool {
        if self.claim_id.credential_type != credential.credential_type() {
            return false;
        }

        credential
            .get_claim(&self.claim_id.id)
            .map(|value| self.claim_value == value)
            .unwrap_or_default()
    }
}

/// Allows claim extraction from other credential types than basic and X509
pub trait ClaimExtractor: Sized {
    fn credential_type(&self) -> CredentialType;
    fn get_claim(&self, id: &[u8]) -> Option<Vec<u8>>;
}

/// In the context of a GroupContextExtensions proposal, we disallow any change to AppData through it.
pub fn group_context_validate_extension_proposals<C: ClaimExtractor>(
    _sender_identity: &UserIdentifier,
    ctx: &GroupContext,
    gce_proposal: &GroupContextExtensionsProposal,
    _claim_extractor: &C,
) -> MimiPolicyResult<bool> {
    let initial = ctx.extensions.iter().find_map(crate::find_app_data);
    let incoming = gce_proposal
        .extensions
        .iter()
        .find_map(crate::find_app_data);
    Ok(initial == incoming)
}
