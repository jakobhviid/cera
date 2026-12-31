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

use crate::MimiPolicyError;
use crate::spec::Optionality;
use mimi_common::RoleIndex;
use mls_spec::{drafts::mls_extensions::safe_application, reexports::tls_codec};

/// One of the most requested features of instant messaging systems is that new joiners can view some or all of the message history before joining. While useful, it has serious implications to the privacy of existing members, and substantially weakens forward secrecy (FS) (See [Section 8.2.2 of RFC9750](https://www.rfc-editor.org/rfc/rfc9750#section-8.2.2)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryPolicy {
    Forbidden,
    Required {
        /// List of roles that are authorized to share history (for example, only admins and owners can share).
        /// The role index zero (non-participant) and one (banned) cannot be used in the who_can_share list, nor can any role where max_active_participants is zero
        roles_that_can_share: Vec<RoleIndex>,
        /// Automatically share history with new joiners without user initiation.
        automatically_share: bool,
        /// The history that is shared is limited to max_time_period seconds worth of history.
        max_time_period: u32,
    },
    Optional {
        /// List of roles that are authorized to share history (for example, only admins and owners can share).
        /// The role index zero (non-participant) and one (banned) cannot be used in the who_can_share list, nor can any role where max_active_participants is zero
        roles_that_can_share: Vec<RoleIndex>,
        /// Automatically share history with new joiners without user initiation.
        automatically_share: bool,
        /// The history that is shared is limited to max_time_period seconds worth of history.
        max_time_period: u32,
    },
}

impl tls_codec::Size for HistoryPolicy {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Forbidden => Optionality::Forbidden.tls_serialized_len(),
            Self::Optional {
                roles_that_can_share,
                automatically_share,
                max_time_period,
            } => {
                Optionality::Optional.tls_serialized_len()
                    + roles_that_can_share.tls_serialized_len()
                    + crate::spec::bool::tls_serialized_len(automatically_share)
                    + max_time_period.tls_serialized_len()
            }
            Self::Required {
                roles_that_can_share,
                automatically_share,
                max_time_period,
            } => {
                Optionality::Required.tls_serialized_len()
                    + roles_that_can_share.tls_serialized_len()
                    + crate::spec::bool::tls_serialized_len(automatically_share)
                    + max_time_period.tls_serialized_len()
            }
        }
    }
}

impl tls_codec::Serialize for HistoryPolicy {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        Ok(match self {
            Self::Forbidden => Optionality::Forbidden.tls_serialize(writer)?,
            Self::Optional {
                roles_that_can_share,
                automatically_share,
                max_time_period,
            } => {
                Optionality::Optional.tls_serialize(writer)?
                    + roles_that_can_share.tls_serialize(writer)?
                    + crate::spec::bool::tls_serialize(automatically_share, writer)?
                    + max_time_period.tls_serialize(writer)?
            }
            Self::Required {
                roles_that_can_share,
                automatically_share,
                max_time_period,
            } => {
                Optionality::Required.tls_serialize(writer)?
                    + roles_that_can_share.tls_serialize(writer)?
                    + crate::spec::bool::tls_serialize(automatically_share, writer)?
                    + max_time_period.tls_serialize(writer)?
            }
        })
    }
}

impl tls_codec::Deserialize for HistoryPolicy {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        Ok(match Optionality::tls_deserialize(bytes)? {
            Optionality::Forbidden => Self::Forbidden,
            Optionality::Optional => {
                let roles_that_can_share = <Vec<RoleIndex>>::tls_deserialize(bytes)?;
                let automatically_share = crate::spec::bool::tls_deserialize(bytes)?;
                let max_time_period = <u32>::tls_deserialize(bytes)?;
                Self::Optional {
                    roles_that_can_share,
                    automatically_share,
                    max_time_period,
                }
            }
            Optionality::Required => {
                let roles_that_can_share = <Vec<RoleIndex>>::tls_deserialize(bytes)?;
                let automatically_share = crate::spec::bool::tls_deserialize(bytes)?;
                let max_time_period = <u32>::tls_deserialize(bytes)?;
                Self::Required {
                    roles_that_can_share,
                    automatically_share,
                    max_time_period,
                }
            }
        })
    }
}

pub type HistoryPolicyData = HistoryPolicy;

pub type HistoryPolicyUpdate = HistoryPolicy;
pub const HISTORY_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x002E;

impl safe_application::Component for HistoryPolicy {
    fn component_id() -> safe_application::ComponentId {
        HISTORY_POLICY_COMPONENT_ID
    }
}

impl HistoryPolicy {
    pub fn verify(&self) -> Result<(), MimiPolicyError> {
        if let Self::Optional {
            roles_that_can_share,
            ..
        }
        | Self::Required {
            roles_that_can_share,
            ..
        } = self
        {
            let forbidden_roles = roles_that_can_share
                .iter()
                .filter(|r| **r == 0 || **r == 1)
                .cloned()
                .collect::<Vec<RoleIndex>>();
            if !forbidden_roles.is_empty() {
                return Err(HistoryPolicyError::RolesCannotShare(forbidden_roles).into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HistoryPolicyError {
    #[error("Roles {0:?} cannot share history")]
    RolesCannotShare(Vec<RoleIndex>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use mls_spec::reexports::tls_codec::{Deserialize, Serialize};

    #[test]
    fn tlspl_should_roundtrip() {
        for hp in [
            HistoryPolicy::Forbidden,
            HistoryPolicy::Optional {
                roles_that_can_share: vec![2, 3],
                automatically_share: false,
                max_time_period: 0,
            },
        ] {
            let ser = hp.tls_serialize_detached().unwrap();
            assert_eq!(
                hp,
                HistoryPolicy::tls_deserialize(&mut ser.as_slice()).unwrap()
            );
        }
    }
}
