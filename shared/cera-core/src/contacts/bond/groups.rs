//! A copy's groups, by name: each address of a copy is in the follower's groups of the names its original's address is
//! in, in the main account. Groups are Proton's labels on addresses, set with the labels' own calls, one request per
//! group and way however many copies (the web app's `useApplyGroups`); a group the follower lacks is made first, in
//! the main account's colour (one request, once). Only copies are touched, never a follower's own contact, and only
//! where the follower may edit groups (a paid Mail plan: Proton refuses the rest, `can_edit_contact_groups`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::Options;
use super::record::State;
use super::run::{copies, originals};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::contacts::bond::copy_uid;

/// Each contact's (by Proton ID) addresses, folded, with the names of the groups each is in; and each group's ID and
/// colour by name. The store only.
type Memberships = HashMap<String, BTreeSet<(String, String)>>;

async fn memberships(account: &OpenAccount) -> Result<(Memberships, HashMap<String, (String, String)>), MailError> {
    let tether = account.context().user_stash().connection();
    let held: Vec<(String, String, String)> = tether
        .do_query(
            "SELECT contact_emails.remote_contact_id, contact_emails.email, contact_group.name FROM contact_email_groups \
             JOIN contact_emails ON contact_emails.local_id = contact_email_groups.local_contact_email_id \
             JOIN contact_group ON contact_group.local_id = contact_email_groups.local_contact_group_id",
            vec![],
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(contact), Ok(email), Ok(group)) = (row.get::<_, String>(0), row.get::<_, String>(1), row.get::<_, String>(2)) {
                        found.push((contact, email.trim().to_lowercase(), group));
                    }
                }
                found
            },
        )
        .await
        .map_err(sdk)?;
    let mut by_contact: Memberships = HashMap::new();
    for (contact, email, group) in held {
        by_contact.entry(contact).or_default().insert((email, group));
    }
    let groups = account.contact_groups_all().await?.into_iter().map(|group| (group.name, (group.id, group.color))).collect();
    Ok((by_contact, groups))
}

/// Puts each copy's addresses in the groups their originals' are in, by name, and takes them out of the others: one
/// request per group and way, none when they are as they should be. Gives how many addresses moved.
pub(super) async fn regroup(main: &OpenAccount, follower: &OpenAccount, state: &State, options: &Options, asked: &mut usize) -> Result<usize, MailError> {
    if !follower.can_edit_contact_groups().await? {
        return Ok(0);
    }
    let (wanted, main_groups) = memberships(main).await?;
    let (held, follower_groups) = memberships(follower).await?;
    let copies = copies(follower, &state.main).await?;
    // By group name: the addresses to put in, and those to take out, each with its copy.
    let mut adds: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
    let mut removes: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
    for original in originals(main, options).await? {
        let Some(copy) = copies.get(&copy_uid(&state.main, &original.remote_id)) else { continue };
        let want = wanted.get(&original.remote_id).cloned().unwrap_or_default();
        let have = held.get(&copy.remote_id).cloned().unwrap_or_default();
        for (email, group) in want.difference(&have) {
            adds.entry(group.clone()).or_default().push((copy.local_id, email.clone()));
        }
        for (email, group) in have.difference(&want) {
            removes.entry(group.clone()).or_default().push((copy.local_id, email.clone()));
        }
    }
    let mut moved = 0;
    for (name, addresses) in adds {
        let id = match follower_groups.get(&name) {
            Some((id, _)) => id.clone(),
            None => {
                let colour = main_groups.get(&name).map_or("#8080FF", |(_, colour)| colour.as_str());
                *asked += 1;
                follower.create_contact_group(&name, colour).await?
            }
        };
        let changed = follower.relabel(&addresses, &id, true).await?.len();
        *asked += usize::from(changed > 0);
        moved += changed;
    }
    for (name, addresses) in removes {
        let Some((id, _)) = follower_groups.get(&name) else { continue };
        let changed = follower.relabel(&addresses, id, false).await?.len();
        *asked += usize::from(changed > 0);
        moved += changed;
    }
    Ok(moved)
}
