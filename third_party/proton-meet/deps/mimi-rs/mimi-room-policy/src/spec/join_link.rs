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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinLinkPolicy {
    OnRequest {
        /// can be used by the client to request a join code
        link_requests: Uri,
    },
    Static {
        join_link: Uri,
        /// If the link will work for multiple users, multiuser is true
        multi_user: bool,
        /// The expiration field represents the time, in seconds after the start of the UNIX epoch (1-January-1970) when the link will expire
        expiration: u32,
    },
}

impl tls_codec::Size for JoinLinkPolicy {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::OnRequest { link_requests } => {
                crate::spec::bool::tls_serialized_len(&true) + link_requests.tls_serialized_len()
            }
            Self::Static {
                join_link,
                multi_user,
                expiration,
            } => {
                crate::spec::bool::tls_serialized_len(&false)
                    + join_link.tls_serialized_len()
                    + crate::spec::bool::tls_serialized_len(multi_user)
                    + expiration.tls_serialized_len()
            }
        }
    }
}

impl tls_codec::Serialize for JoinLinkPolicy {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        Ok(match self {
            Self::OnRequest { link_requests } => {
                crate::spec::bool::tls_serialize(&true, writer)?
                    + link_requests.tls_serialize(writer)?
            }
            Self::Static {
                join_link,
                multi_user,
                expiration,
            } => {
                crate::spec::bool::tls_serialize(&false, writer)?
                    + join_link.tls_serialize(writer)?
                    + crate::spec::bool::tls_serialize(multi_user, writer)?
                    + expiration.tls_serialize(writer)?
            }
        })
    }
}

impl tls_codec::Deserialize for JoinLinkPolicy {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let on_request = crate::spec::bool::tls_deserialize(bytes)?;
        Ok(if on_request {
            let link_requests = Uri::tls_deserialize(bytes)?;
            Self::OnRequest { link_requests }
        } else {
            let join_link = Uri::tls_deserialize(bytes)?;
            let multi_user = crate::spec::bool::tls_deserialize(bytes)?;
            let expiration = u32::tls_deserialize(bytes)?;
            Self::Static {
                join_link,
                multi_user,
                expiration,
            }
        })
    }
}

pub type JoinLinkPolicyData = JoinLinkPolicy;
pub type JoinLinkPolicyUpdate = JoinLinkPolicy;

pub const JOIN_LINK_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x0029;

impl safe_application::Component for JoinLinkPolicy {
    fn component_id() -> safe_application::ComponentId {
        JOIN_LINK_POLICY_COMPONENT_ID
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mls_spec::reexports::tls_codec::{Deserialize, Serialize};

    #[test]
    fn tlspl_should_roundtrip() {
        for jlp in [
            JoinLinkPolicy::OnRequest {
                link_requests: "https://im.io/join/me".to_string().into(),
            },
            JoinLinkPolicy::Static {
                join_link: "https://im.io/join/me".to_string().into(),
                multi_user: true,
                expiration: 42,
            },
        ] {
            let ser = jlp.tls_serialize_detached().unwrap();
            assert_eq!(
                jlp,
                JoinLinkPolicy::tls_deserialize(&mut ser.as_slice()).unwrap()
            );
        }
    }
}
