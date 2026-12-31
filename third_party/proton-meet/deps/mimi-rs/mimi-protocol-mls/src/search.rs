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

use crate::IdentifierUri;
use mls_spec::reexports::tls_codec;

#[derive(
    Debug,
    Clone,
    Copy,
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
pub enum SearchIdentifierType {
    Handle = 1,
    Nick = 2,
    Email = 3,
    Phone = 4,
    PartialName = 5,
    WholeProfile = 6,
    OidcStdClaim = 7,
    VcardField = 8,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[repr(u8)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SearchIdentifier {
    #[tls_codec(discriminant = "SearchIdentifierType::Handle")]
    Handle,
    #[tls_codec(discriminant = "SearchIdentifierType::Nick")]
    Nick,
    #[tls_codec(discriminant = "SearchIdentifierType::Email")]
    Email,
    #[tls_codec(discriminant = "SearchIdentifierType::Phone")]
    Phone,
    #[tls_codec(discriminant = "SearchIdentifierType::PartialName")]
    PartialName,
    #[tls_codec(discriminant = "SearchIdentifierType::WholeProfile")]
    WholeProfile,
    #[tls_codec(discriminant = "SearchIdentifierType::OidcStdClaim")]
    OidcStdClaim {
        #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
        #[tls_codec(with = "mls_spec::tlspl::bytes")]
        claim_name: Vec<u8>,
    },
    #[tls_codec(discriminant = "SearchIdentifierType::VcardField")]
    VcardField {
        #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
        #[tls_codec(with = "mls_spec::tlspl::bytes")]
        property_name: Vec<u8>,
    },
}

impl SearchIdentifier {
    pub fn search_type_identifier(&self) -> SearchIdentifierType {
        match self {
            Self::Handle => SearchIdentifierType::Handle,
            Self::Nick => SearchIdentifierType::Nick,
            Self::Email => SearchIdentifierType::Email,
            Self::Phone => SearchIdentifierType::Phone,
            Self::PartialName => SearchIdentifierType::PartialName,
            Self::WholeProfile => SearchIdentifierType::WholeProfile,
            Self::OidcStdClaim { .. } => SearchIdentifierType::OidcStdClaim,
            Self::VcardField { .. } => SearchIdentifierType::VcardField,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct QueryElement {
    pub search_type: SearchIdentifier,
    pub search_value: String,
}

impl tls_codec::Size for QueryElement {
    fn tls_serialized_len(&self) -> usize {
        let base = self
            .search_type
            .search_type_identifier()
            .tls_serialized_len()
            + mls_spec::tlspl::string::tls_serialized_len(&self.search_value);

        match &self.search_type {
            SearchIdentifier::OidcStdClaim { claim_name } => {
                base + mls_spec::tlspl::bytes::tls_serialized_len(claim_name)
            }
            SearchIdentifier::VcardField { property_name } => {
                base + mls_spec::tlspl::bytes::tls_serialized_len(property_name)
            }
            _ => base,
        }
    }
}

impl tls_codec::Serialize for QueryElement {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        let mut written = self.search_type.tls_serialize(writer)?;
        match &self.search_type {
            SearchIdentifier::OidcStdClaim { claim_name } => {
                written += mls_spec::tlspl::bytes::tls_serialize(claim_name, writer)?;
            }
            SearchIdentifier::VcardField { property_name } => {
                written += mls_spec::tlspl::bytes::tls_serialize(property_name, writer)?;
            }
            _ => {}
        }
        written += mls_spec::tlspl::string::tls_serialize(&self.search_value, writer)?;

        Ok(written)
    }
}

crate::macros::ref_forward_tls_impl!(QueryElement);

impl tls_codec::Deserialize for QueryElement {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let search_identifier_type = SearchIdentifierType::tls_deserialize(bytes)?;

        let search_type = match search_identifier_type {
            SearchIdentifierType::Handle => SearchIdentifier::Handle,
            SearchIdentifierType::Nick => SearchIdentifier::Nick,
            SearchIdentifierType::Email => SearchIdentifier::Email,
            SearchIdentifierType::Phone => SearchIdentifier::Phone,
            SearchIdentifierType::PartialName => SearchIdentifier::PartialName,
            SearchIdentifierType::WholeProfile => SearchIdentifier::WholeProfile,
            SearchIdentifierType::OidcStdClaim => SearchIdentifier::OidcStdClaim {
                claim_name: mls_spec::tlspl::bytes::tls_deserialize(bytes)?,
            },
            SearchIdentifierType::VcardField => SearchIdentifier::VcardField {
                property_name: mls_spec::tlspl::bytes::tls_deserialize(bytes)?,
            },
        };

        let search_value = mls_spec::tlspl::string::tls_deserialize(bytes)?;

        Ok(Self {
            search_type,
            search_value,
        })
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IdentifierRequest {
    pub query_elements: Vec<QueryElement>,
}

#[derive(
    Debug,
    Clone,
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
pub enum IdentifierQueryCode {
    Success = 0,
    NotFound = 1,
    Ambiguous = 2,
    Forbidden = 3,
    UnsupportedField = 4,
}

#[derive(
    Debug,
    Clone,
    Copy,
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
pub enum FieldSource {
    OidcStdClaim = 7,
    VcardField = 8,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ProfileField {
    pub field_source: FieldSource,
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub field_name: String,
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    pub field_value: Vec<u8>,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UserProfile {
    pub stable_uri: IdentifierUri,
    pub fields: Vec<ProfileField>,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IdentifierResponse {
    pub response_code: IdentifierQueryCode,
    pub uri: Vec<IdentifierUri>,
    pub found_profiles: Vec<UserProfile>,
}
