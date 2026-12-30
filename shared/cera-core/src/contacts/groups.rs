//! Contact groups as Proton's web app keeps them (`packages/contacts/hooks/useApplyGroups.tsx`, `useUpdateGroup.tsx`,
//! `packages/shared/lib/api/labels.ts` and `contacts.ts`): a group is a label of type 2 (`CONTACT_GROUP`), and it is
//! a contact's *addresses* that are in a group, each on its own. Proton keeps a group's members within the person's
//! recipient limit and refuses beyond it; the refusal comes back as Proton words it.
//!
//! Each change is one request, and its result is kept in the SDK's store at once, so the windows show it before
//! Proton's event confirms it.

use mail_contacts_api::ContactGroup as ApiContactGroup;
use mail_contacts_common::contact_group::ContactGroup;
use mail_core_common::models::{ContactEmail, ModelIdExtension as _};
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use mail_stash::params;
use mail_stash::stash::StashError;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// Proton's label type for a contact group (`LABEL_TYPE.CONTACT_GROUP`).
const CONTACT_GROUP: u8 = 2;

/// One contact group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactGroupRow {
    /// Proton's ID for it.
    pub id: String,
    pub name: String,
    /// Its colour, as Proton keeps it (`#RRGGBB`).
    pub color: String,
    /// How many addresses are in it.
    pub members: usize,
}

/// One of a contact's addresses, with the groups it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressGroups {
    pub email: String,
    /// The groups' IDs.
    pub groups: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Labelled {
    label: ApiContactGroup,
}

impl OpenAccount {
    /// Whether the account may make and fill contact groups: a paid Mail plan, as the web app asks (`hasPaidMail`).
    /// Proton refuses the rest (2027, "Cannot edit contact groups", checked 2026-12-26 with lab account A), and each
    /// refusal costs a refresh of the session, so a window offers group editing only where this says yes.
    pub async fn can_edit_contact_groups(&self) -> Result<bool, MailError> {
        Ok(self.context().user().await.map_err(sdk)?.has_paid_mail_plan())
    }

    /// The account's contact groups, in Proton's order, as the store has them: no request to Proton.
    ///
    /// While the account follows a main account open beside it (`contacts::area`), a group holding Cera's copies alone
    /// is the bond's copy of the main account's group of that name and is not listed, and the others count only the
    /// addresses shown.
    pub async fn contact_groups(&self) -> Result<Vec<ContactGroupRow>, MailError> {
        let mut rows = self.contact_groups_all().await?;
        if self.hidden_mark().is_some() {
            let mut shown = Vec::with_capacity(rows.len());
            for mut row in rows {
                let hidden = self.hidden_in_group(&row.id).await?;
                if hidden > 0 && hidden >= row.members {
                    continue;
                }
                row.members = row.members.saturating_sub(hidden);
                shown.push(row);
            }
            rows = shown;
        }
        Ok(rows)
    }

    /// Every one of the account's groups, the bond's copies of the main account's too: what the bond reads.
    pub(crate) async fn contact_groups_all(&self) -> Result<Vec<ContactGroupRow>, MailError> {
        let tether = self.context().user_stash().connection();
        let groups = ContactGroup::find("ORDER BY display_order", params![], &tether).await.map_err(sdk)?;
        let mut rows = Vec::new();
        for group in groups {
            let Some(id) = group.remote_id else { continue };
            let members = ContactEmail::count_in_contact_group(id.clone(), &tether).await.map_err(sdk)?;
            rows.push(ContactGroupRow { id: id.to_string(), name: group.name, color: group.color.into_inner(), members });
        }
        Ok(rows)
    }

    /// The contact `id`'s addresses, each with its groups, as the store has them.
    pub async fn contact_addresses(&self, id: u64) -> Result<Vec<AddressGroups>, MailError> {
        Ok(self
            .contact_emails(id)
            .await?
            .into_iter()
            .map(|email| AddressGroups {
                email: email.email.as_clear_text_str().to_owned(),
                groups: email.label_ids.iter().map(ToString::to_string).collect(),
            })
            .collect())
    }

