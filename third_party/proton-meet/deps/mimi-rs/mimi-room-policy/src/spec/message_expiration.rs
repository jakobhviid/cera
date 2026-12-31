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

use crate::{spec::Optionality, tls_codec};
use mls_spec::drafts::mls_extensions::safe_application;

/// Many instant messaging systems have an automatically expiring messages feature.
//
// If expiring messages are required, optional, or forbidden is controlled by the expiring_messages field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageExpirationPolicy {
    Mandatory {
        /// Shortest acceptable expiration duration in seconds (when expiring_messages is required or optional).
        /// When expiring_messages is forbidden, this is zero.
        min_expiration_duration: u32,
        /// Longest acceptable expiration duration in seconds (when expiring_messages is required or optional).
        /// When expiring_messages is forbidden, this is zero.
        max_expiration_duration: u32,
        /// Preferred duration in seconds.
        /// When expiring_messages is forbidden, this is None.
        default_expiration_duration: Option<u32>,
    },
    Optional {
        /// Shortest acceptable expiration duration in seconds (when expiring_messages is required or optional).
        /// When expiring_messages is forbidden, this is zero.
        min_expiration_duration: u32,
        /// Longest acceptable expiration duration in seconds (when expiring_messages is required or optional).
        /// When expiring_messages is forbidden, this is zero.
        max_expiration_duration: u32,
        /// Preferred duration in seconds.
        /// When expiring_messages is forbidden, this is None.
        default_expiration_duration: Option<u32>,
    },
    Forbidden,
}

impl tls_codec::Size for MessageExpirationPolicy {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Mandatory {
                min_expiration_duration,
                max_expiration_duration,
                default_expiration_duration,
            } => {
                Optionality::Required.tls_serialized_len()
                    + min_expiration_duration.tls_serialized_len()
                    + max_expiration_duration.tls_serialized_len()
                    + default_expiration_duration.tls_serialized_len()
            }
            Self::Optional {
                min_expiration_duration,
                max_expiration_duration,
                default_expiration_duration,
            } => {
                Optionality::Optional.tls_serialized_len()
                    + min_expiration_duration.tls_serialized_len()
                    + max_expiration_duration.tls_serialized_len()
                    + default_expiration_duration.tls_serialized_len()
            }
            Self::Forbidden => Optionality::Forbidden.tls_serialized_len(),
        }
    }
}

impl tls_codec::Serialize for MessageExpirationPolicy {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        Ok(match self {
            Self::Mandatory {
                min_expiration_duration,
                max_expiration_duration,
                default_expiration_duration,
            } => {
                Optionality::Required.tls_serialize(writer)?
                    + min_expiration_duration.tls_serialize(writer)?
                    + max_expiration_duration.tls_serialize(writer)?
                    + default_expiration_duration.tls_serialize(writer)?
            }
            Self::Optional {
                min_expiration_duration,
                max_expiration_duration,
                default_expiration_duration,
            } => {
                Optionality::Optional.tls_serialize(writer)?
                    + min_expiration_duration.tls_serialize(writer)?
                    + max_expiration_duration.tls_serialize(writer)?
                    + default_expiration_duration.tls_serialize(writer)?
            }
            Self::Forbidden => Optionality::Forbidden.tls_serialize(writer)?,
        })
    }
}

impl tls_codec::Deserialize for MessageExpirationPolicy {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        Ok(match Optionality::tls_deserialize(bytes)? {
            Optionality::Optional => Self::Optional {
                min_expiration_duration: u32::tls_deserialize(bytes)?,
                max_expiration_duration: u32::tls_deserialize(bytes)?,
                default_expiration_duration: Option::<u32>::tls_deserialize(bytes)?,
            },
            Optionality::Required => Self::Mandatory {
                min_expiration_duration: u32::tls_deserialize(bytes)?,
                max_expiration_duration: u32::tls_deserialize(bytes)?,
                default_expiration_duration: Option::<u32>::tls_deserialize(bytes)?,
            },
            Optionality::Forbidden => Self::Forbidden,
        })
    }
}

pub type MessageExpirationPolicyData = MessageExpirationPolicy;

pub type MessageExpirationPolicyUpdate = MessageExpirationPolicy;
pub const MESSAGE_EXPIRATION_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x0030;

impl safe_application::Component for MessageExpirationPolicy {
    fn component_id() -> safe_application::ComponentId {
        MESSAGE_EXPIRATION_POLICY_COMPONENT_ID
    }
}
