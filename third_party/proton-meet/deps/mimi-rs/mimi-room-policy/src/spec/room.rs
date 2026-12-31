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
use mimi_common::Uri;
use mls_spec::drafts::mls_extensions::safe_application;
use std::collections::BTreeSet;

/// The following format is an MLS component which expresses top-level policy constraints, including global rules related to how membership is interpreted. The rest of the rules about membership (the bulk) are expressed using roles, capabilities, and preauthorization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseRoomPolicy {
    /// Rooms with fixed_membership set to true (fixed-membership rooms) have the list of participants specified when they are created.
    /// While clients of existing participants can be added, other users cannot be added, so none of its non-zero,
    /// non-banned roles can contain the canAddParticipant capability. Ordinary users cannot leave or be removed,
    /// however a user can remove all its clients from the associated MLS group. The most common case of a fixed-membership room is a 1:1 conversation.
    /// This room membership style is used to implement Direct Message (DM) and Group DM features.
    /// Only a single fixed-membership room can exist for any unique set of participants.
    pub fixed_membership: bool,
    /// In rooms with parent_dependent set to true (a parent-dependent room),
    /// the list of participants of the room MUST be a strict subset of the participants of the parent room.
    /// If a user leaves or is removed from the parent room, that user is automatically removed
    /// from any parent-dependent rooms of that parent. A parent-dependent room is always hosted on the same Hub as the parent room.
    ///
    /// If parent-dependent is true, the parent_room MUST be set with the room ID of the parent.
    /// Otherwise, the field is zero-length.
    /// Note: A room can be both fixed_membership and parent_dependent, for example, for room used for a multi-media call of clients in a Group DM.
    pub parent_dependant: bool,
    pub parent_room: Uri,
    /// If multi_device is true (the default), the MLS group may contain multiple clients per user.
    /// If false only a single client can be an MLS member at one time.
    pub multi_device: bool,
    /// When max_clients has a value, the room's associated MLS group MUST NOT have more clients than the provided value.
    pub max_clients: Option<u32>,
    /// When max_users has a value, the room MUST NOT have more non-banned entries in the participant list than that value.
    pub max_users: Option<u32>,
    /// If pseudonyms_allowed is true, clients in the MLS group are free to use pseudonymous identifiers in their MLS credentials.
    /// Otherwise, the policy of the room is that "real" long-term identifiers are required in MLS credentials in the room's corresponding MLS group.
    pub pseudonyms_allowed: bool,
    /// If persistent_room is false, the room will be automatically inaccessible when the corresponding
    /// MLS group is destroyed (when there are no clients in the group).
    /// If persistent_room is true, the room policy will remain and a client whose user has appropriate authorization can create a new MLS group for the same room.
    pub persistent_room: bool,
    /// If discoverable is true, the room is searchable in some way.
    /// Presumably this means that if discoverable is false, the only way to join the room in a client user interface is to be added by an administrator or to use a joining link.
    pub discoverable: bool,
    // Finally, the other policy components that are relevant to this room are listed in the `policy_components` vector,
    // including the `roles_list` and `preauth_list` components, if present.
    // This extensibility mechanism allows for future addition or replacement of new room policies.
    pub policy_components_ids: BTreeSet<safe_application::ComponentId>,
}

impl tls_codec::Size for BaseRoomPolicy {
    fn tls_serialized_len(&self) -> usize {
        crate::spec::bool::tls_serialized_len(&self.fixed_membership)
            + crate::spec::bool::tls_serialized_len(&self.parent_dependant)
            + self.parent_room.tls_serialized_len()
            + crate::spec::bool::tls_serialized_len(&self.multi_device)
            + self.max_clients.tls_serialized_len()
            + self.max_users.tls_serialized_len()
            + crate::spec::bool::tls_serialized_len(&self.pseudonyms_allowed)
            + crate::spec::bool::tls_serialized_len(&self.persistent_room)
            + crate::spec::bool::tls_serialized_len(&self.discoverable)
            + (safe_application::ComponentId::MAX.tls_serialized_len()
                * self.policy_components_ids.len())
    }
}

impl tls_codec::Serialize for BaseRoomPolicy {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        Ok(
            crate::spec::bool::tls_serialize(&self.fixed_membership, writer)?
                + crate::spec::bool::tls_serialize(&self.parent_dependant, writer)?
                + self.parent_room.tls_serialize(writer)?
                + crate::spec::bool::tls_serialize(&self.multi_device, writer)?
                + self.max_clients.tls_serialize(writer)?
                + self.max_users.tls_serialize(writer)?
                + crate::spec::bool::tls_serialize(&self.pseudonyms_allowed, writer)?
                + crate::spec::bool::tls_serialize(&self.persistent_room, writer)?
                + crate::spec::bool::tls_serialize(&self.discoverable, writer)?
                + self
                    .policy_components_ids
                    .iter()
                    .collect::<Vec<_>>()
                    .tls_serialize(writer)?,
        )
    }
}

impl tls_codec::Deserialize for BaseRoomPolicy {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let fixed_membership = crate::spec::bool::tls_deserialize(bytes)?;
        let parent_dependant = crate::spec::bool::tls_deserialize(bytes)?;
        let parent_room = Uri::tls_deserialize(bytes)?;
        let multi_device = crate::spec::bool::tls_deserialize(bytes)?;
        let max_clients = Option::<u32>::tls_deserialize(bytes)?;
        let max_users = Option::<u32>::tls_deserialize(bytes)?;
        let pseudonyms_allowed = crate::spec::bool::tls_deserialize(bytes)?;
        let persistent_room = crate::spec::bool::tls_deserialize(bytes)?;
        let discoverable = crate::spec::bool::tls_deserialize(bytes)?;
        let policy_components_ids = Vec::<safe_application::ComponentId>::tls_deserialize(bytes)?
            .into_iter()
            .collect();
        Ok(Self {
            fixed_membership,
            parent_dependant,
            parent_room,
            multi_device,
            max_clients,
            max_users,
            pseudonyms_allowed,
            persistent_room,
            discoverable,
            policy_components_ids,
        })
    }
}

pub type BaseRoomData = BaseRoomPolicy;
pub type BaseRoomDataUpdate = BaseRoomPolicy;
pub const BASE_ROOM_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x0027;

impl safe_application::Component for BaseRoomPolicy {
    fn component_id() -> safe_application::ComponentId {
        BASE_ROOM_POLICY_COMPONENT_ID
    }
}
