//! The bond's backups (ROADMAP.md, "A backup first, of every account in the bond"): before anything is written, each
//! account's every contact as a `.vcf` file in Cera's data folder (`contacts-bond/backups`, readable by the person
//! alone), with every property Proton keeps (groups by name, notes, custom fields, keys and their sending
//! preferences) and each picture in the file, never a link. A picture on the web the store does not keep yet is
//! fetched once for it, through Proton's image proxy, paced, as the contacts' fill fetches one; a card the store lacks
//! too. Kept until the person removes it; Restore puts an account's contacts back as a backup has them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use super::run::{key_of, listed};
use super::{BROUGHT, FIRST_COPY_BATCH, MARK, Refusal, contacts};
use crate::contacts::vcard::{self, Property};
use crate::core::OpenAccount;
use crate::mail::MailError;

/// The folder, in Cera's data folder, where the bond's backups are written.
pub const BACKUPS: &str = "contacts-bond/backups";

/// The list of the backups made, beside them: whose each is, when, and how many contacts it holds.
const INDEX: &str = "index.json";

/// A backup of an account's contacts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub path: PathBuf,
    /// The account's Proton user ID; none for a file the list does not know (the list lost).
    pub user_id: Option<String>,
    /// The account's label when it was made.
    pub label: String,
    /// When it was made, in seconds since 1970.
    pub made: i64,
    pub contacts: usize,
    /// Every contact of the account is in it.
    pub whole: bool,
}

impl BackupFile {
    /// The line beside Restore: "Private: 400 contacts".
    pub fn line(&self) -> String {
        format!("{}: {}", self.label, contacts(self.contacts))
    }
}

/// What a backup did.
#[derive(Clone, Debug)]
pub struct BackedUp {
    pub file: BackupFile,
    /// Requests made of Proton: the cards and pictures the store did not hold.
    pub asked: usize,
    /// Pictures on the web fetched for it.
    pub pictures_fetched: usize,
    /// Pictures on the web Proton's proxy could not get, kept in the file as their link.
    pub pictures_linked: usize,
    /// Contacts that could not be read whole, by name, with why: the backup is not whole, and the bond waits.
    pub left_out: Vec<(String, String)>,
}

impl BackedUp {
    /// What the backup says when it is made: "Backed up 400 contacts of Private, with their pictures".
    pub fn line(&self) -> String {
        let mut line = format!("Backed up {} of {}, with their pictures", contacts(self.file.contacts), self.file.label);
        if self.pictures_linked > 0 {
            line.push_str(&format!(". {} could not be fetched and {} kept as a link", pictures(self.pictures_linked), if self.pictures_linked == 1 { "is" } else { "are" }));
        }
        if !self.left_out.is_empty() {
            line.push_str(&format!(". {} could not be read and {} left out", contacts(self.left_out.len()), if self.left_out.len() == 1 { "is" } else { "are" }));
        }
        line
    }
}

fn pictures(count: usize) -> String {
    if count == 1 { "1 picture".to_owned() } else { format!("{count} pictures") }
}

/// What a restore did.
#[derive(Debug, Default)]
pub struct Restored {
    /// Contacts put back as the backup has them (made again, or put in place of what they became).
    pub written: usize,
    /// Contacts already as the backup has them: nothing asked for them.
    pub unchanged: usize,
    /// Contacts the bond made since the backup (copies, contacts brought in), deleted.
    pub deleted: usize,
    pub failed: Vec<(String, String)>,
    pub asked: usize,
    pub stopped: Option<String>,
}

impl Restored {
    pub fn line(&self) -> String {
        if let Some(stopped) = &self.stopped {
            return format!("Stopped: {stopped}. Restore again to go on");
        }
        let mut parts = vec![format!("{} put back", contacts(self.written))];
        if self.deleted > 0 {
            parts.push(format!("{} Cera made since removed", contacts(self.deleted)));
        }
        if self.unchanged > 0 {
            parts.push(format!("{} as they were", contacts(self.unchanged)));
        }
        parts.join(", ")
    }
}

/// Where the backups are, for the line that says their place.
pub fn backup_place(data: &Path) -> PathBuf {
    data.join(BACKUPS)
}

