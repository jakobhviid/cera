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
use mimi_common::{RoleIndex, Uri};
use mls_spec::drafts::mls_extensions::safe_application;

/// There are several types of chat bot in instant messaging systems, some of which only interact with.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
pub struct BotPolicy {
    pub allowed_bots: Vec<Bot>,
}

pub type BotPolicyData = BotPolicy;

pub type BotPolicyUpdate = BotPolicy;
pub const BOT_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x002F;

impl safe_application::Component for BotPolicy {
    fn component_id() -> safe_application::ComponentId {
        BOT_POLICY_COMPONENT_ID
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
pub struct Bot {
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub name: String,
    #[tls_codec(with = "mls_spec::tlspl::string")]
    pub description: String,
    pub homepage: Uri,
    /// If true has a `bot_role_index` of 0 and the bot would not act as a participant;
    /// it would have access to the contents of the room only with another client operated by a (presumably human) user.
    #[tls_codec(with = "crate::spec::bool")]
    pub local_client_bot: bool,
    /// Indicates the role index in which the bot operates; this controls the capabilities of the bot.
    /// A `bot_role_index` of zero indicates that the bot is not an active participant in the room.
    pub bot_role_index: RoleIndex,
    /// If can_target_message_in_group is true it indicates that the chat bot can send an MLS [targeted message](https://datatracker.ietf.org/doc/html/draft-robert-mls-targeted-messages-00)
    /// or use a different conversation or out-of-band channel to send a message to specific individual users in the room.
    #[tls_codec(with = "crate::spec::bool")]
    pub can_target_message_in_group: bool,
    /// If per_user_content is true, the chat bot is allowed to send messages with distinct content
    /// to each member. (For example a poker bot could deal a different hand to each user in a chat).
    #[tls_codec(with = "crate::spec::bool")]
    pub per_user_content: bool,
}
