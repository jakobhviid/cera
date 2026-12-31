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

pub use participant_list::{
    PARTICIPANT_LIST_COMPONENT_ID, ParticipantListData, ParticipantListUpdate, UserRolePair,
    UserindexRolePair,
};
pub use uri::Uri;
pub use user_identifier::{UserIdentifier, UserIdentifierRef};

mod participant_list;
mod uri;
mod user_identifier;

pub type RoleIndex = u32;
pub type UserIndex = u32;
