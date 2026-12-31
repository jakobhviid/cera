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

use std::collections::{HashMap, HashSet};

use crate::{
    MimiPolicyResult,
    policy::ClaimExtractor,
    spec::{
        preauth::PreAuthData,
        rbac::{CapabilityType, Role, RoleData, StdCapability},
    },
};
use mimi_common::{ParticipantListData, UserIdentifier};
use mls_spec::drafts::mls_extensions::safe_application::ApplicationDataDictionary;

/// Authorization object generated from the application components
///
/// it stores the list of users and roles in a way that is more efficient
/// than the component themselves, to quickly authorize application messages
/// and affect the UI (example: disable the remove button for users we are
/// not allowed to remove) while proposals are authorized using directly the
/// data from the group context extensions
#[derive(Default, Debug, Clone)]
pub struct Authorizer {
    authorizers: HashMap<EpochIndex, AuthorizerInner>,
}

impl Authorizer {
    pub fn add_application_data<Extractor: ClaimExtractor>(
        &mut self,
        epoch: u64,
        application_data: &ApplicationDataDictionary,
        current_user: &UserIdentifier,
        credential: &Extractor,
    ) -> MimiPolicyResult<()> {
        let roles = application_data
            .extract_component::<RoleData>()?
            .ok_or(AuthorizerError::MissingRoleData)?;
        let preauth = application_data
            .extract_component::<PreAuthData>()?
            .ok_or(AuthorizerError::MissingPreauthData)?;
        let participant_list = application_data
            .extract_component::<ParticipantListData>()?
            .ok_or(AuthorizerError::MissingParticipantListData)?;

        let authorizer =
            AuthorizerInner::new(&roles, &participant_list, preauth, current_user, credential)?;
        self.authorizers.insert(epoch, authorizer);
        Ok(())
    }

    pub fn add_components<Extractor: ClaimExtractor>(
        &mut self,
        epoch: u64,
        roles: &RoleData,
        participant_list: &ParticipantListData,
        preauth: PreAuthData,
        current_user: &UserIdentifier,
        credential: &Extractor,
    ) -> MimiPolicyResult<()> {
        let authorizer =
            AuthorizerInner::new(roles, participant_list, preauth, current_user, credential)?;
        self.authorizers.insert(epoch, authorizer);
        Ok(())
    }

    pub fn add_authorizer(&mut self, other: Self) {
        for (key, value) in &other.authorizers {
            self.authorizers.insert(*key, value.clone());
        }
    }

    pub fn remove_epoch(&mut self, index: EpochIndex) {
        self.authorizers.remove(&index);
    }

    /// remove all authorizers that are older than the given limit epoch.
    pub fn remove_older_epochs(&mut self, limit_epoch: EpochIndex) {
        self.authorizers.retain(|key, _| *key > limit_epoch);
    }

    pub fn own_role(&self, epoch: EpochIndex) -> MimiPolicyResult<&Role> {
        Ok(&self
            .authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .current_role)
    }

    pub fn check_capability(
        &self,
        epoch: EpochIndex,
        capability: CapabilityType,
    ) -> MimiPolicyResult<bool> {
        Ok(self
            .authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .check_capability(capability))
    }

    pub fn check_capability_for_user(
        &self,
        epoch: EpochIndex,
        user_identity: &UserIdentifier,
        capability: CapabilityType,
    ) -> MimiPolicyResult<bool> {
        self.authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .check_capability_for_user(user_identity, capability)
    }

    pub fn role_for_user(
        &self,
        epoch: EpochIndex,
        user_identity: &UserIdentifier,
    ) -> MimiPolicyResult<&Role> {
        self.authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .role_for_user(user_identity)
    }

    pub fn preauth_role_for_credential<Extractor: ClaimExtractor>(
        &self,
        epoch: EpochIndex,
        credential: &Extractor,
    ) -> MimiPolicyResult<Option<&Role>> {
        self.authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .preauth_role_for_credential(credential)
    }

