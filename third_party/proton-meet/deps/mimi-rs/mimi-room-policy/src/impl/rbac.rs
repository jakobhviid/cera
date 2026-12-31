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
use mimi_common::{ParticipantListData, ParticipantListUpdate, UserIdentifier, UserRolePair};
use mls_spec::drafts::mls_extensions::safe_application::AppDataUpdate;

fn check_participant_remove_update(
    removed_pair: &UserRolePair,
    sender_role: &Role,
    sender_identity: &UserIdentifier,
) -> MimiPolicyResult<()> {
    if sender_identity == &removed_pair.user {
        sender_role.check_capability(&StdCapability::CanRemoveSelf)?;
    } else {
        // A party with a particular Role which has the CanRemoveParticipant
        //  capability is authorized to remove another participant when the
        //  target user's role matching authorized_role_changes.from_role_index
        //  contains zero in the target_role_indexes
        sender_role.check_capability(&StdCapability::CanRemoveParticipant)?;
    }

    if !sender_role
        .authorized_role_changes
        .iter()
        .find_map(|role_change_target| {
            if role_change_target.from_role_index == removed_pair.role_index {
                Some(role_change_target.target_role_indexes.contains(&0))
            } else {
                None
            }
        })
        .unwrap_or_default()
    {
        return Err(AuthorizerError::CannotChangeParticipantRole {
            from: removed_pair.role_index,
            to: 0,
        }
        .into());
    }

    Ok(())
}

impl RoleData {
    pub(crate) fn can_add_role_participant(
        &self,
        participant_list: &ParticipantListData,
        active_participant_list: &HashSet<UserIdentifier>,
        target_role_index: u32,
        is_active_participant: bool,
    ) -> MimiPolicyResult<()> {
        if target_role_index == 0 {
            return Err(AuthorizerError::InvalidRoleChange(0).into());
        }

        let Some(role) = self.get_role(&target_role_index) else {
            return Err(AuthorizerError::ReferencingNonExistingRole(target_role_index).into());
        };

        let role_participants = role.participants(participant_list).collect::<Vec<_>>();
        role.can_add(
            &role_participants,
            active_participant_list,
            is_active_participant,
        )
    }

    pub(crate) fn can_remove_role_participant(
        &self,
        participant_list: &ParticipantListData,
        active_participant_list: &HashSet<UserIdentifier>,
        target_role_index: u32,
        is_active_participant: bool,
    ) -> MimiPolicyResult<()> {
        let Some(role) = self.get_role(&target_role_index) else {
            return Err(AuthorizerError::ReferencingNonExistingRole(target_role_index).into());
        };

        let role_participants = role.participants(participant_list).collect::<Vec<_>>();

        role.can_remove(
            &role_participants,
            active_participant_list,
            is_active_participant,
        )
    }

    pub(crate) fn check_preauth_update(&self, update: &AppDataUpdate) -> MimiPolicyResult<()> {
        let role_list = self
            .iter()
            .map(|role| role.role_index)
            .collect::<HashSet<_>>();

        if let Some(update) = update.extract_component_update::<PreAuthData>()? {
            for entry in &update.preauthorized_entries {
                if !role_list.contains(&entry.target_role.role_index) {
                    return Err(AuthorizerError::ReferencingNonExistingRole(
                        entry.target_role.role_index,
                    )
                    .into());
                }
            }
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_participant_update<C: ClaimExtractor>(
        &self,
        participant_list: &ParticipantListData,
        preauth: &PreAuthData,
        update: &ParticipantListUpdate,
        active_participant_list: &HashSet<UserIdentifier>,
        sender_identity: &UserIdentifier,
        claim_extractor: &C,
        sender_role: &Role,
        users_with_changed_roles: &mut HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        let role_list = self
            .iter()
            .map(|role| role.role_index)
            .collect::<HashSet<_>>();

        for changed in &update.changed_roles_participants {
            if let Some(changed_pair) = participant_list
                .participants
                .get(changed.user_index as usize)
            {
                if !users_with_changed_roles.insert(changed_pair.user.clone()) {
                    return Err(AuthorizerError::MultipleRoleChangesForUser(Some(
                        changed.user_index,
                    ))
                    .into());
                }

                if !role_list.contains(&changed.role_index) {
                    return Err(
                        AuthorizerError::ReferencingNonExistingRole(changed.role_index).into(),
                    );
                }

                let is_active = active_participant_list.contains(&changed_pair.user);

                preauth.check_participant_change_update(
                    changed_pair,
                    changed.role_index,
                    sender_identity,
                    sender_role,
                    claim_extractor,
                )?;
                self.can_remove_role_participant(
                    participant_list,
                    active_participant_list,
                    changed_pair.role_index,
                    is_active,
                )?;
                self.can_add_role_participant(
                    participant_list,
                    active_participant_list,
                    changed.role_index,
                    is_active,
                )?;
            } else {
                return Err(
                    AuthorizerError::ReferencingNonExistingParticipant(changed.user_index).into(),
                );
            }
        }

        // check that we are not trying to add, remove and update the same user
        for index in &update.removed_indices {
            if let Some(removed_pair) = participant_list.participants.get(*index as usize) {
                if !users_with_changed_roles.insert(removed_pair.user.clone()) {
                    return Err(AuthorizerError::MultipleRoleChangesForUser(Some(*index)).into());
                }

                check_participant_remove_update(removed_pair, sender_role, sender_identity)?;
                self.can_remove_role_participant(
                    participant_list,
                    active_participant_list,
                    removed_pair.role_index,
                    active_participant_list.contains(&removed_pair.user),
                )?;
            } else {
                return Err(AuthorizerError::ReferencingNonExistingParticipant(*index).into());
            }
        }

        for added_pair in &update.added_participants {
            if !users_with_changed_roles.insert(added_pair.user.clone()) {
                return Err(AuthorizerError::MultipleRoleChangesForUser(None).into());
            }

            if !role_list.contains(&added_pair.role_index) {
                return Err(
                    AuthorizerError::ReferencingNonExistingRole(added_pair.role_index).into(),
                );
            }

            preauth.check_participant_add_update(
                added_pair,
                sender_identity,
                sender_role,
                claim_extractor,
            )?;
            self.can_add_role_participant(
                participant_list,
                active_participant_list,
                added_pair.role_index,
                active_participant_list.contains(&added_pair.user),
            )?;
        }

        Ok(())
    }
}
