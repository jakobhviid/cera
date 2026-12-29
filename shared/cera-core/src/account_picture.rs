//! An account's picture (DESIGN.md, "Sign-in and accounts", "An account's picture"; the order settled by the
//! maintainer, 2026-12-29): Proton accounts keep no profile picture, so wherever Cera draws the account itself
//! (Preferences, Accounts, and the top of each account's page) it shows the first of:
//!
//! 1. **A picture the person chose for the account in Cera**: kept on this computer only, in Cera's own data folder,
//!    never sent to Proton. The platform reads the file (PNG, JPEG, WebP, GIF's first frame, HEIC where its image
//!    loader reads it; never SVG, [`refused`]), cuts the largest square from its middle and scales it to [`SIDE`]
//!    pixels, and gives it here as a PNG ([`OpenAccount::choose_account_picture`]).
//! 2. **The account's domain's picture**, by the senders' sources and rules: Proton's verified logo for the account's
//!    default address (Proton's own logo for a proton.me or pm.me address, as data, never as Cera's branding), else
//!    the domain's website icon (a work domain its company's logo) as the background fill kept it
//!    (`crate::site_icons`, which searches the account's own domains first); none for a shared mail provider's
//!    domain, whose icon says nothing of the person.
//! 3. **The person's own picture**: their own contact's photo (the card at one of the account's addresses, as the
//!    store keeps it), else their own picture from Gravatar and Libravatar where the person turned those on.
//! 4. Initials, which the window draws.
//!
//! So accounts look different from each other rather than all showing the person's face. Asking costs at most Proton's
//! logo once a session and the website icon's search once (both kept, and shared with the senders' pictures), and with
//! Gravatar and Libravatar on one ask a month of Libravatar.

use std::path::PathBuf;

use sha1::Digest as _;

use crate::core::OpenAccount;
use crate::senders::{domain_of, org_domain, shared};

/// The side of a chosen picture, in pixels: the largest avatar drawn (64 points, the account's page) at twice the scale
/// and more.
pub const SIDE: u32 = 256;

/// The largest picture file read: a decoder is given no more than this, so a huge file cannot fill memory.
pub const LARGEST_SOURCE: u64 = 40_000_000;

/// The largest chosen picture kept: a 256 pixel PNG is well under it.
pub const LARGEST_KEPT: usize = 1_000_000;

/// The kinds of file Choose Picture… offers (the platform's loader may read more; SVG never).
pub const OFFERED_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif", "image/heic", "image/heif"];

/// Where an account's picture came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Chosen in Cera for this account.
    Chosen,
    /// Proton's logo for the account's address.
    Certified,
    /// The account's domain's website icon.
    Site,
    /// The person's own contact's photo.
    Contact,
    /// The person's own picture from Gravatar and Libravatar.
    Avatar,
    /// No picture: the window draws the initials.
    Initials,
}

/// The picture an account shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountPicture {
    pub image: Option<Vec<u8>>,
    pub source: Source,
}

/// The brands of an ISO media file that is a HEIF picture (HEIC, its sequences, AVIF).
const HEIF_BRANDS: &[&[u8]] = &[b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1", b"msf1", b"avif"];

/// Why a file's first bytes are not a picture Cera takes for an account, if they are not: SVG is never taken (a
/// drawing that may load what it names), and only the kinds the platform's loaders read are tried.
pub fn refused(head: &[u8]) -> Option<&'static str> {
    let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let start = text.iter().position(|byte| !byte.is_ascii_whitespace()).map_or(text, |at| &text[at..]);
    if start.starts_with(b"<") || head.starts_with(&[0x1F, 0x8B]) {
        return Some("SVG and other drawings are not taken: choose a PNG, JPEG, WebP, GIF or HEIC picture");
    }
    let heif = head.get(4..8) == Some(b"ftyp") && head.get(8..12).is_some_and(|brand| HEIF_BRANDS.contains(&brand));
    let known = head.starts_with(b"\x89PNG")
        || head.starts_with(&[0xFF, 0xD8, 0xFF])
        || head.starts_with(b"GIF8")
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP"))
        || heif;
    (!known).then_some("Not a picture Cera reads: choose a PNG, JPEG, WebP, GIF or HEIC picture")
}

impl OpenAccount {
    /// Where the account's chosen picture is kept: Cera's own data folder (not a cache: it is the person's choice),
    /// named by a hash of the account's ID.
    fn chosen_path(&self) -> PathBuf {
        let hash = hex::encode(sha1::Sha1::digest(self.user_id.as_bytes()));
        self.paths().data.join("account-pictures").join(format!("{hash}.png"))
    }

    /// The picture chosen in Cera for the account, if one is: never a request.
    pub fn chosen_account_picture(&self) -> Option<Vec<u8>> {
        std::fs::read(self.chosen_path()).ok().filter(|bytes| bytes.starts_with(b"\x89PNG"))
    }

