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

use crate::{spec::Optionality, tls_codec};
use mls_spec::drafts::mls_extensions::safe_application;

/// Delivery and Read notifications are a very popular feature of instant messaging systems, but also can leak private information such as the online status of participants. Such status notifications can also consume a large amount of resources, especially in large rooms. The format for delivery notifications and read receipts is described in [draft-mahy-mimi-message-status](https://datatracker.ietf.org/doc/html/draft-mahy-mimi-message-status-00)
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
pub struct StatusNotificationPolicy {
    /// The delivery_notifications value can be set to "forbidden", "optional", or "required".
    /// If the value is set to "optional", the client uses its local configuration to determine if it should send delivery notifications in the room.
    pub delivery_notifications: Optionality,
    /// The read_receipts value can be set to "forbidden", "optional", or "required".
    /// If the value is set to "optional", the client uses its local configuration to determine if it should send read receipts in the room.
    pub read_receipts: Optionality,
}

pub type StatusNotificationPolicyData = StatusNotificationPolicy;
pub type StatusNotificationPolicyUpdate = StatusNotificationPolicy;

pub const STATUS_NOTIFICATION_POLICY_COMPONENT_ID: safe_application::ComponentId = 0x0028;

impl safe_application::Component for StatusNotificationPolicy {
    fn component_id() -> safe_application::ComponentId {
        STATUS_NOTIFICATION_POLICY_COMPONENT_ID
    }
}
