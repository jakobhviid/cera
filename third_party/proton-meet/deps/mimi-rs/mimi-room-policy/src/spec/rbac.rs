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

use crate::{MimiPolicyResult, authorizer::AuthorizerError, tls_codec};
use mimi_common::{ParticipantListData, RoleIndex, UserIdentifier};
use mls_spec::{self, drafts::mls_extensions::safe_application};
use std::collections::{BTreeMap, HashSet};

pub const ROLE_DATA_COMPONENT_ID: safe_application::ComponentId = 0x0025;
pub type CapabilityType = u16;

pub trait Capability {
    fn as_capability_type(&self) -> CapabilityType;
    fn from_capability_type(ct: CapabilityType) -> Option<Self>
    where
        Self: Sized;
}

#[repr(u16)]
#[fwd_comp::fwd]
#[derive(strum::EnumIter, strum::FromRepr)]
pub enum StdCapability {
    // --- Memberships (0x00XX)
    /// the holder of this capability can add another user, that is not already
    /// in the participant list, to the participant list. (This capability does
    /// not apply to the holder adding itself.)
    CanAddParticipant = 0x0000,
    /// the holder of this capability can propose a) the removal of another user
    /// (excluding itself) from the participant list, and b) removal of all of
    /// that user's clients, as a single action. There MUST NOT be any clients
    /// of the removed user in the MLS group after the corresponding commit
    CanRemoveParticipant = 0x0001,
    /// a holder of this capability that is in the participant list, can add its
    /// own client (via an external commit or external proposal); and can add
    /// other clients that share the same user identity (via Add proposals) if
    /// the holder's client is already a member of the corresponding MLS group
    CanAddOwnClient = 0x0002,
    /// the holder of this capability can propose to remove its own client using
    /// an MLS Remove or SelfRemove proposal without changing the Participant list.
    /// Due to restrictions in MLS which insure the consistency of the group,
    /// this action cannot be committed by the leaving user
    CanRemoveOwnClient = 0x0003,
    /// when this capability appears on role zero, any user who is not already in the participant
    /// list can add itself externally, with certain conditions. The authorized_role_changes list
    /// MUST have an entry with from_role_index equal to zero. The holder can add itself with any
    /// non-zero target_role_indexes from that entry, if the action respects both the maximum_participants_constraint
    /// (if present) and maximum_active_participants_constraint (if present) for the added user's target role.
    /// canOpenJoin MUST NOT appear in any non-zero role.
    CanOpenJoin = 0x0004,
    /// when this capability appears on a non-zero role, a client that is not already in the participant
    /// list can externally join as that target role if authorized for that role as the first matching
    /// role in the Preauthorized users mechanism. The authorized_role_changes list is not consulted
    /// for this capability. The action MUST respect both the maximum_participants_constraint (if present)
    /// and maximum_active_participants_constraint (if present) for the added user's target role.
    CanJoinIfPreauthorized = 0x0005,
    /// the holder of this capability can propose to remove itself from (i.e. leave)
    /// the participant list; it MUST simultaneously propose to remove all of its
    /// remaining clients from the corresponding MLS group. Due to restrictions
    /// in MLS which insure the consistency of the group, this action cannot be
    /// committed by the leaving user.
    CanRemoveSelf = 0x0006,
    // Reserved
    CanCreateJoinCode = 0x0007,
    CanDeleteJoinCode = 0x0008,
    /// the holder of this capability can externally join a room using a join
    /// code for that room, provided the join code is valid, the join code refers
    /// to a valid target role
    CanUseJoinCode = 0x0009,
    /// the holder of this capability can propose to "ban" another user. Specifically,
    /// a successful ban changes the target user's role to a special "banned" role
    /// (if it exists), and removes all the banned user's clients. The "banned"
    ///  role always has role_index = 1 and role_name = "banned"
    CanBan = 0x000A,
    /// the holder of this capability can propose to "unban" another user.
    /// Specifically, a successful unban changes the target user's role from
    /// role_index = 1 to another non-zero role_index allowed by the holder's
    /// authorized_role_changes list. Adding clients for that unbanned user is
    /// not authorized by this capability. The authorization of this capability
    /// is identical to the canChangeUserRole capability, except that the from_role_index
    /// for the unbanned user MUST be 1, and the role_name of role 1 MUST be "banned"
    CanUnBan = 0x000B,
    /// the holder of this capability can propose removal of another participant's
    /// clients, without changing the Participant List
    CanKick = 0x000C,
    // Reserved
    CanKnock = 0x000D,
    // Reserved
    CanAcceptKnock = 0x000E,
    /// the holder of this capability is authorized to change the role of another
    /// participant (but not itself), according to the holder's authorized_role_changes
    /// list
    CanChangeUserRole = 0x000F,
    /// the holder of this capability is authorized to change its own role to the
    /// first non-zero role it matches in the Preauthorized users component
    CanChangeOwnRole = 0x0010,
    // Reserved
    CanCreateSubgroup = 0x0011,
    // --- Messages (0x01XX)
    /// the holder can send instant messages to the room. Setting specific message
    /// fields may require additional capabilitie
    CanSendMessage = 0x0100,
    /// the holder can receive instant messages from the room
    CanReceiveMessage = 0x0101,
    /// the holder can copy content from a received instant message
    CanCopyMessage = 0x0102,
    /// the holder can report a franked instant message as abusive
    CanReportAbuse = 0x0103,
    /// the holder can send a message replying to another message
    CanReplyToMessage = 0x0104,
    /// the holder can send a reaction, replying to another message, and using the
    /// "reaction" disposition
    CanReactToMessage = 0x0105,
    /// the holder can replace its own previous reaction with another reaction
    CanEditReaction = 0x0106,
    /// the holder can retract (unlike) it own previous reaction
    CanDeleteOwnReaction = 0x0107,
    /// the holder can delete the reaction of another user's previous reaction
    CanDeleteOtherReaction = 0x0108,
    /// the holder can edit the content of one of its own previously sent messages
    CanEditOwnMessage = 0x0109,
    /// the holder can retract one of its own previously sent messages
    CanDeleteOwnMessage = 0x010A,
    /// the holder can retract messages for other users
    CanDeleteOtherMessage = 0x010B,
    /// the holder can set the topic for a message
    CanStartTopic = 0x010C,
    /// the holder can send a message replying to a previous message, using the same topic as the original sender
    CanReplyInTopic = 0x010D,
    /// the holder can change the topic of a previously sent message
    CanEditOwnTopic = 0x010E,
    ///  the holder can change the topic of a message previously sent by another user.
    CanEditOtherTopic = 0x010F,
    /// Reserved
    CanSendDirectMessage = 0x0110,
    /// Reserved
    CanTargetMessage = 0x0111,
    // --- Assets (0x02XX)
    /// the holder can upload a file with the media type of "image" and the disposition of "render"
    CanUploadImage = 0x0200,
    /// the holder can upload a file with the media type of "audio" and the disposition of "render"
    CanUploadAudio = 0x0201,
    /// the holder can upload a file with the media type of "video" and the disposition of "render"
    CanUploadVideo = 0x0202,
    /// the holder can upload a file with the "attachment" disposition
    CanUploadAttachment = 0x0203,
    /// the holder can download a file with the media type of "image" and the disposition of "render"
    CanDownloadImage = 0x0204,
    /// the holder can download a file with the media type of "audio" and the disposition of "render"
    CanDownloadAudio = 0x0205,
    /// the holder can download a file with the media type of "video" and the disposition of "render"
    CanDownloadVideo = 0x0206,
    /// the holder can download a file with the "attachment" disposition
    CanDownloadAttachment = 0x0207,
    /// the holder can send an inline link
    CanSendLink = 0x0208,
    /// the holder can send an inline link with an associated preview
    CanSendLinkPreview = 0x0209,
    /// the holder can open a sent inline link
    CanFollowLink = 0x020A,
    /// the holder can copy the URL of a sent inline link
    CanCopyLink = 0x020B,
    // --- Room Metadata (0x03XX)
    CanChangeRoomName = 0x0300,
    CanChangeRoomDescription = 0x0301,
    CanChangeRoomAvatar = 0x0302,
    CanChangeRoomSubject = 0x0303,
    CanChangeRoomMood = 0x0304,
    // --- Own Metadata (0x038X)
    /// Reserved capability
    CanChangeOwnName = 0x0380,
    /// Reserved capability
    CanChangeOwnPresence = 0x0381,
    /// Reserved capability
    CanChangeOwnMood = 0x0382,
    /// Reserved capability
    CanChangeOwnAvatar = 0x0383,
    // --- Calls (0x04XX)
    /// the holder can initiate a new real-time call/conference
    CanStartCall = 0x0400,
    /// the holder can join an existing real-time call/conference
    CanJoinCall = 0x0401,
    /// the holder is authorized to contribute audio in a call/conference
    CanSendAudio = 0x0402,
    /// the holder is authorized to receive audio in a call/conference
    CanReceiveAudio = 0x0403,
    /// the holder is authorized to contribute video in a call/conference
    CanSendVideo = 0x0404,
    /// the holder is authorized to receive video in a call/conference
    CanReceiveVideo = 0x0405,
    /// the holder is authorized to contribute screen sharing in a call/conference
    CanShareScreen = 0x0406,
    /// the holder is authorized to receive screen sharing in a call/conference
    CanViewSharedScreen = 0x0407,
    // --- Misc
    /// Reserved
    CanCreateRoom = 0x0500,
    /// the holder is authorized to completely destroy the room
    CanDestroyRoom = 0x0501,
    /// the holder is authorized to modify the base room membership style
    CanChangeRoomMembershipStyle = 0x0502,
    /// the holder is authorized to make changes to the definitions of the Roles component
    CanChangeRoleDefinitions = 0x0503,
    /// the holder is authorized to make changes to the Preauthorized Users component
    CanChangePreauthorizedUserList = 0x504,
    // Reserved
    CanChangeOtherPolicyAttribute = 0x505,
    // --- MLS
    /// Reserved capability
    CanChangeMlsOperationalPolicies = 0x0600,
    /// the holder is authorized to send an MLS ReInit proposal.
    CanSendMlsReinitProposal = 0x0601,
    /// Reserved
    CanSendMlsUpdateProposal = 0x0602,
    /// Reserved
    CanSendMlsPSKProposal = 0x0603,
    /// Reserved
    CanSendMlsExternalProposal = 0x0604,
    /// Reserved
    CanSendMlsExternalCommit = 0x0605,
}

