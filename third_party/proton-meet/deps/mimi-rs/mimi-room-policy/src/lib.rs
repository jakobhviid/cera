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

use std::collections::HashSet;

pub use error::{MimiPolicyError, MimiPolicyResult};

pub mod reexports {
    #[cfg(feature = "standalone")]
    pub use mimi_common;
}

pub(crate) use mls_spec::reexports::tls_codec;

use mimi_common::{
    PARTICIPANT_LIST_COMPONENT_ID, ParticipantListData, ParticipantListUpdate, UserIdentifier,
};
use mls_spec::{
    Parsable as _,
    drafts::mls_extensions::safe_application::{
        AppDataUpdate, ApplicationDataDictionary, ApplicationDataUpdateOperation,
    },
    group::extensions::Extension,
};
use policy::ClaimExtractor;
use spec::{
    preauth::{PREAUTH_COMPONENT_ID, PreAuthData},
    rbac::{ROLE_DATA_COMPONENT_ID, Role, RoleData, StdCapability},
};

pub mod authorizer;
mod error;
mod r#impl;
pub mod policy;
pub mod spec;
#[cfg(test)]
mod tests;

#[inline]
pub(crate) fn find_app_data(ext: &Extension) -> Option<&ApplicationDataDictionary> {
    if let Extension::ApplicationData(app_data_dict) = ext {
        Some(app_data_dict)
    } else {
        None
    }
}

pub struct PolicyValidationContext {
    pub roles: RoleData,
    pub participant_list: ParticipantListData,
    pub preauth: PreAuthData,
}

impl PolicyValidationContext {
    pub fn as_ref(&self) -> PolicyValidationContextRef<'_> {
        PolicyValidationContextRef {
            roles: &self.roles,
            participant_list: &self.participant_list,
            preauth: &self.preauth,
        }
    }
}

pub struct PolicyValidationContextRef<'a> {
    pub roles: &'a RoleData,
    pub participant_list: &'a ParticipantListData,
    pub preauth: &'a PreAuthData,
}

impl PolicyValidationContextRef<'_> {
    #[allow(clippy::too_many_arguments)]
    pub fn authorize_room_policy_update<C: ClaimExtractor>(
        &self,
        sender_identity: &UserIdentifier,
        app_data_update: AppDataUpdate,
        claim_extractor: &C,
        sender_role: &Role,
        active_participant_list: &HashSet<UserIdentifier>,
        users_with_changed_roles: &mut HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        if app_data_update.component_id == ROLE_DATA_COMPONENT_ID {
            sender_role.check_capability(&StdCapability::CanChangeRoleDefinitions)?;

            return self
                .preauth
                .check_role_update(self.participant_list, &app_data_update);
        }

        if app_data_update.component_id == PREAUTH_COMPONENT_ID {
            sender_role.check_capability(&StdCapability::CanChangePreauthorizedUserList)?;

            return self.roles.check_preauth_update(&app_data_update);
        }

        if app_data_update.component_id == PARTICIPANT_LIST_COMPONENT_ID {
            match app_data_update.op {
                ApplicationDataUpdateOperation::Remove => {
                    // Removing the participant list is a destructive operation, it should at least require CanChangeRoleDefinitions
                    sender_role.check_capability(&StdCapability::CanChangeRoleDefinitions)?;
                }

                ApplicationDataUpdateOperation::Update { update } => {
                    let update = ParticipantListUpdate::from_tls_bytes(&update)?;

                    return self.roles.check_participant_update(
                        self.participant_list,
                        self.preauth,
                        &update,
                        active_participant_list,
                        sender_identity,
                        claim_extractor,
                        sender_role,
                        users_with_changed_roles,
                    );
                }
            }
        }

        Ok(())
    }

    pub fn get_sender_role<C: ClaimExtractor>(
        &self,
        identity: &UserIdentifier,
        claim_extractor: &C,
        is_external: bool,
    ) -> MimiPolicyResult<Role> {
        let mut sender_role_index_opt =
            self.participant_list.participants.iter().find_map(|pair| {
                if pair.user == *identity {
                    Some(pair.role_index)
                } else {
                    None
                }
            });

        if sender_role_index_opt.is_none() {
            // if an external sender has no role in the participant list, check pre auth
            if is_external {
                sender_role_index_opt = self.preauth.get_role(claim_extractor);
            }
        }

        let sender_role_index = sender_role_index_opt
            // the role index for members absent from the participant list is zero
            .unwrap_or_default();

        Ok(self
            .roles
            .get_role(&sender_role_index)
            .ok_or(authorizer::AuthorizerError::ReferencingNonExistingRole(
                sender_role_index,
            ))
            .cloned()?)
    }
}

pub trait AppDataPolicyExt {
    fn authorize_room_policy_update<C: ClaimExtractor>(
        &self,
        sender_identity: &UserIdentifier,
        app_data_update: AppDataUpdate,
        claim_extractor: &C,
        sender_role: &Role,
        active_participant_list: &HashSet<UserIdentifier>,
        users_with_changed_roles: &mut HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        self.extract_validation_context()?
            .as_ref()
            .authorize_room_policy_update(
                sender_identity,
                app_data_update,
                claim_extractor,
                sender_role,
                active_participant_list,
                users_with_changed_roles,
            )
    }

    fn get_sender_role<C: ClaimExtractor>(
        &self,
        identity: &UserIdentifier,
        claim_extractor: &C,
        is_external: bool,
    ) -> MimiPolicyResult<Role> {
        self.extract_validation_context()?.as_ref().get_sender_role(
            identity,
            claim_extractor,
            is_external,
        )
    }

    fn extract_validation_context(&self) -> MimiPolicyResult<PolicyValidationContext>;
}

impl AppDataPolicyExt for ApplicationDataDictionary {
    fn extract_validation_context(&self) -> MimiPolicyResult<PolicyValidationContext> {
        let roles = self
            .extract_component::<RoleData>()?
            .ok_or(authorizer::AuthorizerError::MissingRoleData)?;
        let participant_list = self
            .extract_component::<ParticipantListData>()?
            .ok_or(authorizer::AuthorizerError::MissingParticipantListData)?;
        let preauth = self
            .extract_component::<PreAuthData>()?
            .ok_or(authorizer::AuthorizerError::MissingPreauthData)?;

        Ok(PolicyValidationContext {
            roles,
            participant_list,
            preauth,
        })
    }
}
