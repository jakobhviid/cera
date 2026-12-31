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

use mls_spec::reexports::tls_codec;

/// Wrapper over bytes representing a user unique identity id
#[derive(
    Clone,
    PartialEq,
    Eq,
    Hash,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct UserIdentifier(
    #[cfg_attr(feature = "serde", serde(with = "serde_bytes"))]
    #[tls_codec(with = "mls_spec::tlspl::bytes")]
    Vec<u8>,
);

impl std::fmt::Debug for UserIdentifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", hex::encode(&self.0))
    }
}

impl UserIdentifier {
    #[inline]
    pub fn as_ref(&self) -> UserIdentifierRef<'_> {
        UserIdentifierRef(&self.0)
    }
}

impl From<Vec<u8>> for UserIdentifier {
    #[inline]
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}

impl From<String> for UserIdentifier {
    #[inline]
    fn from(value: String) -> Self {
        Self(value.into_bytes())
    }
}

impl PartialEq<Vec<u8>> for UserIdentifier {
    fn eq(&self, other: &Vec<u8>) -> bool {
        self.0.eq(other)
    }
}

/// Wrapper over borrowed bytes representing a user unique identity id
#[derive(PartialEq, Eq, Hash)]
pub struct UserIdentifierRef<'a>(&'a [u8]);

impl<'a> From<&'a [u8]> for UserIdentifierRef<'a> {
    #[inline]
    fn from(value: &'a [u8]) -> Self {
        Self(value)
    }
}

impl<'a> From<&'a str> for UserIdentifierRef<'a> {
    #[inline]
    fn from(value: &'a str) -> Self {
        Self(value.as_bytes())
    }
}

impl UserIdentifierRef<'_> {
    #[inline]
    pub fn as_owned(&self) -> UserIdentifier {
        UserIdentifier(self.0.to_vec())
    }
}

impl std::ops::Deref for UserIdentifier {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::Deref for UserIdentifierRef<'_> {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        self.0
    }
}
