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

pub mod asset;
pub mod bot;
pub mod history;
pub mod join_link;
pub mod link_preview;
pub mod logging;
pub mod message_expiration;
pub mod operational;
pub mod preauth;
pub mod rbac;
pub mod room;
pub mod status;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
#[repr(u8)]
pub enum Optionality {
    Optional = 0x00,
    Required = 0x01,
    Forbidden = 0x02,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    tls_codec::TlsSize,
    tls_codec::TlsSerialize,
    tls_codec::TlsDeserialize,
)]
#[repr(u8)]
pub enum RelaxedOptionality {
    Optional = 0x00,
    Forbidden = 0x02,
}

pub mod bool {
    use super::tls_codec;
    use tls_codec::{Deserialize as _, Serialize as _, Size as _};

    #[derive(
        Debug,
        Clone,
        Copy,
        PartialEq,
        Eq,
        tls_codec::TlsSize,
        tls_codec::TlsSerialize,
        tls_codec::TlsDeserialize,
    )]
    #[repr(u8)]
    enum Bool {
        False = 0,
        True = 1,
    }

    impl From<bool> for Bool {
        fn from(value: bool) -> Self {
            if value { Self::True } else { Self::False }
        }
    }

    impl From<Bool> for bool {
        fn from(value: Bool) -> Self {
            match value {
                Bool::False => false,
                Bool::True => true,
            }
        }
    }

    pub fn tls_serialized_len(v: &bool) -> usize {
        Bool::from(*v).tls_serialized_len()
    }

    pub fn tls_serialize<W: std::io::Write>(
        v: &bool,
        writer: &mut W,
    ) -> Result<usize, tls_codec::Error> {
        Bool::from(*v).tls_serialize(writer)
    }

    pub fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<bool, tls_codec::Error> {
        Ok(Bool::tls_deserialize(bytes)?.into())
    }
}
