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
    authorizer::Authorizer,
    spec::{preauth::PreAuthData, rbac::ROLE_DATA_COMPONENT_ID},
};
use mimi_common::{UserRolePair, UserindexRolePair};
use mls_spec::{
    Serializable, defs::CredentialType, drafts::mls_extensions::safe_application::Component,
};
use std::collections::HashMap;

use crate::spec::preauth::{Claim, ClaimId, PreAuthRoleEntry};

use super::*;

struct ExampleClaimExtractor(HashMap<String, String>);

impl ClaimExtractor for ExampleClaimExtractor {
    fn credential_type(&self) -> CredentialType {
        CredentialType::default()
    }

    fn get_claim(&self, id: &[u8]) -> Option<Vec<u8>> {
        self.0
            .get(std::str::from_utf8(id).unwrap())
            .map(|v| v.as_bytes().to_vec())
    }
}

#[test]
fn can_add_participant_with_role() {
    let roles = RoleData::from(vec![
        Role::new(0, "non member", "non member").with_authorized_role_change(0_u32, vec![1]),
        Role::new(1, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_authorized_role_change(0_u32, vec![1]),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![PreAuthRoleEntry {
            claimset: vec![Claim {
                claim_id: ClaimId {
                    credential_type: CredentialType::default(),
                    id: b"name".to_vec(),
                },
                claim_value: b"debby".to_vec(),
            }],
            target_role: roles.get_role(&1).unwrap().clone(),
        }],
    };
    let participant_list = ParticipantListData {
        participants: vec![UserRolePair {
            user: b"alice".to_vec().into(),
            role_index: 1,
        }],
    };

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // Testing with a user in the participant list
    let claim_extractor = ExampleClaimExtractor(HashMap::new());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![],
        added_participants: vec![UserRolePair {
            user: b"bob".to_vec().into(),
            role_index: 1,
        }],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<UserIdentifier>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    roles
        .check_participant_update(
            &participant_list,
            &preauth,
            &update,
            &active_participant_list,
            &sender_identity,
            &claim_extractor,
            &sender_role,
            &mut HashSet::new(),
        )
        .unwrap();

    // Testing with an external user not in the participant list, without the role
    let claim_extractor = ExampleClaimExtractor(HashMap::new());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![],
        added_participants: vec![UserRolePair {
            user: b"bob".to_vec().into(),
            role_index: 1,
        }],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<_>>();
    let sender_identity = b"charlie".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, true)
        .unwrap();

    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Missing capability for role 0: CanAddParticipant"
    );

    // Testing with an external user not in the participant list, but with preauth
    let claim_extractor =
        ExampleClaimExtractor(std::iter::once(("name".into(), "debby".into())).collect());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![],
        added_participants: vec![UserRolePair {
            user: b"bob".to_vec().into(),
            role_index: 1,
        }],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<UserIdentifier>>();
    let sender_identity = b"debby".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, true)
        .unwrap();

    roles
        .check_participant_update(
            &participant_list,
            &preauth,
            &update,
            &active_participant_list,
            &sender_identity,
            &claim_extractor,
            &sender_role,
            &mut HashSet::new(),
        )
        .unwrap();

    // Testing with a user in the participant list, but the target role does not exist
    let claim_extractor = ExampleClaimExtractor(HashMap::new());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![],
        added_participants: vec![UserRolePair {
            user: b"bob".to_vec().into(),
            role_index: 2,
        }],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<UserIdentifier>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Cannot reference non existing role at index 2"
    );
}

