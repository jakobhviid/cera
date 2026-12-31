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
use mls_spec::drafts::mls_extensions::content_advertisement::MediaType;
use mls_spec::drafts::mls_extensions::safe_application;

#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-5.3
pub struct AssetPolicy {
    /// Can be `unspecified`, indicating any location; `localProvider`, indicating that each client uploads assets to its local provider; or `hub`, indicating that all clients upload assets to the hub.
    // Using `localProvider` is RECOMMENDED.
    pub asset_upload_location: AssetUploadLocation,
    /// A list of `asset_upload_destinations` per `provider` domain name.
    // If the `asset_upload_location` is `hub`, only one `provider` matching the hub domain is present in `asset_upload_domains`.
    /// Unless `asset_upload_location` is `unspecified`, the clients verify that assets in the host part of the `url` of any MIMI content ExternalPart corresponds to an entry in `asset_upload_domains`.
    // If the `asset_upload_location` is `localProvider` the `asset_upload_domains` list is from the `provider` domain name that exactly matches the sender URI domain name.
    pub upload_domains: ProviderAssetUploadDomains,
    pub download_privacy: DownloadPrivacy,
    /// Indicates the maximum size in bytes that will be accepted.
    // These amounts could be further limited at the client according to local policy or at the upload location based on various forms of authorization and quotas.
    pub max_image: u64,
    /// Indicates the maximum size in bytes that will be accepted.
    // These amounts could be further limited at the client according to local policy or at the upload location based on various forms of authorization and quotas.
    pub max_audio: u64,
    /// Indicates the maximum size in bytes that will be accepted.
    // These amounts could be further limited at the client according to local policy or at the upload location based on various forms of authorization and quotas.
    pub max_video: u64,
    /// Indicates the maximum size in bytes that will be accepted.
    // These amounts could be further limited at the client according to local policy or at the upload location based on various forms of authorization and quotas.
    pub max_attachment: u64,
    /// list of media types (type and subtype) that are not allowed at all in the room.
    pub forbidden_media_types: Vec<MediaType>,
    pub permitted_media_types: Option<Vec<MediaType>>,
}

pub type AssetPolicyData = AssetPolicy;
pub type AssetPolicyUpdate = AssetPolicy;

pub const ASSET_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x002C;

impl safe_application::Component for AssetPolicy {
    fn component_id() -> safe_application::ComponentId {
        ASSET_POLICY_COMPONENT_ID
    }
}

#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    Hash,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-5.3
pub struct DownloadPrivacy {
    pub allowed_download_types: Vec<DownloadPrivacyType>,
    pub forbidden_download_types: Vec<DownloadPrivacyType>,
    pub default_download_type: DownloadPrivacyType,
}

#[repr(u8)]
#[fwd_comp::fwd]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-5.3
pub enum DownloadPrivacyType {
    Direct = 0x00,
    HubProxy = 0x01,
    Ohttp = 0x02,
}

#[repr(u8)]
#[fwd_comp::fwd]
/// see https://datatracker.ietf.org/doc/html/draft-ietf-mimi-room-policy-02#section-5.3
pub enum AssetUploadLocation {
    Unspecified = 0x00,
    LocalProvider = 0x01,
    Hub = 0x02,
}

#[derive(
    Default,
    Debug,
    Clone,
    Eq,
    PartialEq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
pub struct DomainName {
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub uri: String,
}

#[derive(
    Default,
    Debug,
    Clone,
    Eq,
    PartialEq,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
    tls_codec::TlsSize,
)]
pub struct ProviderAssetUploadDomains {
    pub provider: DomainName,
    pub asset_upload_destinations: Vec<DomainName>,
}
