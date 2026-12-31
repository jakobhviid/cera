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
use mimi_common::Uri;
use mls_spec::drafts::mls_extensions::safe_application;

/// Some messaging systems (for example in the health care or financial services sectors) often require mandatory logging of calls and messages. The goal of these policies is to make detection of such policies automatic, to allow clients to make appropriate local policy decisions when such policies exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoggingPolicy {
    Forbidden,
    Required {
        /// Cannot be empty. Each provider should have no more than one logging client at a time in a room.
        logging_clients: Vec<Uri>,
        /// Contains pointers to the owning provider's machine-readable logging policies
        machine_readable_policy: Option<Uri>,
        /// Contains pointers to the owning provider's human-readable logging policies
        human_readable_policy: Option<Uri>,
    },
    Optional {
        /// Can be empty. Each provider should have no more than one logging client at a time in a room.
        logging_clients: Vec<Uri>,
        /// Contains pointers to the owning provider's machine-readable logging policies
        machine_readable_policy: Option<Uri>,
        /// Contains pointers to the owning provider's human-readable logging policies
        human_readable_policy: Option<Uri>,
    },
}

impl tls_codec::Size for LoggingPolicy {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Forbidden => Optionality::Forbidden.tls_serialized_len(),
            Self::Optional {
                logging_clients,
                machine_readable_policy,
                human_readable_policy,
            } => {
                Optionality::Optional.tls_serialized_len()
                    + logging_clients.tls_serialized_len()
                    + machine_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialized_len())
                        .unwrap_or_else(|| Uri::default().tls_serialized_len())
                    + human_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialized_len())
                        .unwrap_or_else(|| Uri::default().tls_serialized_len())
                    + human_readable_policy.tls_serialized_len()
            }
            Self::Required {
                logging_clients,
                machine_readable_policy,
                human_readable_policy,
            } => {
                Optionality::Required.tls_serialized_len()
                    + logging_clients.tls_serialized_len()
                    + machine_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialized_len())
                        .unwrap_or_else(|| Uri::default().tls_serialized_len())
                    + human_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialized_len())
                        .unwrap_or_else(|| Uri::default().tls_serialized_len())
            }
        }
    }
}

impl tls_codec::Serialize for LoggingPolicy {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        Ok(match self {
            Self::Forbidden => Optionality::Forbidden.tls_serialize(writer)?,
            Self::Optional {
                logging_clients,
                machine_readable_policy,
                human_readable_policy,
            } => {
                Optionality::Optional.tls_serialize(writer)?
                    + logging_clients.tls_serialize(writer)?
                    + machine_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialize(writer))
                        .unwrap_or_else(|| Uri::default().tls_serialize(writer))?
                    + human_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialize(writer))
                        .unwrap_or_else(|| Uri::default().tls_serialize(writer))?
            }
            Self::Required {
                logging_clients,
                machine_readable_policy,
                human_readable_policy,
            } => {
                Optionality::Required.tls_serialize(writer)?
                    + logging_clients.tls_serialize(writer)?
                    + machine_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialize(writer))
                        .unwrap_or_else(|| Uri::default().tls_serialize(writer))?
                    + human_readable_policy
                        .as_ref()
                        .map(|p| p.tls_serialize(writer))
                        .unwrap_or_else(|| Uri::default().tls_serialize(writer))?
            }
        })
    }
}

impl tls_codec::Deserialize for LoggingPolicy {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let optionality = Optionality::tls_deserialize(bytes)?;
        Ok(match optionality {
            Optionality::Forbidden => Self::Forbidden,
            Optionality::Optional => {
                let logging_clients = <Vec<Uri>>::tls_deserialize(bytes)?;
                let machine_readable_policy =
                    Some(<Uri>::tls_deserialize(bytes)?).filter(|u| !u.uri.is_empty());
                let human_readable_policy =
                    Some(<Uri>::tls_deserialize(bytes)?).filter(|u| !u.uri.is_empty());
                Self::Optional {
                    logging_clients,
                    machine_readable_policy,
                    human_readable_policy,
                }
            }
            Optionality::Required => {
                let logging_clients = <Vec<Uri>>::tls_deserialize(bytes)?;
                let machine_readable_policy =
                    Some(<Uri>::tls_deserialize(bytes)?).filter(|u| !u.uri.is_empty());
                let human_readable_policy =
                    Some(<Uri>::tls_deserialize(bytes)?).filter(|u| !u.uri.is_empty());
                Self::Required {
                    logging_clients,
                    machine_readable_policy,
                    human_readable_policy,
                }
            }
        })
    }
}

pub type LoggingPolicyData = LoggingPolicy;
pub type LoggingPolicyUpdate = LoggingPolicy;

pub const LOGGING_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x002D;

impl safe_application::Component for LoggingPolicy {
    fn component_id() -> safe_application::ComponentId {
        LOGGING_POLICY_COMPONENT_ID
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mls_spec::reexports::tls_codec::{Deserialize, Serialize};

    #[test]
    fn tlspl_should_roundtrip() {
        for lp in [
            LoggingPolicy::Forbidden,
            LoggingPolicy::Optional {
                logging_clients: vec![
                    "https://im.io/vc".to_string().into(),
                    "https://mi.io/vc".to_string().into(),
                ],
                machine_readable_policy: Some("https://im.io/m/policy.txt".to_string().into()),
                human_readable_policy: Some("https://im.io/h/policy.txt".to_string().into()),
            },
            LoggingPolicy::Optional {
                logging_clients: vec![],
                machine_readable_policy: None,
                human_readable_policy: None,
            },
            LoggingPolicy::Required {
                logging_clients: vec![
                    "https://im.io/vc".to_string().into(),
                    "https://mi.io/vc".to_string().into(),
                ],
                machine_readable_policy: Some("https://im.io/m/policy.txt".to_string().into()),
                human_readable_policy: Some("https://im.io/h/policy.txt".to_string().into()),
            },
            LoggingPolicy::Required {
                logging_clients: vec!["https://im.io/vc".to_string().into()],
                machine_readable_policy: None,
                human_readable_policy: None,
            },
        ] {
            let ser = lp.tls_serialize_detached().unwrap();
            assert_eq!(
                lp,
                LoggingPolicy::tls_deserialize(&mut ser.as_slice()).unwrap()
            );
        }
    }
}
