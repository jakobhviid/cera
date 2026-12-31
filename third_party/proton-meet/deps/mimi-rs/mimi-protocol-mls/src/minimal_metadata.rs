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

use mls_spec::{SensitiveBytes, credential::Credential, reexports::tls_codec};

use crate::IdentifierUri;

#[derive(Debug, Clone, PartialEq, Eq, tls_codec::TlsSize, tls_codec::TlsSerialize)]
pub struct PseudonymousCredentialTBS<'a> {
    pub client_pseudonym: &'a IdentifierUri,
    pub user_pseudonym: &'a IdentifierUri,
    pub signature_public_key: &'a SensitiveBytes,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSerialize,
)]
pub struct PseudonymousCredential {
    pub client_pseudonym: IdentifierUri,
    pub user_pseudonym: IdentifierUri,
    pub signature_public_key: SensitiveBytes,
    pub identity_link_ciphertext: SensitiveBytes,
}

impl PseudonymousCredential {
    pub fn to_tbs(&self) -> PseudonymousCredentialTBS<'_> {
        PseudonymousCredentialTBS {
            client_pseudonym: &self.client_pseudonym,
            user_pseudonym: &self.user_pseudonym,
            signature_public_key: &self.signature_public_key,
        }
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSerialize,
)]
pub struct IdentityLinkTBE {
    pub pseudonymous_credential_signature: SensitiveBytes,
    pub client_credential: Credential,
}

#[derive(Debug, Clone, PartialEq, Eq, tls_codec::TlsSize, tls_codec::TlsSerialize)]
pub struct IdentityLinkTBERef<'a> {
    pub pseudonymous_credential_signature: &'a SensitiveBytes,
    pub client_credential: &'a Credential,
}
