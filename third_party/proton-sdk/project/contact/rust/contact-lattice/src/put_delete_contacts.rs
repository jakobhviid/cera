use std::borrow::Cow;

use crate::{CONTACTS_V4, ContactId};
use lattice::{LtContract, LtNoQueryParams, LtSlimAPIJSON};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PutDeleteContactsRequest {
    /// The list of contact IDs to delete.
    #[serde(rename = "IDs")]
    pub ids: Vec<ContactId>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[cfg_attr(feature = "mocks", derive(Serialize))]
#[serde(rename_all = "PascalCase")]
pub struct PutDeleteContactsResponse {
    /// List of responses.
    pub responses: Vec<PutDeleteContactResponse>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[cfg_attr(feature = "mocks", derive(Serialize))]
#[serde(rename_all = "PascalCase")]
pub struct PutDeleteContactResponse {
    pub response: PutDeleteContactResult,
    /// Remote ID of the contact.
    #[serde(rename = "ID")]
    pub id: ContactId,
}

/// One contact's answer. Proton answers a contact deleted with its code alone (`{"Code": 1000}`), and adds the error
/// and its details only for one it could not delete, so both may be missing.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[cfg_attr(feature = "mocks", derive(Serialize))]
#[serde(rename_all = "PascalCase")]
pub struct PutDeleteContactResult {
    pub code: u32,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub details: serde_json::Value,
}

impl LtContract for PutDeleteContactsRequest {
    type Response = LtSlimAPIJSON<PutDeleteContactsResponse>;
    type Body<'b> = LtSlimAPIJSON<&'b Self>;
    type Query<'q> = LtNoQueryParams;

    fn path<'a>(&'a self) -> Result<std::borrow::Cow<'a, str>, lattice::LatticeError> {
        Ok(Cow::Owned(format!("{CONTACTS_V4}/delete")))
    }

    fn method<'a>(&'a self) -> Result<lattice::Method<Self::Body<'a>>, lattice::LatticeError> {
        Ok(lattice::Method::Put(LtSlimAPIJSON(self)))
    }
}

#[cfg(feature = "mocks")]
impl PutDeleteContactsRequest {
    pub fn mock() -> wiremock::MockBuilder {
        use wiremock::matchers::*;
        wiremock::Mock::given(method("PUT")).and(path(format!("api{CONTACTS_V4}/delete")))
    }
}
