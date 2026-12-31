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

use crate::{RoleIndex, UserIdentifier, UserIndex, tls_codec};
use mls_spec::drafts::mls_extensions::safe_application;

pub const PARTICIPANT_LIST_COMPONENT_ID: safe_application::ComponentId = 0x0022;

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
pub struct UserRolePair {
    pub user: UserIdentifier,
    pub role_index: RoleIndex,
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
pub struct UserindexRolePair {
    pub user_index: UserIndex,
    pub role_index: RoleIndex,
}

#[derive(
    Debug,
    Clone,
    Eq,
    PartialEq,
    Default,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParticipantListData {
    pub participants: Vec<UserRolePair>,
}

impl safe_application::Component for ParticipantListData {
    fn component_id() -> safe_application::ComponentId {
        PARTICIPANT_LIST_COMPONENT_ID
    }
}

impl ParticipantListData {
    pub fn referenced_roles(&self) -> impl Iterator<Item = RoleIndex> + use<'_> {
        self.participants.iter().map(|pair| pair.role_index)
    }

    /// Returns a targeted UserIndex that doesn't exist on `Err`
    pub fn apply_update(
        &mut self,
        mut update: ParticipantListUpdate,
    ) -> Result<Vec<UserIdentifier>, UserIndex> {
        for changed in update.changed_roles_participants {
            self.participants
                .get_mut(changed.user_index as usize)
                .ok_or(changed.user_index)?
                .role_index = changed.role_index;
        }

        for removed in &update.removed_indices {
            if *removed as usize >= self.participants.len() {
                return Err(*removed);
            }
        }

        update.removed_indices.sort();

        let removed_participants = update
            .removed_indices
            .iter()
            .rev()
            .map(|removed| self.participants.remove(*removed as usize).user)
            .collect();

        self.participants
            .extend(update.added_participants.iter().cloned());

        Ok(removed_participants)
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
pub struct ParticipantListUpdate {
    pub changed_roles_participants: Vec<UserindexRolePair>,
    pub removed_indices: Vec<UserIndex>,
    pub added_participants: Vec<UserRolePair>,
}

impl safe_application::Component for ParticipantListUpdate {
    fn component_id() -> safe_application::ComponentId {
        PARTICIPANT_LIST_COMPONENT_ID
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_participant_list() {
        let mut participant_list = ParticipantListData {
            participants: vec![
                UserRolePair {
                    user: b"alice".to_vec().into(),
                    role_index: 1,
                },
                UserRolePair {
                    user: b"bob".to_vec().into(),
                    role_index: 2,
                },
                UserRolePair {
                    user: b"charlie".to_vec().into(),
                    role_index: 3,
                },
            ],
        };

        let update = ParticipantListUpdate {
            changed_roles_participants: vec![UserindexRolePair {
                user_index: 2,
                role_index: 5,
            }],
            removed_indices: vec![1],
            added_participants: vec![UserRolePair {
                user: b"debby".to_vec().into(),
                role_index: 4,
            }],
        };

        assert_eq!(
            participant_list.apply_update(update).unwrap(),
            vec![b"bob".to_vec()]
        );

        assert_eq!(
            participant_list.participants,
            vec![
                UserRolePair {
                    user: b"alice".to_vec().into(),
                    role_index: 1
                },
                UserRolePair {
                    user: b"charlie".to_vec().into(),
                    role_index: 5
                },
                UserRolePair {
                    user: b"debby".to_vec().into(),
                    role_index: 4
                },
            ]
        );
    }
}