    pub fn participant_list_index(
        &self,
        epoch: EpochIndex,
        user_identity: &UserIdentifier,
    ) -> MimiPolicyResult<Option<u32>> {
        Ok(self
            .authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .participant_list_index(user_identity))
    }

    pub fn can_remove_user(
        &self,
        epoch: EpochIndex,
        target_identity: &UserIdentifier,
        active_participants: &HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        self.authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .can_remove_user(target_identity, active_participants)
    }

    pub fn can_change_own_role(
        &self,
        epoch: EpochIndex,
        new_role_index: RoleIndex,
        active_participants: &HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        self.authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .can_change_own_role(new_role_index, active_participants)
    }

    pub fn can_change_role(
        &self,
        epoch: EpochIndex,
        target_identity: &UserIdentifier,
        new_role_index: RoleIndex,
        active_participants: &HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        self.authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .can_change_role(target_identity, new_role_index, active_participants)
    }

    pub fn authorized_role_changes_for_user(
        &self,
        epoch: EpochIndex,
        user_identity: &UserIdentifier,
    ) -> MimiPolicyResult<Vec<u32>> {
        Ok(self
            .authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .authorized_role_changes_for_user(user_identity))
    }

    pub fn roles(
        &self,
        epoch: EpochIndex,
    ) -> MimiPolicyResult<impl std::iter::Iterator<Item = &Role>> {
        Ok(self
            .authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .roles())
    }

    pub fn active_participants_with_role(
        &self,
        epoch: EpochIndex,
        active_participants: &HashSet<UserIdentifier>,
        role_index: u32,
    ) -> MimiPolicyResult<impl std::iter::Iterator<Item = &UserIdentifier>> {
        Ok(self
            .authorizers
            .get(&epoch)
            .ok_or(AuthorizerError::UnknownEpoch(epoch))?
            .active_participants_with_role(active_participants, role_index))
    }
}

type RoleIndex = u32;
type EpochIndex = u64;

#[derive(Debug, Clone)]
struct AuthorizerInner {
    current_role: Role,
    current_identity: UserIdentifier,
    // user identifier -> user index in the participant list, and role index
    user_roles: HashMap<UserIdentifier, (usize, RoleIndex)>,
    roles: HashMap<RoleIndex, Role>,
    authorized_own_role_change: Option<u32>,
    preauth: PreAuthData,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AuthorizerError {
    #[error("Missing application data")]
    MissingApplicationData,
    #[error("Missing role data")]
    MissingRoleData,
    #[error("Missing preauth data")]
    MissingPreauthData,
    #[error("Missing participant list data")]
    MissingParticipantListData,
    #[error("Missing participant role {0}")]
    MissingParticipantRole(RoleIndex),
    #[error("Invalid member index")]
    InvalidMemberIndex,
    #[error("Missing capability for role {0}: {1:?}")]
    MissingCapability(RoleIndex, StdCapability),
    #[error("Unknown capability for role {0}: {1}")]
    UnknownCapability(RoleIndex, CapabilityType),
    #[error(
        "Cannot remove role at index {0} because it is used by in other roles, the participant list or preauthorized users"
    )]
    CannotRemoveRoleInUse(RoleIndex),
    #[error("Cannot reference non existing role at index {0}")]
    ReferencingNonExistingRole(RoleIndex),
    #[error(
        "Cannot apply multiple role changes for participant at index {0:?} in the same proposal list"
    )]
    MultipleRoleChangesForUser(Option<u32>),
    #[error("Cannot reference non existing participant at index {0}")]
    ReferencingNonExistingParticipant(u32),
    #[error("Cannot change participant role from role index {from} to role index {to}")]
    CannotChangeParticipantRole { from: RoleIndex, to: RoleIndex },
    #[error(
        "Removing the role at index {role_index} would fail the minimum limit of {minimum} participants"
    )]
    MinimumParticipantConstraint { role_index: u32, minimum: u32 },
    #[error(
        "Adding the role at index {role_index} would fail the maximum limit of {maximum} participants"
    )]
    MaximumParticipantConstraint { role_index: u32, maximum: u32 },
    #[error(
        "Removing the role at index {role_index} would fail the minimum limit of {minimum} active participants"
    )]
    MinimumActiveParticipantConstraint { role_index: u32, minimum: u32 },
    #[error(
        "Adding the role at index {role_index} would fail the maximum limit of {maximum} active participants"
    )]
    MaximumActiveParticipantConstraint { role_index: u32, maximum: u32 },
    #[error("No authorizer available for epoch {0}")]
    UnknownEpoch(u64),
    #[error("Invalid role change to {0}")]
    InvalidRoleChange(RoleIndex),
}