impl Capability for StdCapability {
    fn as_capability_type(&self) -> CapabilityType {
        **self
    }

    fn from_capability_type(ct: CapabilityType) -> Option<Self> {
        Self::from_repr(ct)
    }
}

#[derive(
    Debug,
    Clone,
    Hash,
    Eq,
    PartialEq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SingleSourceRoleChangeTargets {
    pub from_role_index: RoleIndex,
    pub target_role_indexes: Vec<RoleIndex>,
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
pub struct Role {
    pub role_index: RoleIndex,
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub role_name: String,
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub role_description: String,
    pub role_capabilities: Vec<CapabilityType>,
    /// Minimum participants, exclusive bound
    pub minimum_participants_constraint: u32,
    /// Maximum participants, inclusive bound
    pub maximum_participants_constraint: Option<u32>,
    /// Minimum active participants, exclusive bound
    pub minimum_active_participants_constraint: u32,
    /// Maximum active participants, inclusive bound
    pub maximum_active_participants_constraint: Option<u32>,
    pub authorized_role_changes: Vec<SingleSourceRoleChangeTargets>,
}

impl Role {
    pub fn new(
        role_index: RoleIndex,
        role_name: impl Into<String>,
        role_description: impl Into<String>,
    ) -> Self {
        Self {
            role_index,
            role_name: role_name.into(),
            role_description: role_description.into(),
            role_capabilities: Vec::new(),
            minimum_participants_constraint: 0,
            maximum_participants_constraint: None,
            minimum_active_participants_constraint: 0,
            maximum_active_participants_constraint: None,
            authorized_role_changes: Vec::new(),
        }
    }
    pub fn with_capability(mut self, capability: &dyn Capability) -> Self {
        self.role_capabilities.push(capability.as_capability_type());
        self
    }
    pub fn without_capability(mut self, capability: &dyn Capability) -> Self {
        self.role_capabilities
            .retain_mut(|e| *e != capability.as_capability_type());
        self
    }
    pub fn with_capabilities<C: Capability>(
        mut self,
        capabilities: impl IntoIterator<Item = C>,
    ) -> Self {
        self.role_capabilities
            .extend(capabilities.into_iter().map(|c| c.as_capability_type()));
        self
    }
    pub fn with_authorized_role_change<R: Into<RoleIndex>>(
        mut self,
        from_role_index: R,
        target_role_indexes: Vec<R>,
    ) -> Self {
        self.authorized_role_changes
            .push(SingleSourceRoleChangeTargets {
                from_role_index: from_role_index.into(),
                target_role_indexes: target_role_indexes.into_iter().map(Into::into).collect(),
            });
        self
    }
    pub fn with_minimum_participants_constraint(mut self, value: u32) -> Self {
        self.minimum_participants_constraint = value;
        self
    }
    pub fn with_maximum_participants_constraint(mut self, value: u32) -> Self {
        self.maximum_participants_constraint = Some(value);
        self
    }
    pub fn with_minimum_active_participants_constraint(mut self, value: u32) -> Self {
        self.minimum_active_participants_constraint = value;
        self
    }
    pub fn with_maximum_active_participants_constraint(mut self, value: u32) -> Self {
        self.maximum_active_participants_constraint = Some(value);
        self
    }
    pub fn inherit_capabilities(mut self, other: &Self) -> Self {
        self.role_capabilities
            .extend(other.role_capabilities.iter().copied());
        self
    }
}

impl Role {
    pub fn participants<'a>(
        &self,
        participant_list: &'a ParticipantListData,
    ) -> impl Iterator<Item = &'a UserIdentifier> + use<'a, '_> {
        participant_list.participants.iter().filter_map(|pair| {
            if pair.role_index == self.role_index {
                Some(&pair.user)
            } else {
                None
            }
        })
    }

    pub fn can_add(
        &self,
        participant_list: &[&UserIdentifier],
        active_participant_list: &HashSet<UserIdentifier>,
        is_active_participant: bool,
    ) -> MimiPolicyResult<()> {
        if let Some(maximum) = self.maximum_participants_constraint {
            let participant_count = participant_list.len();

            if participant_count >= maximum as usize {
                return Err(AuthorizerError::MaximumParticipantConstraint {
                    role_index: self.role_index,
                    maximum,
                }
                .into());
            }
        }

        if !is_active_participant {
            return Ok(());
        }

        if let Some(maximum) = self.maximum_active_participants_constraint {
            let role_active_participant_count = participant_list
                .iter()
                .filter(|user| active_participant_list.contains(**user))
                .count();

            if role_active_participant_count >= maximum as usize {
                return Err(AuthorizerError::MaximumActiveParticipantConstraint {
                    role_index: self.role_index,
                    maximum,
                }
                .into());
            }
        }

        Ok(())
    }

    pub fn can_remove(
        &self,
        participant_list: &[&UserIdentifier],
        active_participant_list: &HashSet<UserIdentifier>,
        is_active_participant: bool,
    ) -> MimiPolicyResult<()> {
        let participant_count = participant_list.len();

        if participant_count < self.minimum_participants_constraint as usize {
            return Err(AuthorizerError::MinimumParticipantConstraint {
                role_index: self.role_index,
                minimum: self.minimum_participants_constraint,
            }
            .into());
        }

        if !is_active_participant {
            return Ok(());
        }

        let role_active_participant_count = participant_list
            .iter()
            .filter(|user| active_participant_list.contains(**user))
            .count();

        if role_active_participant_count < self.minimum_active_participants_constraint as usize {
            return Err(AuthorizerError::MinimumActiveParticipantConstraint {
                role_index: self.role_index,
                minimum: self.minimum_active_participants_constraint,
            }
            .into());
        }
        Ok(())
    }

    pub fn check_capability(&self, capability: &dyn Capability) -> MimiPolicyResult<()> {
        let ct = capability.as_capability_type();
        if self.role_capabilities.contains(&ct) {
            Ok(())
        } else {
            let cap = StdCapability::from_capability_type(ct)
                .ok_or(AuthorizerError::UnknownCapability(self.role_index, ct))?;
            Err(AuthorizerError::MissingCapability(self.role_index, cap).into())
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RoleData {
    roles: BTreeMap<RoleIndex, Role>,
}

impl From<Vec<Role>> for RoleData {
    fn from(roles: Vec<Role>) -> Self {
        let roles = roles
            .into_iter()
            .map(|role| (role.role_index, role))
            .collect();
        Self { roles }
    }
}

impl RoleData {
    /// Returns the previous role if this index replaced an existing `role_index`
    pub fn insert_role(&mut self, role: Role) -> Option<Role> {
        self.roles.insert(role.role_index, role)
    }

    pub fn get_role(&self, role_index: &u32) -> Option<&Role> {
        self.roles.get(role_index)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Role> {
        self.roles.values()
    }
}

impl IntoIterator for RoleData {
    type Item = Role;
    type IntoIter = std::collections::btree_map::IntoValues<RoleIndex, Role>;

    fn into_iter(self) -> Self::IntoIter {
        self.roles.into_values()
    }
}

impl tls_codec::Size for RoleData {
    fn tls_serialized_len(&self) -> usize {
        mls_spec::tlspl::tls_serialized_len_as_vlvec(
            self.roles
                .values()
                .map(|role| role.tls_serialized_len())
                .sum(),
        )
    }
}

impl tls_codec::Serialize for RoleData {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        let values: Vec<_> = self.roles.values().collect();
        values.tls_serialize(writer)
    }
}

impl tls_codec::Deserialize for RoleData {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let vec: Vec<Role> = <_>::tls_deserialize(bytes)?;
        // Check for duplicates
        {
            let mut unique_check = HashSet::with_capacity(vec.len());
            // `HashSet::insert` returns `true` if the value wasn't in the set
            // so we invert it to ask that "any value that overwrites a previous value is incorrect"
            if vec.iter().any(|role| !unique_check.insert(role.role_index)) {
                return Err(tls_codec::Error::DecodingError(
                    "RoleData has duplicate `role_index` members and is thus invalid".into(),
                ));
            }
        }
        Ok(vec.into())
    }
}

pub type RoleUpdate = RoleData;

impl safe_application::Component for RoleData {
    fn component_id() -> safe_application::ComponentId {
        ROLE_DATA_COMPONENT_ID
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mls_spec::{Parsable, reexports::tls_codec::Serialize};
    use strum::IntoEnumIterator;

    #[test]
    fn capability_tlspl_ser_should_roundtrip() {
        StdCapability::iter()
            .filter(|c| !matches!(c, StdCapability::Unknown(_)))
            .for_each(|c| {
                let ser = c.tls_serialize_detached().unwrap();
                assert_eq!(c, StdCapability::from_tls_bytes(&ser).unwrap());
            })
    }

    #[test]
    fn capability_should_be_backward_compatible() {
        StdCapability::iter()
            .filter(|c| !matches!(c, StdCapability::Unknown(_)))
            .for_each(|c| {
                let ser = StdCapability::Unknown(c.into())
                    .tls_serialize_detached()
                    .unwrap();
                assert_eq!(c, StdCapability::from_tls_bytes(&ser).unwrap());
            })
    }
}
