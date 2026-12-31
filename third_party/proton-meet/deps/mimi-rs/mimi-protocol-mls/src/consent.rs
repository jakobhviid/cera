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

use mls_spec::{key_package::KeyPackage, reexports::tls_codec};

use crate::IdentifierUri;

#[derive(
    Debug,
    Copy,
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
pub enum ConsentOperationType {
    Cancel = 0x00,
    Request = 0x01,
    Grant = 0x02,
    Revoke = 0x03,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ConsentOperation {
    Cancel,
    Request,
    Grant {
        client_key_packages: Vec<KeyPackage>,
    },
    Revoke,
}

impl ConsentOperation {
    #[inline]
    pub const fn operation_type(&self) -> ConsentOperationType {
        match self {
            Self::Cancel => ConsentOperationType::Cancel,
            Self::Request => ConsentOperationType::Request,
            Self::Grant { .. } => ConsentOperationType::Grant,
            Self::Revoke => ConsentOperationType::Revoke,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ConsentScope {
    /// URI of requesting user
    pub requester_uri: IdentifierUri,
    /// Target user URI
    pub target_uri: IdentifierUri,
    /// If consent is only requested for a single room, the requester includes
    /// the roomId.
    pub room_id: Option<IdentifierUri>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ConsentScopeRef<'a> {
    /// URI of requesting user
    pub requester_uri: &'a IdentifierUri,
    /// Target user URI
    pub target_uri: &'a IdentifierUri,
    /// If consent is only requested for a single room, the requester includes
    /// the roomId.
    pub room_id: Option<&'a IdentifierUri>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ConsentEntry {
    /// Entry consent operation
    pub consent_operation: ConsentOperation,
    /// URI of requesting user
    pub requester_uri: IdentifierUri,
    /// Target user URI
    pub target_uri: IdentifierUri,
    /// If consent is only requested for a single room, the requester includes
    /// the roomId.
    pub room_id: Option<IdentifierUri>,
}

impl ConsentEntry {
    pub fn scope(&self) -> ConsentScopeRef<'_> {
        ConsentScopeRef {
            requester_uri: &self.requester_uri,
            target_uri: &self.target_uri,
            room_id: self.room_id.as_ref(),
        }
    }

    pub fn into_scope_operation(self) -> (ConsentOperation, ConsentScope) {
        (
            self.consent_operation,
            ConsentScope {
                requester_uri: self.requester_uri,
                target_uri: self.target_uri,
                room_id: self.room_id,
            },
        )
    }

    pub fn new(scope: ConsentScope, consent_operation: ConsentOperation) -> Self {
        Self {
            consent_operation,
            requester_uri: scope.requester_uri,
            target_uri: scope.target_uri,
            room_id: scope.room_id,
        }
    }

    #[inline]
    /// Constructs an entry requesting consent on a given `scope`.
    ///
    /// Used by one provider to request explicit consent from a target user at
    /// another provider to fetch the target's KeyPackages
    ///
    /// Note: must be used as body for a `POST /requestConsent/{targetDomain}`
    pub fn request(scope: ConsentScope) -> Self {
        Self::new(scope, ConsentOperation::Request)
    }

    /// Constructs an entry cancelling a request of consent of a given `scope`.
    ///
    /// `scope` *must* match a previous [request] entry scope.
    ///
    /// Note: must be used as body for a `POST /requestConsent/{targetDomain}`
    ///
    /// [request]: Self::request
    #[inline]
    pub fn cancel(scope: ConsentScope) -> Self {
        Self::new(scope, ConsentOperation::Cancel)
    }

    /// Constructs an entry granting key packages for the given `scope`.
    /// This can happen in response to a consent [request] or preemptively.
    ///
    /// Note: must be used a body for a `POST /updateConsent/{requesterDomain}`
    ///
    /// [request]: Self::request
    #[inline]
    pub fn grant(scope: ConsentScope, client_key_packages: Vec<KeyPackage>) -> Self {
        Self::new(
            scope,
            ConsentOperation::Grant {
                client_key_packages,
            },
        )
    }

    /// Constructs an entry granting consent for the given `scope` without
    /// key packages.
    /// This can happen in response to a consent [request] or preemptively.
    ///
    /// Note: must be used a body for a `POST /updateConsent/{requesterDomain}`
    ///
    /// [request]: Self::request
    #[inline]
    pub fn grant_bilateral(scope: ConsentScope) -> Self {
        Self::new(
            scope,
            ConsentOperation::Grant {
                client_key_packages: Vec::new(),
            },
        )
    }

    /// Constructs an entry denying key packages for the given `scope`.
    /// This can happen in response to a consent [request] or preemptively
    ///
    /// Note: must be used a body for a `POST /updateConsent/{requesterDomain}`
    ///
    /// [request]: Self::request
    #[inline]
    pub fn revoke(scope: ConsentScope) -> Self {
        Self::new(scope, ConsentOperation::Revoke)
    }
}

impl tls_codec::Size for ConsentEntry {
    fn tls_serialized_len(&self) -> usize {
        let mut size = self.consent_operation.operation_type().tls_serialized_len()
            + self.requester_uri.tls_serialized_len()
            + self.target_uri.tls_serialized_len()
            + self.room_id.tls_serialized_len();
        if let ConsentOperation::Grant {
            client_key_packages,
        } = &self.consent_operation
        {
            size += client_key_packages.tls_serialized_len();
        }
        size
    }
}

impl tls_codec::Serialize for ConsentEntry {
    fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
        let mut written = 0usize;
        written += self
            .consent_operation
            .operation_type()
            .tls_serialize(writer)?;
        written += self.requester_uri.tls_serialize(writer)?;
        written += self.target_uri.tls_serialize(writer)?;
        written += self.room_id.tls_serialize(writer)?;
        if let ConsentOperation::Grant {
            client_key_packages,
        } = &self.consent_operation
        {
            written += client_key_packages.tls_serialize(writer)?;
        }
        Ok(written)
    }
}

impl tls_codec::Deserialize for ConsentEntry {
    fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error>
    where
        Self: Sized,
    {
        let operation_discriminant = ConsentOperationType::tls_deserialize(bytes)?;
        let requester_uri = IdentifierUri::tls_deserialize(bytes)?;
        let target_uri = IdentifierUri::tls_deserialize(bytes)?;
        let room_id = Option::<IdentifierUri>::tls_deserialize(bytes)?;
        let consent_operation = match operation_discriminant {
            ConsentOperationType::Cancel => ConsentOperation::Cancel,
            ConsentOperationType::Request => ConsentOperation::Request,
            ConsentOperationType::Grant => ConsentOperation::Grant {
                client_key_packages: Vec::<KeyPackage>::tls_deserialize(bytes)?,
            },
            ConsentOperationType::Revoke => ConsentOperation::Revoke,
        };
        Ok(Self {
            consent_operation,
            requester_uri,
            target_uri,
            room_id,
        })
    }
}

crate::macros::ref_forward_tls_impl!(ConsentEntry);

#[cfg(test)]
mod tests {
    use super::*;
    use mls_spec::{
        Parsable, Serializable,
        credential::Credential,
        defs::{Capabilities, CiphersuiteId},
        group::KeyPackageLifetime,
        tree::leaf_node::{LeafNode, LeafNodeSource},
    };
    use tls_codec::Size;