    /// Keeps `png` as the account's picture, on this computer only: the square PNG the platform made of the file
    /// chosen ([`SIDE`] pixels a side). Refused when it is not a PNG or is larger than [`LARGEST_KEPT`].
    pub fn choose_account_picture(&self, png: &[u8]) -> Result<(), String> {
        if !png.starts_with(b"\x89PNG") {
            return Err("the picture is not a PNG".to_owned());
        }
        if png.len() > LARGEST_KEPT {
            return Err("the picture is too large".to_owned());
        }
        let path = self.chosen_path();
        let folder = path.parent().ok_or("no folder for the picture")?;
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        // Written whole beside it first, so a picture is never half kept.
        let next = path.with_extension("png.new");
        std::fs::write(&next, png).map_err(|error| error.to_string())?;
        std::fs::rename(&next, &path).map_err(|error| error.to_string())
    }

    /// Removes the picture chosen for the account; the next in the order shows.
    pub fn remove_account_picture(&self) {
        let _ = std::fs::remove_file(self.chosen_path());
    }

    /// Proton's logo for the domain `org` (its logo service, asked by domain as Proton's web app can, `getLogo`'s
    /// `Domain`): none when Proton has none, or hides sender pictures for the person. Remembered for the session beside
    /// the senders' logos, so it is asked once; not remembered when Proton could not be reached.
    async fn domain_logo(&self, org: &str, dark: bool) -> Option<Vec<u8>> {
        use mail_muon::http::HttpReqExt as _;
        let key = (format!("@{org}"), dark);
        if let Some(answer) = self.senders().logos.lock().expect("the logos").get(&key) {
            return answer.clone();
        }
        let tether = self.context().user_stash().connection();
        if mail_common::models::MailSettings::get_or_default(&tether).await.hide_sender_images {
            return None;
        }
        let mode = if dark { "dark" } else { "light" };
        let request = crate::api::get("/core/v4/images/logo", &[("Domain", org), ("Size", "64"), ("Mode", mode)]).ok()?;
        let response = request.send_with(self.context().session()).await.ok()?;
        let logo = match response.status().as_u16() {
            // As the senders' logos come: BIMI's SVG, which the window draws.
            200 => Some(response.into_body()).filter(|bytes| !bytes.is_empty()),
            // Proton has none for the domain.
            404 | 422 => None,
            _ => return None,
        };
        self.senders().logos.lock().expect("the logos").insert(key, logo.clone());
        logo
    }

    /// The account's picture, the first of the order ([module docs](self)); `dark` for the logo's look. Reads what is
    /// kept, asking Proton at most for its logo (once a session) and the domain's website icon (its search, once).
    pub async fn account_picture(&self, dark: bool) -> AccountPicture {
        if let Some(image) = self.chosen_account_picture() {
            return AccountPicture { image: Some(image), source: Source::Chosen };
        }
        let address = self.sending_addresses().await.ok().and_then(|addresses| addresses.into_iter().next()).map(|address| address.email);
        if let Some(address) = &address
            && let Some(domain) = domain_of(address)
            && let Some(org) = org_domain(&domain)
        {
            if let Some(logo) = self.domain_logo(&org, dark).await {
                return AccountPicture { image: Some(logo), source: Source::Certified };
            }
            // The person's own domain is one they know; a shared provider's says nothing of them.
            if !shared(&org)
                && let Some(icon) = self.site_icons().kept_icon(&org)
            {
                return AccountPicture { image: Some(icon), source: Source::Site };
            }
        }
        if let Some(photo) = self.own_picture().await {
            return AccountPicture { image: Some(photo), source: Source::Contact };
        }
        if let Some(address) = &address
            && let Some(picture) = self.avatars().own_picture(address).await
        {
            return AccountPicture { image: Some(picture), source: Source::Avatar };
        }
        AccountPicture { image: None, source: Source::Initials }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_kinds_a_loader_reads_are_taken_and_never_svg() {
        assert_eq!(refused(b"\x89PNG\r\n\x1a\n...."), None);
        assert_eq!(refused(&[0xFF, 0xD8, 0xFF, 0xE0]), None);
        assert_eq!(refused(b"GIF89a...."), None);
        assert_eq!(refused(b"RIFF\0\0\0\0WEBPVP8 "), None);
        assert_eq!(refused(b"\0\0\0\x18ftypheic\0\0\0\0"), None);
        assert_eq!(refused(b"\0\0\0\x18ftypmif1\0\0\0\0"), None);
        for svg in [&b"<svg xmlns=\"http://www.w3.org/2000/svg\">"[..], b"  <?xml version=\"1.0\"?>", b"\xEF\xBB\xBF<svg>", &[0x1F, 0x8B, 8, 0]] {
            assert!(refused(svg).is_some_and(|why| why.contains("SVG")), "{svg:?}");
        }
        assert!(refused(b"%PDF-1.7").is_some_and(|why| why.contains("Not a picture")));
        assert!(refused(b"").is_some());
        assert!(refused(b"\0\0\0\x18ftypisom").is_some(), "a video is not a picture");
    }
}