fn read_index(data: &Path) -> Vec<BackupFile> {
    std::fs::read(backup_place(data).join(INDEX)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn write_index(data: &Path, index: &[BackupFile]) -> std::io::Result<()> {
    let text = serde_json::to_vec_pretty(index).map_err(std::io::Error::other)?;
    let path = backup_place(data).join(INDEX);
    let temporary = path.with_extension("json.new");
    write_private(&temporary, &text)?;
    std::fs::rename(temporary, path)
}

/// The backups in `data`, newest first: those the list knows, and any other `.vcf` file in the folder (its account
/// unknown).
pub fn backups(data: &Path) -> Vec<BackupFile> {
    let mut known: Vec<BackupFile> = read_index(data).into_iter().filter(|backup| backup.path.exists()).collect();
    let listed: HashSet<PathBuf> = known.iter().map(|backup| backup.path.clone()).collect();
    if let Ok(entries) = std::fs::read_dir(backup_place(data)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "vcf") && !listed.contains(&path) {
                let label = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let made = entry.metadata().ok().and_then(|meta| meta.modified().ok()).and_then(|at| jiff::Timestamp::try_from(at).ok()).map_or(0, |at| at.as_second());
                known.push(BackupFile { path, user_id: None, label, made, contacts: vcard::cards(&text).len(), whole: false });
            }
        }
    }
    known.sort_by_key(|backup| std::cmp::Reverse(backup.made));
    known
}