#[test]
fn can_change_own_role() {
    let roles = RoleData::from(vec![
        Role::new(1, "admin", "admin")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole),
        Role::new(2, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeOwnRole)
            .with_authorized_role_change(0_u32, vec![2]),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![PreAuthRoleEntry {
            claimset: vec![Claim {
                claim_id: ClaimId {
                    credential_type: CredentialType::default(),
                    id: b"name".to_vec(),
                },
                claim_value: b"alice".to_vec(),
            }],
            target_role: roles.get_role(&1).unwrap().clone(),
        }],
    };
    let participant_list = ParticipantListData {
        participants: vec![
            UserRolePair {
                user: b"alice".to_vec().into(),
                role_index: 2,
            },
            UserRolePair {
                user: b"bob".to_vec().into(),
                role_index: 2,
            },
        ],
    };

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // Testing with a user that can change to admin according to preauth
    let claim_extractor =
        ExampleClaimExtractor(std::iter::once(("name".into(), "alice".into())).collect());

    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 0,
            role_index: 1,
        }],
        added_participants: vec![],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<UserIdentifier>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    roles
        .check_participant_update(
            &participant_list,
            &preauth,
            &update,
            &active_participant_list,
            &sender_identity,
            &claim_extractor,
            &sender_role,
            &mut HashSet::new(),
        )
        .unwrap();

    // Testing with a user that has no matching preauth
    let claim_extractor = ExampleClaimExtractor(HashMap::new());

    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 0,
            role_index: 1,
        }],
        added_participants: vec![],
    };
    let active_participant_list = [b"alice".to_vec(), b"bob".to_vec()]
        .into_iter()
        .map(Into::into)
        .collect::<HashSet<UserIdentifier>>();
    let sender_identity = b"bob".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Missing capability for role 2: CanChangeUserRole"
    );
}

#[test]
fn can_change_user_role() {
    let roles = RoleData::from(vec![
        Role::new(1, "admin", "admin")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_authorized_role_change(0_u32, vec![3])
            .with_authorized_role_change(3_u32, vec![2]),
        Role::new(2, "moderator", "moderator")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_authorized_role_change(0_u32, vec![3]),
        Role::new(3, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeOwnRole)
            .with_authorized_role_change(0_u32, vec![3]),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![],
    };
    let participant_list = ParticipantListData {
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

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // Testing with a user that can change someone else's role
    let claim_extractor = ExampleClaimExtractor(HashMap::new());

    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 2,
            role_index: 2,
        }],
        added_participants: vec![],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<_>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    roles
        .check_participant_update(
            &participant_list,
            &preauth,
            &update,
            &active_participant_list,
            &sender_identity,
            &claim_extractor,
            &sender_role,
            &mut HashSet::new(),
        )
        .unwrap();

    // Testing with a user that can change someone else's role, but authorized roles don't match
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 2,
            role_index: 2,
        }],
        added_participants: vec![],
    };
    let sender_identity = b"bob".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Cannot change participant role from role index 3 to role index 2"
    );
}

#[test]
fn role_minimum_participants() {
    let roles = RoleData::from(vec![
        Role::new(1, "admin", "admin")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_authorized_role_change(0_u32, vec![3])
            .with_authorized_role_change(3_u32, vec![2]),
        Role::new(2, "moderator", "moderator")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_minimum_participants_constraint(1),
        Role::new(3, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeOwnRole)
            .with_authorized_role_change(0_u32, vec![3]),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![],
    };
    let participant_list = ParticipantListData {
        participants: vec![
            UserRolePair {
                user: b"alice".to_vec().into(),
                role_index: 1,
            },
            UserRolePair {
                user: b"bob".to_vec().into(),
                role_index: 2,
            },
        ],
    };

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // Testing with a user in the participant list
    let claim_extractor = ExampleClaimExtractor(HashMap::new());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 1,
            role_index: 3,
        }],
        added_participants: vec![],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<_>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Cannot change participant role from role index 2 to role index 3"
    );
}

#[test]
fn role_minimum_active_participants() {
    let roles = RoleData::from(vec![
        Role::new(1, "admin", "admin")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_authorized_role_change(0_u32, vec![3])
            .with_authorized_role_change(3_u32, vec![2]),
        Role::new(2, "moderator", "moderator")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_minimum_participants_constraint(1)
            .with_minimum_active_participants_constraint(1),
        Role::new(3, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeOwnRole)
            .with_authorized_role_change(0_u32, vec![3]),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![],
    };
    let participant_list = ParticipantListData {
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
                role_index: 2,
            },
        ],
    };

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // Testing with a user in the participant list
    let claim_extractor = ExampleClaimExtractor(HashMap::new());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 1,
            role_index: 3,
        }],
        added_participants: vec![],
    };
    let active_participant_list = [b"alice".to_vec(), b"bob".to_vec()]
        .into_iter()
        .map(Into::into)
        .collect::<HashSet<_>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();
    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Cannot change participant role from role index 2 to role index 3"
    );
}

