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

use crate::spec::{Optionality, RelaxedOptionality};
use crate::tls_codec;
use mimi_common::Uri;
use mls_spec::drafts::mls_extensions::safe_application;

/// Link preview policy is concerned with the safe rendering of explicit or implicit hyperlinks in the text of an instant message.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
pub struct LinkPreviewPolicy {
    /// Indicates if a message composer is expected to detect hyperlinks from text which resembles links (ex: `http://example.com`).
    pub autodetect_hyperlinks_in_text: RelaxedOptionality,
    /// Indicates if the sender of a message including a link preview
    /// (a desirable feature, but a malicious sender could generate a preview inconsistent with the actual link content) is mandatory, optional, or forbidden.
    pub send_link_previews: Optionality,
    /// Indicates if the receiver of a message generating link previews (a desirable feature, but a potential privacy concern) is mandatory, optional, or forbidden.
    pub automatic_link_previews: Optionality,
    pub link_preview_proxy_use: LinkPreviewProxy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkPreviewProxy {
    Mandatory {
        /// URI of a link preview proxy
        uri: Uri,
    },
    Optional {
        /// URI of a link preview proxy
        uri: Uri,
    },
    Forbidden,
}

impl tls_codec::Size for LinkPreviewProxy {
    fn tls_serialized_len(&self) -> usize {
        match self {
            Self::Mandatory { uri } => {
                Optionality::Required.tls_serialized_len() + uri.tls_serialized_len()
            }
            Self::Optional { uri } => {
                Optionality::Optional.tls_serialized_len() + uri.tls_serialized_len()
            }
            Self::Forbidden => Optionality::Forbidden.tls_serialized_len(),
        }
    }
}

impl tls_codec::Serialize for LinkPreviewProxy {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        Ok(match self {
            Self::Mandatory { uri } => {
                Optionality::Required.tls_serialize(writer)? + uri.tls_serialize(writer)?
            }
            Self::Optional { uri } => {
                Optionality::Optional.tls_serialize(writer)? + uri.tls_serialize(writer)?
            }
            Self::Forbidden => Optionality::Forbidden.tls_serialize(writer)?,
        })
    }
}

impl tls_codec::Deserialize for LinkPreviewProxy {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        Ok(match Optionality::tls_deserialize(bytes)? {
            Optionality::Optional => Self::Optional {
                uri: Uri::tls_deserialize(bytes)?,
            },
            Optionality::Required => Self::Mandatory {
                uri: Uri::tls_deserialize(bytes)?,
            },
            Optionality::Forbidden => Self::Forbidden,
        })
    }
}

pub type LinkPreviewPolicyData = LinkPreviewPolicy;
pub type LinkPreviewPolicyUpdate = LinkPreviewPolicy;

pub const LINK_PREVIEW_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x002B;

impl safe_application::Component for LinkPreviewPolicy {
    fn component_id() -> safe_application::ComponentId {
        LINK_PREVIEW_POLICY_COMPONENT_ID
    }
}
