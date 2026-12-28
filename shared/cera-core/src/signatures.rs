//! An address's signature (DESIGN.md, "The composer": "Signatures per address from Proton"; "Settings and
//! Preferences", Accounts): read from the SDK's store, where the event loop keeps each address current and the SDK's
//! drafts read it from, and written with the request Proton's web app makes, `PUT core/v4/addresses/{id}` with the
//! address's display name and the signature (WebClients: `packages/shared/lib/api/addresses.ts` `updateAddress`,
//! `packages/account/addresses/updateAddress.ts`). The SDK has no call for it (ARCHITECTURE.md, "Using the SDK"), so
//! Cera builds the request, as it does for Proton's settings (`settings`), and keeps Proton's answer in the store at
//! once, so a draft started a moment later carries the new signature before the event loop has told of it.
//!
//! Proton keeps a signature as HTML. Cera edits it as plain text, lines and nothing else; one that holds more (a link,
//! a picture, styling written on Proton's page) is shown as it is and edited on Proton's page, so Cera never takes
//! from a signature what it cannot show.

use mail_core_common::models::Address;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use serde::Deserialize;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// One address's signature, as Proton keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressSignature {
    /// Proton's ID for the address.
    pub address_id: String,
    pub email: String,
    /// The name the address sends under, which Proton's request carries along with the signature.
    pub display_name: String,
    /// The signature as Proton keeps it, HTML; empty for none.
    pub html: String,
}

impl AddressSignature {
    /// The signature as plain lines, for the editor; none when it holds more than lines (a link, a picture, styling),
    /// which Cera does not edit.
    pub fn text(&self) -> Option<String> {
        plain_text(&self.html)
    }
}

/// What Proton answers to a change of an address: its code, and (checked on 2026-12-28 with a lab account: nothing
/// else; the SDK's own contract for the request takes no body either) possibly the address as it now stands.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Answer {
    #[serde(default)]
    address: Option<Written>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Written {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    signature: Option<String>,
}

impl OpenAccount {
    /// The addresses the account sends from, in Proton's order, each with its signature: read from the store, with no
    /// request.
    pub async fn address_signatures(&self) -> Result<Vec<AddressSignature>, MailError> {
        let tether = self.context().user_stash().connection();
        let addresses = Address::all_send_enabled(&tether).await.map_err(sdk)?;
        Ok(addresses
            .into_iter()
            .filter_map(|address| {
                Some(AddressSignature {
                    address_id: address.remote_id?.to_string(),
                    email: address.email,
                    display_name: address.display_name,
                    html: address.signature,
                })
            })
            .collect())
    }

    /// Sets the signature of the address `address_id` to `html` at Proton, and keeps Proton's answer. A signature the
    /// address has already asks Proton nothing; one change at a time per account.
    pub async fn set_address_signature(&self, address_id: &str, html: &str) -> Result<(), MailError> {
        let _one_at_a_time = self.settings_lock().lock().await;
        let now = self
            .address_signatures()
            .await?
            .into_iter()
            .find(|address| address.address_id == address_id)
            .ok_or(MailError::Unsupported("an address the account does not send from"))?;
        if now.html == html {
            return Ok(());
        }
        // The web app sends the name with the signature, so the request cannot blank the name.
        let request = HttpReq::new(Method::PUT, format!("/core/v4/addresses/{address_id}"))
            .body_json(serde_json::json!({ "DisplayName": now.display_name, "Signature": html }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Answer = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let written = answer.address.unwrap_or(Written { display_name: None, signature: None });
        let signature = written.signature.unwrap_or_else(|| html.to_owned());
        let name = written.display_name.unwrap_or(now.display_name);
        let mut tether = self.context().user_stash().connection();
        let mut stored = Address::all_send_enabled(&tether)
            .await
            .map_err(sdk)?
            .into_iter()
            .find(|address| address.remote_id.as_ref().is_some_and(|id| id.to_string() == address_id))
            .ok_or(MailError::Unsupported("an address the account does not send from"))?;
        stored.signature = signature;
        stored.display_name = name;
        tether.write_tx(async |tx| stored.save(tx).await).await.map_err(sdk)
    }
}

/// The HTML Proton keeps for the lines `text`: each line escaped, joined by line breaks. Empty text is no signature.
pub fn to_html(text: &str) -> String {
    let lines: Vec<String> = text.trim_end().lines().map(escape).collect();
    lines.join("<br>")
}

fn escape(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for character in line.trim_end().chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// The lines of the HTML `html` when it holds nothing but lines of text (text, `<br>`, bare `<div>` and `<p>` blocks,
/// the escapes `&amp;` `&lt;` `&gt;` `&quot;` `&#39;` and `&nbsp;`); none when it holds anything else, which a plain
/// editor would lose.
pub fn plain_text(html: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = html;
    let at_line_start = |out: &String| out.is_empty() || out.ends_with('\n');
    while let Some(next) = rest.chars().next() {
        if next == '<' {
            let end = rest.find('>')?;
            let tag = rest[1..end].trim().to_ascii_lowercase();
            rest = &rest[end + 1..];
            match tag.trim_end_matches('/').trim() {
                "br" => out.push('\n'),
                "div" | "p" => {
                    if !at_line_start(&out) {
                        out.push('\n');
                    }
                }
                "/div" | "/p" => {
                    if !at_line_start(&out) {
                        out.push('\n');
                    }
                }
                _ => return None,
            }
        } else if next == '&' {
            let end = rest.find(';')?;
            out.push(match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "#39" => '\'',
                "nbsp" => ' ',
                _ => return None,
            });
            rest = &rest[end + 1..];
        } else if next == '\n' || next == '\r' {
            // A newline in HTML is only a space between words.
            out.push(' ');
            rest = &rest[next.len_utf8()..];
        } else {
            out.push(next);
            rest = &rest[next.len_utf8()..];
        }
    }
    Some(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_become_html_and_back() {
        for text in ["", "Jane", "Jane\nProton", "Jane\n\nProton & Co <jane@example.com>", "a  b\nc"] {
            assert_eq!(plain_text(&to_html(text)).as_deref(), Some(text), "{text:?}");
        }
        assert_eq!(to_html("Jane\nCera"), "Jane<br>Cera");
        assert_eq!(to_html("a < b & c"), "a &lt; b &amp; c");
        assert_eq!(to_html("Jane\n\n"), "Jane", "trailing blank lines are no part of a signature");
    }

    #[test]
    fn what_protons_page_writes_as_lines_reads_as_lines() {
        assert_eq!(plain_text("<div>Jane</div><div>Proton</div>").as_deref(), Some("Jane\nProton"));
        assert_eq!(plain_text("<div>Jane</div><div><br></div><div>Proton</div>").as_deref(), Some("Jane\n\nProton"));
        assert_eq!(plain_text("Jane<br />Proton<br/>").as_deref(), Some("Jane\nProton"));
        assert_eq!(plain_text("<p>Jane</p>").as_deref(), Some("Jane"));
    }

    #[test]
    fn more_than_lines_is_not_edited_as_lines() {
        for rich in [
            "<div>Jane <a href=\"https://proton.me\">Proton</a></div>",
            "<div style=\"font-family: arial\">Jane</div>",
            "<b>Jane</b>",
            "<img src=\"cid:1\">",
            "Jane &copy; Proton",
        ] {
            assert_eq!(plain_text(rich), None, "{rich}");
        }
    }
}
