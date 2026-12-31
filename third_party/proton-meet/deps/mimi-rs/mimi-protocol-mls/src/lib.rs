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

pub mod abuse;
pub mod components;
pub mod consent;
pub mod group_info;
pub mod key_material;
pub mod messages;
pub mod minimal_metadata;
pub mod room_state;
pub mod search;

use mls_spec::reexports::tls_codec;

pub use mimi_common::*;
pub mod reexports {
    pub use mls_spec::{self, reexports::tls_codec};
}

pub(crate) mod macros {
    macro_rules! ref_forward_tls_impl {
        ($target:ident) => {
            impl mls_spec::reexports::tls_codec::Size for &$target {
                fn tls_serialized_len(&self) -> usize {
                    (*self).tls_serialized_len()
                }
            }

            impl mls_spec::reexports::tls_codec::Serialize for &$target {
                fn tls_serialize<W: std::io::Write>(
                    &self,
                    writer: &mut W,
                ) -> Result<usize, mls_spec::reexports::tls_codec::Error> {
                    (*self).tls_serialize(writer)
                }
            }
        };
    }

    pub(crate) use ref_forward_tls_impl;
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
/// a sequence of valid UTF8 without nulls
pub struct UTF8String {
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub string: String,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(
    feature = "serde",
    derive(serde_repr::Serialize_repr, serde_repr::Deserialize_repr)
)]
#[repr(u8)]
#[non_exhaustive]
pub enum Protocol {
    #[default]
    Mls10 = mls_spec::defs::ProtocolVersion::Mls10 as u8,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IdentifierUri {
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub uri: String,
}

impl IdentifierUri {
    #[inline]
    pub const fn new(uri: String) -> Self {
        Self { uri }
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        self.uri.as_str()
    }

    pub fn as_ref(&self) -> IdentifierUriRef<'_> {
        IdentifierUriRef { uri: &self.uri }
    }
}

impl<S: Into<String>> From<S> for IdentifierUri {
    #[inline]
    fn from(value: S) -> Self {
        Self::new(value.into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, tls_codec::TlsSerialize, tls_codec::TlsSize)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct IdentifierUriRef<'a> {
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub uri: &'a str,
}

impl<'a> From<&'a str> for IdentifierUriRef<'a> {
    fn from(uri: &'a str) -> Self {
        Self { uri }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct ProtocolDirectory {
    pub key_material: String,
    pub update: String,
    pub notify: String,
    pub submit_message: String,
    pub group_info: String,
    pub request_consent: String,
    pub update_consent: String,
    pub identifier_query: String,
    pub report_abuse: String,
    pub proxy_download: String,
}
