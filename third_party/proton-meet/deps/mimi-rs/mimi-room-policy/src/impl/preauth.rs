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

use crate::{
    MimiPolicyResult,
    authorizer::AuthorizerError,
    policy::ClaimExtractor,
    spec::{
        preauth::PreAuthData,
        rbac::{Role, RoleData, StdCapability},
    },
};
use mimi_common::{ParticipantListData, UserIdentifier, UserRolePair};
use mls_spec::drafts::mls_extensions::safe_application::AppDataUpdate;

impl PreAuthData {
    fn check_authorized_role_change(
        added_pair: &UserRolePair,
        sender_role: &Role,
    ) -> MimiPolicyResult<()> {
        if !sender_role.authorized_role_changes.iter().any(|change| {
            change.from_role_index == 0
                && change.target_role_indexes.contains(&added_pair.role_index)
        }) {
            return Err(AuthorizerError::CannotChangeParticipantRole {
                from: 0,
                to: added_pair.role_index,
            }
            .into());
        }
        Ok(())
    }

    pub(crate) fn check_participant_add_update<C: ClaimExtractor>(
        &self,
        added_pair: &UserRolePair,
        sender_identity: &UserIdentifier,
        sender_role: &Role,
        claim_extractor: &C,
    ) -> MimiPolicyResult<()> {
        if sender_identity == &added_pair.user {
            if sender_role.role_index == 0 {
                sender_role.check_capability(&StdCapability::CanOpenJoin)?;
                Self::check_authorized_role_change(added_pair, sender_role)?;
            } else {
                sender_role.check_capability(&StdCapability::CanJoinIfPreauthorized)?;
            }

            if !self
                .get_role(claim_extractor)
                .map(|target_role_index| target_role_index == added_pair.role_index)
                .unwrap_or_default()
            {
                return Err(AuthorizerError::CannotChangeParticipantRole {
                    from: 0,
                    to: added_pair.role_index,
                }
                .into());
            }
        } else {
            // A party with a particular Role which has the canAddParticipant
            //  capability is authorized to add another (new) participant with
            //  any of the target_role_indexes in an authorized_role_changes
            //  entry where the authorized_role_changes.from_role_index equals
            //  zero.
            sender_role.check_capability(&StdCapability::CanAddParticipant)?;
            Self::check_authorized_role_change(added_pair, sender_role)?;
        }

        Ok(())
    }

    pub(crate) fn check_participant_change_update<C: ClaimExtractor>(
        &self,
        previous_pair: &UserRolePair,
        new_role_index: u32,
        sender_identity: &UserIdentifier,
        sender_role: &Role,
        claim_extractor: &C,
    ) -> MimiPolicyResult<()> {
        if sender_identity == &previous_pair.user {
            // A party with a particular Role which has the canChangeOwnRole can change
            // its own role to the first role matching in the Preauthorized users component
            sender_role.check_capability(&StdCapability::CanChangeOwnRole)?;

            if !self
                .get_role(claim_extractor)
                .map(|target_role_index| target_role_index == new_role_index)
                .unwrap_or_default()
            {
                return Err(AuthorizerError::CannotChangeParticipantRole {
                    from: previous_pair.role_index,
                    to: new_role_index,
                }
                .into());
            }
        } else {
            // A party with a particular Role which has the canChangeUserRole capability
            //  is authorized to change the role of another participant (but not itself)
            //  from a role represented by authorized_role_changes.from_role_index to any
            //  of the target_role_indexes in the same element of authorized_role_changes.
            sender_role.check_capability(&StdCapability::CanChangeUserRole)?;

            if !sender_role
                .authorized_role_changes
                .iter()
                .find_map(|role_change_target| {
                    if role_change_target.from_role_index == previous_pair.role_index {
                        Some(
                            role_change_target
                                .target_role_indexes
                                .contains(&new_role_index),
                        )
                    } else {
                        None
                    }
                })
                .unwrap_or_default()
            {
                return Err(AuthorizerError::CannotChangeParticipantRole {
                    from: previous_pair.role_index,
                    to: new_role_index,
                }
                .into());
            }
        }
        Ok(())
    }

    pub(crate) fn check_role_update(
        &self,
        participant_list: &ParticipantListData,
        update: &AppDataUpdate,
    ) -> MimiPolicyResult<()> {
        let Some(update) = update.extract_component_update::<RoleData>()? else {
            // do not remove the role list if it is still referenced under the participant list or preauth
            if let Some(index) = participant_list.referenced_roles().next() {
                return Err(AuthorizerError::CannotRemoveRoleInUse(index).into());
            }

            if let Some(role) = self.referenced_roles().next() {
                return Err(AuthorizerError::CannotRemoveRoleInUse(role.role_index).into());
            }

            return Ok(());
        };

        let mut new_role_list = HashSet::new();
        for role in update.iter() {
            new_role_list.insert(role.role_index);
        }

        // Role 0 must appear in the list
        if !new_role_list.contains(&0) {
            return Err(AuthorizerError::ReferencingNonExistingRole(0).into());
        }

        for role in update.iter() {
            for role_change in &role.authorized_role_changes {
                if !new_role_list.contains(&role_change.from_role_index) {
                    return Err(AuthorizerError::ReferencingNonExistingRole(
                        role_change.from_role_index,
                    )
                    .into());
                }

                for target_role_index in &role_change.target_role_indexes {
                    if !new_role_list.contains(target_role_index) {
                        return Err(AuthorizerError::ReferencingNonExistingRole(
                            *target_role_index,
                        )
                        .into());
                    }
                }
            }
        }

        // check that all roles referenced by preauth exist
        for role in self.referenced_roles() {
            if !new_role_list.contains(&role.role_index) {
                return Err(AuthorizerError::CannotRemoveRoleInUse(role.role_index).into());
            }
        }

        // check that all roles referenced by participant list exist
        for role_index in participant_list.referenced_roles() {
            if !new_role_list.contains(&role_index) {
                return Err(AuthorizerError::CannotRemoveRoleInUse(role_index).into());
            }
        }

        Ok(())
    }
}
