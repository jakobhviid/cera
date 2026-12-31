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

use crate::UTF8String;
use mimi_common::Uri;
use mls_spec::{drafts::mls_extensions::safe_application, reexports::tls_codec};

pub const ROOM_METADATA_COMPONENT_ID: safe_application::ComponentId = 0x0023;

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
pub struct RichDescription {
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub media_type: String,
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub language_tag: String,
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub description_content: String,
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
pub struct RoomMetadata {
    pub room_uri: Uri,
    pub room_name: UTF8String,
    pub room_descriptions: Vec<RichDescription>,
    /// an https URI resolving to an avatar image
    pub room_avatar: Uri,
    pub room_subject: UTF8String,
    pub room_mood: UTF8String,
}

pub type RoomMetaUpdate = RoomMetadata;

impl safe_application::Component for RoomMetadata {
    fn component_id() -> safe_application::ComponentId {
        ROOM_METADATA_COMPONENT_ID
    }
}