#[test]
fn role_maximum_participants() {
    let roles = RoleData::from(vec![
        Role::new(1, "admin", "admin")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_authorized_role_change(0_u32, vec![3])
            .with_authorized_role_change(3_u32, vec![2]),
        Role::new(2, "moderator", "moderator")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_maximum_participants_constraint(1),
        Role::new(3, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeOwnRole)
            .with_authorized_role_change(0_u32, vec![3]),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![],
    };
    let participant_list = ParticipantListData {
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

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // Testing with a user in the participant list
    let claim_extractor = ExampleClaimExtractor(HashMap::new());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 2,
            role_index: 2,
        }],
        added_participants: vec![],
    };
    let active_participant_list = std::iter::once(b"alice".to_vec())
        .map(Into::into)
        .collect::<HashSet<_>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Adding the role at index 2 would fail the maximum limit of 1 participants"
    );
}

#[test]
fn role_maximum_active_participants() {
    let roles = RoleData::from(vec![
        Role::new(1, "admin", "admin")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_authorized_role_change(0_u32, vec![3])
            .with_authorized_role_change(3_u32, vec![2]),
        Role::new(2, "moderator", "moderator")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeUserRole)
            .with_maximum_participants_constraint(2)
            .with_maximum_active_participants_constraint(1),
        Role::new(3, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_capability(&StdCapability::CanChangeOwnRole)
            .with_authorized_role_change(0_u32, vec![3]),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![],
    };
    let participant_list = ParticipantListData {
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

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // Testing with a user in the participant list
    let claim_extractor = ExampleClaimExtractor(HashMap::new());
    let update = ParticipantListUpdate {
        removed_indices: vec![],
        changed_roles_participants: vec![UserindexRolePair {
            user_index: 2,
            role_index: 2,
        }],
        added_participants: vec![],
    };
    let active_participant_list = [b"alice".to_vec(), b"bob".to_vec(), b"charlie".to_vec()]
        .into_iter()
        .map(Into::into)
        .collect::<HashSet<_>>();
    let sender_identity = b"alice".to_vec().into();
    let sender_role = application_data
        .get_sender_role(&sender_identity, &claim_extractor, false)
        .unwrap();

    assert_eq!(
        roles
            .check_participant_update(
                &participant_list,
                &preauth,
                &update,
                &active_participant_list,
                &sender_identity,
                &claim_extractor,
                &sender_role,
                &mut HashSet::new()
            )
            .unwrap_err()
            .to_string(),
        "Adding the role at index 2 would fail the maximum limit of 1 active participants"
    );
}

#[test]
fn can_remove_role() {
    let _all_roles = RoleData::from(vec![
        Role::new(0, "no_role", "no_role"),
        Role::new(1, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_authorized_role_change(0_u32, vec![2])
            .with_authorized_role_change(5_u32, vec![0]),
        Role::new(2, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(3, "used by participant list", "used by participant list")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(4, "used by preauth", "used by preauth")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(5, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
    ]);
    let preauth = PreAuthData {
        preauthorized_entries: vec![PreAuthRoleEntry {
            claimset: vec![Claim {
                claim_id: ClaimId {
                    credential_type: CredentialType::default(),
                    id: b"name".to_vec(),
                },
                claim_value: b"debby".to_vec(),
            }],
            target_role: _all_roles.get_role(&4).unwrap().clone(),
        }],
    };
    let participant_list = ParticipantListData {
        participants: vec![UserRolePair {
            user: b"alice".to_vec().into(),
            role_index: 3,
        }],
    };

    // Test removing role 1, should succeed
    let update = RoleData::from(vec![
        Role::new(0, "no_role", "no_role"),
        Role::new(2, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(3, "used by participant list", "used by participant list")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(4, "used by preauth", "used by preauth")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(5, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
    ])
    .to_tls_bytes()
    .unwrap();

    preauth
        .check_role_update(
            &participant_list,
            &AppDataUpdate {
                component_id: ROLE_DATA_COMPONENT_ID,
                op: ApplicationDataUpdateOperation::Update { update },
            },
        )
        .unwrap();

    // Test removing role 0, should fail because it is referenced by role 1 in target_role_indexes
    let update = RoleData::from(vec![
        Role::new(1, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_authorized_role_change(0_u32, vec![2])
            .with_authorized_role_change(5_u32, vec![0]),
        Role::new(2, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(3, "used by participant list", "used by participant list")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(4, "used by preauth", "used by preauth")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(5, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
    ])
    .to_tls_bytes()
    .unwrap();

    assert_eq!(
        preauth
            .check_role_update(
                &participant_list,
                &AppDataUpdate {
                    component_id: ROLE_DATA_COMPONENT_ID,
                    op: ApplicationDataUpdateOperation::Update { update },
                }
            )
            .unwrap_err()
            .to_string(),
        "Cannot reference non existing role at index 0"
    );

    // Test removing role 2, should fail because it is referenced by role 1 in target_role_indexes
    let update = RoleData::from(vec![
        Role::new(0, "no_role", "no_role"),
        Role::new(1, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_authorized_role_change(0_u32, vec![2])
            .with_authorized_role_change(5_u32, vec![0]),
        Role::new(3, "used by participant list", "used by participant list")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(4, "used by preauth", "used by preauth")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(5, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
    ])
    .to_tls_bytes()
    .unwrap();

    assert_eq!(
        preauth
            .check_role_update(
                &participant_list,
                &AppDataUpdate {
                    component_id: ROLE_DATA_COMPONENT_ID,
                    op: ApplicationDataUpdateOperation::Update { update },
                }
            )
            .unwrap_err()
            .to_string(),
        "Cannot reference non existing role at index 2"
    );

    // Test removing role 3, should fail because it is referenced by the participant list
    let update = RoleData::from(vec![
        Role::new(0, "no_role", "no_role"),
        Role::new(1, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_authorized_role_change(0_u32, vec![2])
            .with_authorized_role_change(5_u32, vec![0]),
        Role::new(2, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(4, "used by preauth", "used by preauth")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(5, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
    ])
    .to_tls_bytes()
    .unwrap();

    assert_eq!(
        preauth
            .check_role_update(
                &participant_list,
                &AppDataUpdate {
                    component_id: ROLE_DATA_COMPONENT_ID,
                    op: ApplicationDataUpdateOperation::Update { update },
                }
            )
            .unwrap_err()
            .to_string(),
        "Cannot remove role at index 3 because it is used by in other roles, the participant list or preauthorized users"
    );

    // Test removing role 4, should fail because it is referenced by preauth
    let update = RoleData::from(vec![
        Role::new(0, "no_role", "no_role"),
        Role::new(1, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_authorized_role_change(0_u32, vec![2])
            .with_authorized_role_change(5_u32, vec![0]),
        Role::new(2, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(3, "used by participant list", "used by participant list")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(5, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
    ])
    .to_tls_bytes()
    .unwrap();

    assert_eq!(
        preauth
            .check_role_update(
                &participant_list,
                &AppDataUpdate {
                    component_id: ROLE_DATA_COMPONENT_ID,
                    op: ApplicationDataUpdateOperation::Update { update },
                }
            )
            .unwrap_err()
            .to_string(),
        "Cannot remove role at index 4 because it is used by in other roles, the participant list or preauthorized users"
    );

    // Test removing role 5, should fail because it is referenced by role 1 in from_role_index
    let update = RoleData::from(vec![
        Role::new(0, "no_role", "no_role"),
        Role::new(1, "member", "member")
            .with_capability(&StdCapability::CanAddParticipant)
            .with_authorized_role_change(0_u32, vec![2])
            .with_authorized_role_change(5_u32, vec![0]),
        Role::new(2, "referenced by role 1", "referenced by role 1")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(3, "used by participant list", "used by participant list")
            .with_capability(&StdCapability::CanAddParticipant),
        Role::new(4, "used by preauth", "used by preauth")
            .with_capability(&StdCapability::CanAddParticipant),
    ])
    .to_tls_bytes()
    .unwrap();

    assert_eq!(
        preauth
            .check_role_update(
                &participant_list,
                &AppDataUpdate {
                    component_id: ROLE_DATA_COMPONENT_ID,
                    op: ApplicationDataUpdateOperation::Update { update },
                }
            )
            .unwrap_err()
            .to_string(),
        "Cannot reference non existing role at index 5"
    );

    // Test removing the entire role list, this should fail because roles are still referenced by preauth or participant list
    assert_eq!(
        preauth
            .check_role_update(
                &participant_list,
                &AppDataUpdate {
                    component_id: ROLE_DATA_COMPONENT_ID,
                    op: ApplicationDataUpdateOperation::Remove,
                }
            )
            .unwrap_err()
            .to_string(),
        "Cannot remove role at index 3 because it is used by in other roles, the participant list or preauthorized users"
    );

    let participant_list = ParticipantListData {
        participants: vec![],
    };
    let preauth = PreAuthData {
        preauthorized_entries: vec![],
    };
    // Test removing the entire role list, this should succeed because preauth and participant list are empty
    preauth
        .check_role_update(
            &participant_list,
            &AppDataUpdate {
                component_id: ROLE_DATA_COMPONENT_ID,
                op: ApplicationDataUpdateOperation::Remove,
            },
        )
        .unwrap();
}

#[test]
fn participants_with_role() {
    let mut authorizer = Authorizer::default();

    let roles = RoleData::from(vec![
        Role::new(0, "admin", "admin"),
        Role::new(1, "voiced member", "voiced member"),
        Role::new(2, "employee", "employee"),
    ]);

    let alice_id: UserIdentifier = b"alice".to_vec().into();
    let bob_id: UserIdentifier = b"bob".to_vec().into();
    let charlie_id: UserIdentifier = b"charlie".to_vec().into();
    let dave_id: UserIdentifier = b"dave".to_vec().into();

    let participant_list = ParticipantListData {
        participants: vec![
            UserRolePair {
                user: alice_id.clone(),
                role_index: 0,
            },
            UserRolePair {
                user: bob_id.clone(),
                role_index: 0,
            },
            UserRolePair {
                user: charlie_id.clone(),
                role_index: 1,
            },
            UserRolePair {
                user: dave_id,
                role_index: 2,
            },
        ],
    };

    let preauth = PreAuthData {
        preauthorized_entries: vec![],
    };

    let application_data = ApplicationDataDictionary {
        component_data: vec![
            participant_list.to_component_data().unwrap(),
            roles.to_component_data().unwrap(),
            preauth.to_component_data().unwrap(),
        ]
        .into(),
    };

    // let alice_credential = BasicCredential::new(b"alice".to_vec()).into_credential();
    // let encoded_credential = alice_credential.mls_encode_to_vec()?;
    // let claim_extractor = ExampleClaimExtractor::new(
    //     encoded_credential,
    //     alice_credential
    //         .credential_type()
    //         .raw_value()
    //         .try_into()
    //         .unwrap(),
    // )?;

    authorizer
        .add_application_data(
            0,
            &application_data,
            &alice_id,
            &ExampleClaimExtractor(HashMap::new()),
        )
        .unwrap();

    let active_participants = [alice_id.clone(), bob_id.clone(), charlie_id.clone()]
        .into_iter()
        .collect::<HashSet<_>>();
    assert_eq!(
        authorizer
            .active_participants_with_role(0, &active_participants, 0)
            .unwrap()
            .collect::<HashSet<_>>(),
        [&alice_id, &bob_id].into_iter().collect()
    );
    assert_eq!(
        authorizer
            .active_participants_with_role(0, &active_participants, 1)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![&charlie_id]
    );
    assert!(
        authorizer
            .active_participants_with_role(0, &active_participants, 2)
            .unwrap()
            .next()
            .is_none()
    );
}