pub type AuthorizerResult<T> = Result<T, AuthorizerError>;

impl AuthorizerInner {
    fn new<Extractor: ClaimExtractor>(
        component_roles: &RoleData,
        participant_list: &ParticipantListData,
        preauth: PreAuthData,
        current_user: &UserIdentifier,
        credential: &Extractor,
    ) -> AuthorizerResult<Self> {
        let roles = component_roles
            .iter()
            .map(|role| (role.role_index, role.clone()))
            .collect::<HashMap<_, _>>();

        let mut user_roles: HashMap<UserIdentifier, (usize, RoleIndex)> = HashMap::new();
        for (user_index, pair) in participant_list.participants.iter().enumerate() {
            user_roles.insert(pair.user.clone(), (user_index, pair.role_index));
        }

        let current_role_index = user_roles
            .get(current_user)
            .map(|(_, role_index)| *role_index)
            .unwrap_or_default();
        let current_role = roles
            .get(&current_role_index)
            .cloned()
            .ok_or(AuthorizerError::MissingParticipantRole(current_role_index))?;

        let authorized_own_role_change = if current_role
            .role_capabilities
            .contains(&*StdCapability::CanChangeOwnRole)
        {
            preauth.get_role(credential)
        } else {
            None
        };

        Ok(Self {
            user_roles,
            roles,
            current_role,
            current_identity: current_user.to_owned(),
            authorized_own_role_change,
            preauth,
        })
    }

    fn check_capability(&self, capability: CapabilityType) -> bool {
        self.current_role.role_capabilities.contains(&capability)
    }

    fn check_capability_for_user(
        &self,
        user_identity: &UserIdentifier,
        capability: CapabilityType,
    ) -> MimiPolicyResult<bool> {
        Ok(self
            .role_for_user(user_identity)?
            .role_capabilities
            .contains(&capability))
    }

    fn role_for_user(&self, user_identity: &UserIdentifier) -> MimiPolicyResult<&Role> {
        let role_index = self
            .user_roles
            .get(user_identity)
            .map(|(_, role_index)| *role_index)
            // role_index 0 represents users not already in the participant list
            .unwrap_or_default();

        self.roles
            .get(&role_index)
            .ok_or_else(|| AuthorizerError::ReferencingNonExistingRole(role_index).into())
    }

    fn preauth_role_for_credential<Extractor: ClaimExtractor>(
        &self,
        credential: &Extractor,
    ) -> MimiPolicyResult<Option<&Role>> {
        self.preauth
            .get_role(credential)
            .map(|role_index| {
                self.roles
                    .get(&role_index)
                    .ok_or_else(|| AuthorizerError::ReferencingNonExistingRole(role_index).into())
            })
            .transpose()
    }

    fn participant_list_index(&self, user_identity: &UserIdentifier) -> Option<u32> {
        self.user_roles
            .get(user_identity)
            .map(|(index, _)| *index as u32)
    }