    const ROOM_ID: &str = "mimi://a.example/r/clubhouse";

    fn scope(room: Option<&str>) -> ConsentScope {
        ConsentScope {
            requester_uri: "mimi://a.example/u/alice".into(),
            target_uri: "mimi://a.example/u/bob".into(),
            room_id: room.map(Into::into),
        }
    }

    #[test]
    fn request() {
        // no room
        let entry = ConsentEntry::request(scope(None));
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
        // With room
        let entry = ConsentEntry::request(scope(Some(ROOM_ID)));
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
    }

    #[test]
    fn cancel() {
        // no room
        let entry = ConsentEntry::cancel(scope(None));
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
        // With room
        let entry = ConsentEntry::cancel(scope(Some(ROOM_ID)));
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
    }

    #[test]
    fn grant() {
        let kps = vec![KeyPackage {
            version: mls_spec::defs::ProtocolVersion::Mls10,
            cipher_suite: CiphersuiteId::new_unchecked(1),
            init_key: vec![1; 11].into(),
            leaf_node: LeafNode {
                encryption_key: vec![2; 22].into(),
                signature_key: vec![3; 33].into(),
                credential: Credential::basic(Vec::new()),
                capabilities: Capabilities {
                    versions: Vec::new(),
                    ciphersuites: Vec::new(),
                    extensions: Vec::new(),
                    proposals: Vec::new(),
                    credentials: Vec::new(),
                },
                source: LeafNodeSource::KeyPackage {
                    lifetime: KeyPackageLifetime {
                        not_before: 0,
                        not_after: 1_000,
                    },
                },
                extensions: vec![],
                signature: vec![9; 99].into(),
            },
            extensions: Vec::new(),
            signature: Vec::new().into(),
        }];

        // no room
        let entry = ConsentEntry::grant(scope(None), kps.clone());
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
        // With room
        let entry = ConsentEntry::grant(scope(Some(ROOM_ID)), kps);
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
    }

    #[test]
    fn revoke() {
        // no room
        let entry = ConsentEntry::revoke(scope(None));
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
        // With room
        let entry = ConsentEntry::revoke(scope(Some(ROOM_ID)));
        let bytes = entry.to_tls_bytes().unwrap();
        assert_eq!(bytes.len(), entry.tls_serialized_len());
        let res = ConsentEntry::from_tls_bytes(&bytes).unwrap();
        assert_eq!(entry.scope(), res.scope());
        assert_eq!(entry.consent_operation, res.consent_operation);
    }
}