/// Removes the backup `file` (the person's Remove): its file, and its line in the list. Only a file in the backups'
/// folder is removed.
pub fn remove_backup(data: &Path, file: &BackupFile) -> std::io::Result<()> {
    let folder = backup_place(data);
    if file.path.parent() != Some(folder.as_path()) {
        return Err(std::io::Error::other("not one of the bond's backups"));
    }
    match std::fs::remove_file(&file.path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let index: Vec<BackupFile> = read_index(data).into_iter().filter(|backup| backup.path != file.path).collect();
    write_index(data, &index)
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Writes `text` as a new backup named for `label` and the time (UTC), readable by the person alone, and lists it.
fn write_backup(data: &Path, label: &str, user_id: Option<&str>, text: &str, count: usize, whole: bool) -> std::io::Result<BackupFile> {
    let folder = backup_place(data);
    std::fs::create_dir_all(&folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
    }
    let clean: String = label.chars().map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.').trim_start();
    let clean = if clean.is_empty() { "Contacts" } else { clean };
    let now = jiff::Timestamp::now();
    let when = now.strftime("%Y-%m-%d %H.%M.%S");
    let mut path = folder.join(format!("{clean} {when}.vcf"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{clean} {when} {n}.vcf"));
        n += 1;
    }
    write_private(&path, text.as_bytes())?;
    let file = BackupFile { path, user_id: user_id.map(str::to_owned), label: label.to_owned(), made: now.as_second(), contacts: count, whole };
    let mut index = read_index(data);
    index.push(file.clone());
    write_index(data, &index)?;
    Ok(file)
}

/// A picture's type, from its bytes.
fn mime_of(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        "image/vnd.microsoft.icon"
    } else {
        "image/jpeg"
    }
}

impl OpenAccount {
    /// The contact `id`'s card as a backup holds it: every property Proton keeps, each picture on the web in the file
    /// when the store keeps it (else its link, counted in `linked`), and its groups by name from the store (where
    /// Proton keeps them, on the addresses), in place of what its card says of them. The store only.
    async fn backup_card(&self, id: u64, names: &HashMap<String, String>, linked: &mut usize) -> Result<Vec<Property>, String> {
        let mut properties = self.card_properties(id).await?;
        for property in properties.iter_mut().filter(|property| matches!(property.name.as_str(), "PHOTO" | "LOGO")) {
            let value = property.unescaped();
            let value = value.trim();
            let lower = value.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) {
                continue;
            }
            match self.kept_web_picture(value).await {
                Some(bytes) => {
                    property.value = format!("data:{};base64,{}", mime_of(&bytes), base64::engine::general_purpose::STANDARD.encode(&bytes));
                    property.params.retain(|param| !param.to_ascii_uppercase().starts_with("MEDIATYPE="));
                }
                None => *linked += 1,
            }
        }
        let addresses = self.contact_addresses(id).await.map_err(|error| error.to_string())?;
        if addresses.iter().any(|address| !address.groups.is_empty()) {
            properties.retain(|property| property.name != "CATEGORIES");
            let mut categories = Vec::new();
            for address in addresses.iter().filter(|address| !address.groups.is_empty()) {
                let group = properties
                    .iter()
                    .find(|property| property.name == "EMAIL" && property.unescaped().trim().eq_ignore_ascii_case(address.email.trim()))
                    .and_then(|property| property.group.clone());
                let named: Vec<String> = address.groups.iter().filter_map(|id| names.get(id).map(|name| vcard::escape(name).replace(',', "\\,"))).collect();
                if !named.is_empty() {
                    categories.push(Property { group, name: "CATEGORIES".to_owned(), params: Vec::new(), value: named.join(",") });
                }
            }
            properties.extend(categories);
        }
        Ok(properties)
    }

    async fn group_names(&self) -> HashMap<String, String> {
        self.contact_groups_all().await.map(|groups| groups.into_iter().map(|group| (group.id, group.name)).collect()).unwrap_or_default()
    }
}

/// Backs up every contact of `account` (labelled `label`) into Cera's data folder, as the top of this file says: the
/// cards and pictures on the web the store does not keep are fetched first, `gap` between two requests (the
/// contacts' fill, which asks nothing when the store holds them all), then the file is written from the store.
pub async fn back_up(account: &OpenAccount, label: &str, gap: Duration) -> Result<BackedUp, MailError> {
    let filled = account.fill_contact_cards(gap).await?;
    let names = account.group_names().await;
    let mut linked = 0;
    let mut text = String::new();
    let mut count = 0;
    let mut left_out = Vec::new();
    for contact in listed(account).await? {
        match account.backup_card(contact.local_id, &names, &mut linked).await {
            Ok(properties) => {
                text.push_str(&vcard::write(&properties));
                text.push_str("\r\n");
                count += 1;
            }
            Err(why) => left_out.push((contact.name, why)),
        }
    }
    let file = write_backup(&account.paths().data, label, Some(&account.user_id), &text, count, left_out.is_empty())
        .map_err(|error| MailError::Sdk(format!("the backup could not be written: {error}")))?;
    Ok(BackedUp { file, asked: filled.asked, pictures_fetched: filled.pictures, pictures_linked: linked, left_out })
}

/// A backup of the contacts `ids` alone, from the store (no request): written before a few are deleted.
pub(super) async fn back_up_these(account: &OpenAccount, why: &str, ids: &[u64]) -> Result<BackupFile, MailError> {
    let names = account.group_names().await;
    let mut linked = 0;
    let mut text = String::new();
    for &id in ids {
        let properties = account.backup_card(id, &names, &mut linked).await.map_err(MailError::Sdk)?;
        text.push_str(&vcard::write(&properties));
        text.push_str("\r\n");
    }
    write_backup(&account.paths().data, why, Some(&account.user_id), &text, ids.len(), false)
        .map_err(|error| MailError::Sdk(format!("the backup could not be written: {error}")))
}

/// Puts `account`'s contacts back as the backup `file` has them: each contact of it written again (made, or put in
/// place of the one with its UID) unless the store holds it as the backup has it already, ten to a request with `gap`
/// between two, its groups set by name; then every contact the bond made in the account since (a copy, one brought
/// in) that the backup does not hold, deleted in one request. A contact the person made since is left as it is.
/// Refused while the account follows: the next copy would undo it.
pub async fn restore(account: &OpenAccount, label: &str, file: &BackupFile, gap: Duration) -> Result<Restored, MailError> {
    if account.bond_state().await?.is_some() {
        return Err(Refusal::RestoreWhileFollowing(label.to_owned()).into());
    }
    let text = std::fs::read_to_string(&file.path).map_err(|error| Refusal::Unreadable(error.to_string()))?;
    let cards: Vec<Vec<Property>> = vcard::cards(&text).into_iter().map(|raw| raw.properties).collect();
    let mut restored = Restored::default();
    let held = listed(account).await?;
    let by_uid: HashMap<String, u64> = held.iter().map(|contact| (contact.uid.clone(), contact.local_id)).collect();
    let names = account.group_names().await;
    let mut wanted: Vec<Vec<Property>> = Vec::new();
    let mut uids = HashSet::new();
    for card in cards {
        let name = card.iter().find(|property| property.name == "FN").map(Property::unescaped).unwrap_or_default();
        let Some(uid) = card.iter().find(|property| property.name == "UID").map(|property| property.unescaped().trim().to_owned()) else {
            restored.failed.push((name, "it has no UID".to_owned()));
            continue;
        };
        uids.insert(uid.clone());
        if let Some(&id) = by_uid.get(&uid) {
            let mut linked = 0;
            if let Ok(now) = account.backup_card(id, &names, &mut linked).await
                && key_of(&now, true) == key_of(&card, true)
            {
                restored.unchanged += 1;
                continue;
            }
        }
        wanted.push(card);
    }
    for (n, chunk) in wanted.chunks(FIRST_COPY_BATCH).enumerate() {
        if n > 0 {
            tokio::time::sleep(gap).await;
        }
        let labels = chunk.iter().any(|card| card.iter().any(|property| property.name == "CATEGORIES"));
        match account.overwrite(chunk, labels, &mut restored.asked).await {
            Ok(answers) => {
                for (card, answer) in chunk.iter().zip(answers) {
                    match answer {
                        Ok(_) => restored.written += 1,
                        Err(why) => {
                            let name = card.iter().find(|property| property.name == "FN").map(Property::unescaped).unwrap_or_default();
                            restored.failed.push((name, format!("Proton refused it: {why}")));
                        }
                    }
                }
            }
            Err(error) => {
                restored.stopped = Some(crate::contacts::why_stopped(&error));
                return Ok(restored);
            }
        }
    }
    let made_since: Vec<u64> = held
        .iter()
        .filter(|contact| (contact.uid.starts_with(MARK) || contact.uid.starts_with(BROUGHT)) && !uids.contains(&contact.uid))
        .map(|contact| contact.local_id)
        .collect();
    if !made_since.is_empty() {
        if restored.asked > 0 {
            tokio::time::sleep(gap).await;
        }
        if let Err(error) = account.bond_delete(&made_since, &mut restored.asked).await {
            restored.stopped = Some(crate::contacts::why_stopped(&error));
            return Ok(restored);
        }
        restored.deleted = made_since.len();
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_is_written_for_the_person_alone_listed_and_removed() {
        let folder = tempfile::tempdir().expect("a folder");
        let data = folder.path();
        let file = write_backup(data, "Private/Home", Some("user-private"), "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada\r\nEND:VCARD\r\n", 1, true).expect("written");
        assert!(file.path.starts_with(backup_place(data)), "{:?}", file.path);
        assert!(file.path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("Private Home ")), "{:?}", file.path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&file.path).expect("there").permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(backup_place(data)).expect("there").permissions().mode() & 0o777, 0o700);
        }
        let second = write_backup(data, "Work", Some("user-work"), "", 0, true).expect("written");
        let listed = backups(data);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed.iter().find(|backup| backup.path == file.path).map(BackupFile::line).as_deref(), Some("Private/Home: 1 contact"));
        // A file the list does not know is listed too, its account unknown.
        std::fs::write(backup_place(data).join("Old.vcf"), "BEGIN:VCARD\r\nFN:A\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:B\r\nEND:VCARD\r\n").expect("written");
        let unknown = backups(data).into_iter().find(|backup| backup.user_id.is_none()).expect("listed");
        assert_eq!((unknown.contacts, unknown.whole), (2, false));
        remove_backup(data, &second).expect("removed");
        assert!(!second.path.exists());
        assert_eq!(backups(data).len(), 2);
        let elsewhere = BackupFile { path: data.join("elsewhere.vcf"), ..file };
        assert!(remove_backup(data, &elsewhere).is_err(), "only the bond's own backups are removed");
    }

    #[test]
    fn a_pictures_type_is_read_from_its_bytes() {
        assert_eq!(mime_of(b"\x89PNG\r\n"), "image/png");
        assert_eq!(mime_of(&[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(mime_of(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(mime_of(b"GIF89a"), "image/gif");
    }
}