    /// Makes a contact group (one of Proton's colours, as for labels: `places::palette`) and gives its ID.
    pub async fn create_contact_group(&self, name: &str, color: &str) -> Result<String, MailError> {
        self.needs_the_line()?;
        let body = json!({ "Name": name.trim(), "Color": color, "Type": CONTACT_GROUP });
        let request = HttpReq::new(Method::POST, "/core/v4/labels").body_json(body).map_err(sdk)?;
        let label = self.labelled(request).await?;
        Ok(label.to_string())
    }

    /// Renames or recolours the contact group `id`.
    pub async fn edit_contact_group(&self, id: &str, name: &str, color: &str) -> Result<(), MailError> {
        let body = json!({ "Name": name.trim(), "Color": color });
        let request = HttpReq::new(Method::PUT, format!("/core/v4/labels/{id}")).body_json(body).map_err(sdk)?;
        self.labelled(request).await?;
        Ok(())
    }

    /// Deletes the contact group `id`; its addresses stay, in no group.
    pub async fn delete_contact_group(&self, id: &str) -> Result<(), MailError> {
        let request = HttpReq::new(Method::DELETE, format!("/core/v4/labels/{id}"));
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        answered(response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?)?;
        let mut tether = self.context().user_stash().connection();
        let remote = id.to_owned().into();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                ContactGroup::delete_by_remote_id(remote, tx).await?;
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    /// Puts the contact `contact`'s `addresses` in the group `group`, or takes them out of it, as the web app's
    /// group menu does: only the addresses not already so are sent.
    pub async fn set_contact_group(
        &self,
        contact: u64,
        group: &str,
        addresses: &[String],
        member: bool,
    ) -> Result<(), MailError> {
        self.needs_the_line()?;
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let mut changed: Vec<ContactEmail> = self
            .contact_emails(contact)
            .await?
            .into_iter()
            .filter(|email| addresses.iter().any(|address| same(address, email.email.as_clear_text_str())))
            .filter(|email| email.label_ids.iter().any(|label| label.to_string() == group) != member)
            .collect();
        let ids: Vec<String> = changed.iter().filter_map(|email| email.remote_id.as_ref().map(ToString::to_string)).collect();
        if ids.is_empty() {
            return Ok(());
        }
        let path = if member { "/contacts/v4/contacts/emails/label" } else { "/contacts/v4/contacts/emails/unlabel" };
        let body = json!({ "LabelID": group, "ContactEmailIDs": ids });
        let request = HttpReq::new(Method::PUT, path).body_json(body).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        answered(response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?)?;

        let label = mail_contacts_api::ContactGroupId::from(group.to_owned());
        for email in &mut changed {
            if member {
                email.label_ids.push(label.clone());
            } else {
                email.label_ids.retain(|kept| kept != &label);
            }
        }
        let mut tether = self.context().user_stash().connection();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                for email in &mut changed {
                    email.save(tx).await?;
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    /// Puts every address of the contacts `contacts` in the group `group` (Add to Group for several, or a drop on a
    /// group), as the web app's group menu does for a selection: one request, with only the addresses not in it yet;
    /// none when every address is in it already. Gives the addresses that joined, each with its contact, which
    /// [`OpenAccount::remove_addresses_from_group`] takes out again (Undo).
    pub async fn add_contacts_to_group(&self, contacts: &[u64], group: &str) -> Result<Vec<(u64, String)>, MailError> {
        let mut wanted = Vec::new();
        for &contact in contacts {
            wanted.extend(self.contact_emails(contact).await?.into_iter().map(|email| (contact, email.email.as_clear_text_str().to_owned())));
        }
        self.relabel(&wanted, group, true).await
    }

    /// Takes the addresses `addresses` (each with its contact) out of the group `group`, in one request; those not in it
    /// are left as they are. Gives the addresses that left.
    pub async fn remove_addresses_from_group(&self, addresses: &[(u64, String)], group: &str) -> Result<Vec<(u64, String)>, MailError> {
        self.relabel(addresses, group, false).await
    }

    /// The addresses of `wanted` put in the group or taken out of it, those already so left out of the one request.
    pub(super) async fn relabel(&self, wanted: &[(u64, String)], group: &str, member: bool) -> Result<Vec<(u64, String)>, MailError> {
        self.needs_the_line()?;
        let mut changed: Vec<(u64, ContactEmail)> = Vec::new();
        let mut contacts: Vec<u64> = wanted.iter().map(|(contact, _)| *contact).collect();
        contacts.dedup();
        for contact in contacts {
            for email in self.contact_emails(contact).await? {
                let asked = wanted.iter().any(|(of, address)| *of == contact && address.trim().eq_ignore_ascii_case(email.email.as_clear_text_str().trim()));
                let is_member = email.label_ids.iter().any(|label| label.to_string() == group);
                if asked && is_member != member {
                    changed.push((contact, email));
                }
            }
        }
        let ids: Vec<String> = changed.iter().filter_map(|(_, email)| email.remote_id.as_ref().map(ToString::to_string)).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let path = if member { "/contacts/v4/contacts/emails/label" } else { "/contacts/v4/contacts/emails/unlabel" };
        let body = json!({ "LabelID": group, "ContactEmailIDs": ids });
        let request = HttpReq::new(Method::PUT, path).body_json(body).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        answered(response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?)?;
        let label = mail_contacts_api::ContactGroupId::from(group.to_owned());
        for (_, email) in &mut changed {
            if member {
                email.label_ids.push(label.clone());
            } else {
                email.label_ids.retain(|kept| kept != &label);
            }
        }
        let mut tether = self.context().user_stash().connection();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                for (_, email) in &mut changed {
                    email.save(tx).await?;
                }
                Ok(())
            })
            .await
            .map_err(sdk)?;
        Ok(changed.into_iter().map(|(contact, email)| (contact, email.email.as_clear_text_str().to_owned())).collect())
    }

    async fn contact_emails(&self, contact: u64) -> Result<Vec<ContactEmail>, MailError> {
        let tether = self.context().user_stash().connection();
        ContactEmail::find("WHERE local_contact_id = ? ORDER BY display_order", params![contact], &tether)
            .await
            .map_err(sdk)
    }

    /// Sends a label's creation or change, keeps Proton's answer in the store, and gives the group's ID.
    async fn labelled(&self, request: HttpReq) -> Result<mail_contacts_api::ContactGroupId, MailError> {
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let answer = answered(answer)?;
        let Labelled { label } = serde_json::from_value(answer).map_err(sdk)?;
        let id = label.id.clone();
        let mut group = ContactGroup::from(label);
        let mut tether = self.context().user_stash().connection();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                // Saved by its remote ID: a change replaces the group the store has.
                if let Some(local) = ContactGroup::remote_id_counterpart(id.clone(), tx).await? {
                    group.local_id = Some(local);
                }
                group.save(tx).await?;
                Ok(())
            })
            .await
            .map_err(sdk)?;
        Ok(id)
    }
}

/// Proton's answer, refused when its code or any of its items' codes is not success (1000, or 1001 for a batch).
fn answered(answer: Value) -> Result<Value, MailError> {
    let refused = |item: &Value| {
        let code = item["Code"].as_u64().unwrap_or(1000);
        (code != 1000 && code != 1001).then(|| Problem::Refused {
            code: u32::try_from(code).unwrap_or(u32::MAX),
            message: item["Error"].as_str().unwrap_or_default().to_owned(),
        })
    };
    if let Some(problem) = refused(&answer) {
        return Err(MailError::Proton(problem));
    }
    let items = answer["Responses"].as_array().into_iter().flatten();
    if let Some(problem) = items.filter_map(|item| refused(&item["Response"])).next() {
        return Err(MailError::Proton(problem));
    }
    Ok(answer)
}