    pub fn can_change_own_role(
        &self,
        new_role_index: RoleIndex,
        active_participants: &HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        if self.authorized_own_role_change != Some(new_role_index) {
            return Err(AuthorizerError::CannotChangeParticipantRole {
                from: self.current_role.role_index,
                to: new_role_index,
            }
            .into());
        }

        let current_role_participants = self
            .user_roles
            .iter()
            .filter_map(|(identity, (_, role_index))| {
                if *role_index == self.current_role.role_index {
                    Some(identity)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();

        let is_active_participant = active_participants.contains(&self.current_identity);
        self.current_role.can_remove(
            &current_role_participants,
            active_participants,
            is_active_participant,
        )?;

        if let Some(new_role) = self.roles.get(&new_role_index) {
            let new_role_participants = self
                .user_roles
                .iter()
                .filter_map(|(identity, (_, role_index))| {
                    if *role_index == new_role_index {
                        Some(identity)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            new_role.can_add(
                &new_role_participants,
                active_participants,
                is_active_participant,
            )?;
        }

        Ok(())
    }

    fn can_change_role(
        &self,
        user_identity: &UserIdentifier,
        new_role_index: RoleIndex,
        active_participants: &HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        let self1 = &self.current_role;
        self1.check_capability(&StdCapability::CanChangeUserRole)?;
        let user_current_role = self.role_for_user(user_identity)?;

        if !self
            .current_role
            .authorized_role_changes
            .iter()
            .any(|role_change| {
                role_change.from_role_index == user_current_role.role_index
                    && role_change.target_role_indexes.contains(&new_role_index)
            })
        {
            return Err(AuthorizerError::CannotChangeParticipantRole {
                from: user_current_role.role_index,
                to: new_role_index,
            }
            .into());
        }

        let user_current_role_participants = self
            .user_roles
            .iter()
            .filter_map(|(identity, (_, role_index))| {
                if *role_index == user_current_role.role_index {
                    Some(identity)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();

        let is_active_participant = active_participants.contains(user_identity);
        user_current_role.can_remove(
            &user_current_role_participants,
            active_participants,
            is_active_participant,
        )?;

        if let Some(new_role) = self.roles.get(&new_role_index) {
            let new_role_participants = self
                .user_roles
                .iter()
                .filter_map(|(identity, (_, role_index))| {
                    if *role_index == new_role_index {
                        Some(identity)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            new_role.can_add(
                &new_role_participants,
                active_participants,
                is_active_participant,
            )?;
        }

        Ok(())
    }

    pub fn authorized_role_changes_for_user(&self, user_identity: &UserIdentifier) -> Vec<u32> {
        // If the target user is the current user, return all authorized own role changes.
        // Otherwise, check if the user has the capability to change roles and then find
        //authorized role changes for the target user's role by the current user.
        // If no authorized roles are found, return an empty vector.
        if user_identity == &self.current_identity {
            self.authorized_own_role_change.into_iter().collect()
        } else {
            if !self.check_capability(*StdCapability::CanChangeUserRole) {
                return Vec::new();
            }

            let user_role_index = self
                .role_for_user(user_identity)
                .map(|role| role.role_index)
                .unwrap_or_default();

            self.current_role
                .authorized_role_changes
                .iter()
                .find_map(|role_change| {
                    if role_change.from_role_index == user_role_index {
                        Some(
                            role_change
                                .target_role_indexes
                                .iter()
                                // 0 is a special case that is better handled by can_remove_user
                                .filter(|&index| *index != 0)
                                .cloned()
                                .collect(),
                        )
                    } else {
                        None
                    }
                })
                .unwrap_or_default()
        }
    }

    pub fn can_remove_user(
        &self,
        target_identity: &UserIdentifier,
        active_participants: &HashSet<UserIdentifier>,
    ) -> MimiPolicyResult<()> {
        let capability = if &self.current_identity == target_identity {
            StdCapability::CanRemoveSelf
        } else {
            StdCapability::CanRemoveParticipant
        };

        let self1 = &self.current_role;
        self1.check_capability(&capability)?;
        self.can_change_role(target_identity, 0, active_participants)
    }

    pub fn roles(&self) -> impl Iterator<Item = &Role> {
        self.roles.values()
    }

    pub fn active_participants_with_role(
        &self,
        active_participants: &HashSet<UserIdentifier>,
        role_index: u32,
    ) -> impl Iterator<Item = &UserIdentifier> {
        self.user_roles
            .iter()
            .filter_map(move |(id, (_user_index, user_role_index))| {
                if active_participants.contains(id) && role_index == *user_role_index {
                    Some(id)
                } else {
                    None
                }
            })
    }
}
