//! Share Calendar…'s words and its sheet (DESIGN.md, "Calendars, Proton's extras"): People (Proton users invited to see
//! all a calendar's events or to edit them) and Links (an address anyone can subscribe to), in the web calendar's words
//! (WebClients `CalendarShareSection.tsx`, `ShareCalendarModal.tsx`, `ShareLinkModal.tsx`, `ShareLinkSuccessModal`).
//! GNOME's dialog (`linux/cera/src/calendar/share.rs`) and the Mac's sheet (`remote::calendar_share`) say the same;
//! every request and key is `calendar::sharing`'s.

use cera_wire::calendar::{LabelAsk, PaneAct, ShareRow, ShareSection, ShareSheet, SheetChoice, SheetField};
use cera_wire::messages::Question;

use crate::calendar::{Access, LinkAccess, MOST_LINKS, MOST_PEOPLE, SharedLink, SharedWith, Sharing, Standing, UPGRADE_TO_SHARE};

pub const CLOSE: &str = "Close";
pub const OPEN_IN_BROWSER: &str = "Open in Browser";
pub const ONLY_OWN: &str = "Only a calendar of your own can be shared";

/// The dialog's and the sheet's title.
pub fn title(name: &str) -> String {
    format!("Share “{name}”")
}

/// Said where the sharing could not be read.
pub fn unread(name: &str, problem: &str) -> String {
    format!("The sharing of “{name}” could not be read: {problem}")
}

// People.
pub const PEOPLE_TITLE: &str = "Share with Proton Users";
pub const PEOPLE_ABOUT: &str = "Share your calendar with other Proton users. Enable collaboration by allowing them to add and edit events \
     in your calendar. You can modify the user permissions anytime.";
pub const ADD_PEOPLE: &str = "Add people (email addresses, separated by commas)";
pub const PERMISSIONS: &str = "Permissions";
pub const PERMISSIONS_ABOUT: &str = "You can change or remove permissions at any time.";
/// The new invitations' choices, in [`ACCESS_CHOICES`]' order.
pub const INVITE_CHOICES: [&str; 2] = ["View (see all event details)", "Edit (view, create or edit event details)"];
pub const SHARE: &str = "Share";
pub const ENTER_ADDRESS: &str = "Enter an email address";
/// What a person may do, in the order the choices show.
pub const ACCESS_CHOICES: [Access; 2] = [Access::SeeAll, Access::Edit];

/// What a screen reader calls a person's choice.
pub fn permissions_of(email: &str) -> String {
    format!("Permissions of {email}")
}

/// The most people a calendar takes, reached.
pub fn most_people() -> String {
    format!("You have reached the maximum of {MOST_PEOPLE} members per calendar")
}

/// Said once people are invited.
pub fn added_said(count: usize) -> &'static str {
    if count == 1 { "Member added" } else { "Members added" }
}

pub fn access_changed_said(email: &str) -> String {
    format!("Permissions changed for {email}")
}

/// A person's remove button: its words and what is said once done.
pub fn remove_words(standing: Standing) -> (&'static str, &'static str) {
    match standing {
        Standing::Member => ("Remove this member", "Member deleted"),
        Standing::Invited => ("Revoke this invitation", "Invitation revoked"),
        Standing::Declined => ("Delete", "Invitation deleted"),
    }
}

/// An access's name on the wire.
pub fn access_value(access: Access) -> &'static str {
    match access {
        Access::SeeAll => "see-all",
        Access::Edit => "edit",
    }
}

pub fn access_of(value: &str) -> Access {
    if value == "edit" { Access::Edit } else { Access::SeeAll }
}

// Links.
pub const LINKS_TITLE: &str = "Share with Anyone";
pub const LINKS_ABOUT: &str = "Create a link to your calendar and share it with anyone outside Proton. Only you can add or remove events.";
pub const UNLABELED: &str = "Unlabeled";
pub const COPY_LINK: &str = "Copy Link";
pub const ADD_LABEL: &str = "Add Label…";
pub const EDIT_LABEL: &str = "Edit Label…";
pub const DELETE_LINK: &str = "Delete Link…";
pub const LINK_COPIED: &str = "Link copied to clipboard";
pub const ACCESS: &str = "Access";
pub const LABEL_FIELD: &str = "Link label (optional): only you can see the label";
pub const CREATE_LINK: &str = "Create Link";
pub const LINK_CREATED: &str = "Link created and copied to the clipboard";
pub const LINK_CHOICES: [LinkAccess; 2] = [LinkAccess::Limited, LinkAccess::Full];

/// The most links a calendar takes, reached.
pub fn most_links() -> String {
    format!("You can create up to {MOST_LINKS} links per calendar")
}

/// A link's kind in its row.
pub fn link_kind(access: LinkAccess) -> &'static str {
    match access {
        LinkAccess::Full => "Full view",
        LinkAccess::Limited => "Limited view",
    }
}

pub fn link_value(access: LinkAccess) -> &'static str {
    match access {
        LinkAccess::Limited => "limited",
        LinkAccess::Full => "full",
    }
}

pub fn link_access_of(value: &str) -> LinkAccess {
    if value == "full" { LinkAccess::Full } else { LinkAccess::Limited }
}

/// What a link's holder sees, under the access chosen (`ShareLinkSuccessModal`).
pub fn link_meaning(access: LinkAccess) -> &'static str {
    match access {
        LinkAccess::Limited => {
            "Anyone with this link can see whether you’re free or busy on your calendar. They can’t see event details, \
             such as title, location, or participants."
        }
        LinkAccess::Full => {
            "Anyone with this link can see all the event details of this calendar such as title, location or \
             participants. By sharing them, you accept to grant Proton access to this calendar's encrypted information."
        }
    }
}

// A link's label.
pub const LABEL_ABOUT: &str = "Only you can see the label.";
pub const LABEL_PLACEHOLDER: &str = "Add label";
pub const CANCEL: &str = "Cancel";
pub const SAVE: &str = "Save";

/// The label's question's heading.
pub fn label_title(had: bool) -> &'static str {
    if had { "Edit Label" } else { "Add Label" }
}

/// What is said once a label changes: none where nothing was there and nothing is given.
pub fn label_said(had: bool, empty: bool) -> Option<&'static str> {
    match (had, empty) {
        (false, true) => None,
        (false, false) => Some("Label added"),
        (true, true) => Some("Label deleted"),
        (true, false) => Some("Label edited"),
    }
}

// Deleting a link.
pub const DELETE_TITLE: &str = "Delete link?";
pub const DELETE_BODY: &str = "Anyone with this link won't be able to sync or get future updates for your calendar. If you want to give \
     them access again, you will have to create a new link.";
pub const DELETE_CONFIRM: &str = "Delete Link";
pub const LINK_DELETED: &str = "Link deleted";

/// The upgrade notice in the sheet's place on a free plan, with the calendar's settings at Proton.
pub fn upgrade_sheet(session: u64, name: &str, calendar_id: &str) -> ShareSheet {
    ShareSheet {
        session,
        title: title(name),
        upgrade: Some(UPGRADE_TO_SHARE.to_owned()),
        open_in_browser: OPEN_IN_BROWSER.into(),
        link: crate::calendar::settings_page(calendar_id),
        close: CLOSE.into(),
        ..ShareSheet::default()
    }
}

fn person_row(person: &SharedWith) -> ShareRow {
    let (remove, _) = remove_words(person.standing);
    let changes = person.standing != Standing::Declined;
    ShareRow {
        key: person.id.clone(),
        title: person.email.clone(),
        under: person.status().unwrap_or_default().to_owned(),
        choices: if changes { ACCESS_CHOICES.iter().map(|access| SheetChoice { value: access_value(*access).into(), words: access.words().into() }).collect() } else { Vec::new() },
        value: if changes { access_value(person.access).into() } else { String::new() },
        choices_said: if changes { permissions_of(&person.email) } else { String::new() },
        acts: vec![PaneAct { act: "remove".into(), title: remove.into(), served: true, ..PaneAct::default() }],
        ..ShareRow::default()
    }
}

fn link_row(link: &SharedLink) -> ShareRow {
    let had = link.label.is_some();
    ShareRow {
        key: link.id.clone(),
        title: link.label.clone().unwrap_or_else(|| UNLABELED.to_owned()),
        under: link_kind(link.access).into(),
        acts: vec![
            PaneAct { act: "copy".into(), title: COPY_LINK.into(), served: !link.link.is_empty(), ..PaneAct::default() },
            PaneAct { act: "label".into(), title: if had { EDIT_LABEL } else { ADD_LABEL }.into(), served: true, ..PaneAct::default() },
            PaneAct { act: "delete".into(), title: DELETE_LINK.into(), served: true, ..PaneAct::default() },
        ],
        label: Some(LabelAsk {
            title: label_title(had).into(),
            about: LABEL_ABOUT.into(),
            placeholder: LABEL_PLACEHOLDER.into(),
            value: link.label.clone().unwrap_or_default(),
            save: SAVE.into(),
            cancel: CANCEL.into(),
        }),
        confirm: Some(Question { title: DELETE_TITLE.into(), words: DELETE_BODY.into(), confirm: DELETE_CONFIRM.into(), cancel: CANCEL.into(), destructive: true }),
        link: link.link.clone(),
        ..ShareRow::default()
    }
}

fn field(key: &str, kind: &str, title: &str) -> SheetField {
    SheetField { key: key.into(), kind: kind.into(), title: title.into(), enabled: true, ..SheetField::default() }
}

/// The sheet for the calendar `name` as `sharing` stands, `link_access` the access chosen for a new link (its meaning
/// said under it), `banner` the last refusal.
pub fn sheet(session: u64, name: &str, sharing: &Sharing, link_access: LinkAccess, banner: Option<String>) -> ShareSheet {
    let mut people = ShareSection {
        key: "people".into(),
        title: PEOPLE_TITLE.into(),
        about: PEOPLE_ABOUT.into(),
        rows: sharing.people.iter().map(person_row).collect(),
        ..ShareSection::default()
    };
    if sharing.may_invite() {
        people.fields = vec![
            SheetField { limit: 0, ..field("emails", "text", ADD_PEOPLE) },
            SheetField {
                detail: PERMISSIONS_ABOUT.into(),
                value: access_value(Access::SeeAll).into(),
                choices: ACCESS_CHOICES.iter().zip(INVITE_CHOICES).map(|(access, words)| SheetChoice { value: access_value(*access).into(), words: words.into() }).collect(),
                ..field("access", "choice", PERMISSIONS)
            },
        ];
        SHARE.clone_into(&mut people.action);
    } else {
        people.fields = vec![SheetField { value: most_people(), ..field("most", "info", "") }];
    }
    let mut links = ShareSection {
        key: "links".into(),
        title: LINKS_TITLE.into(),
        about: LINKS_ABOUT.into(),
        rows: sharing.links.iter().map(link_row).collect(),
        ..ShareSection::default()
    };
    if sharing.may_link() {
        links.fields = vec![
            SheetField {
                detail: link_meaning(link_access).into(),
                value: link_value(link_access).into(),
                choices: LINK_CHOICES.iter().map(|access| SheetChoice { value: link_value(*access).into(), words: access.words().into() }).collect(),
                ..field("link-access", "choice", ACCESS)
            },
            field("label", "text", LABEL_FIELD),
        ];
        CREATE_LINK.clone_into(&mut links.action);
    } else {
        links.fields = vec![SheetField { value: most_links(), ..field("most", "info", "") }];
    }
    ShareSheet { session, title: title(name), banner, sections: vec![people, links], close: CLOSE.into(), copied: LINK_COPIED.into(), ..ShareSheet::default() }
}

/// The addresses typed in People's field, each once: separated by commas, semicolons, spaces or lines.
pub fn addresses(typed: &str) -> Vec<String> {
    typed.split([',', ';', ' ', '\n']).map(str::trim).filter(|email| !email.is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_has_people_then_links_each_with_its_fields() {
        let sharing = Sharing {
            people: vec![SharedWith { id: "m1".into(), email: "anna@proton.me".into(), access: Access::Edit, standing: Standing::Invited }],
            links: vec![SharedLink { id: "l1".into(), access: LinkAccess::Full, label: None, link: "https://example/l1".into(), made: 0 }],
        };
        let sheet = sheet(7, "Work", &sharing, LinkAccess::Limited, None);
        assert_eq!(sheet.title, "Share “Work”");
        let keys: Vec<&str> = sheet.sections.iter().map(|section| section.key.as_str()).collect();
        assert_eq!(keys, ["people", "links"]);
        let person = &sheet.sections[0].rows[0];
        assert_eq!((person.under.as_str(), person.value.as_str()), ("Invite sent", "edit"));
        assert_eq!(person.acts[0].title, "Revoke this invitation");
        let link = &sheet.sections[1].rows[0];
        assert_eq!((link.title.as_str(), link.under.as_str()), (UNLABELED, "Full view"));
        assert_eq!(sheet.sections[1].action, CREATE_LINK);
        assert_eq!(addresses("a@x.ch, b@y.ch;c@z.ch"), ["a@x.ch", "b@y.ch", "c@z.ch"]);
    }

    #[test]
    fn a_free_plan_gets_the_upgrade_notice() {
        let sheet = upgrade_sheet(1, "Work", "c1");
        assert_eq!(sheet.upgrade.as_deref(), Some(UPGRADE_TO_SHARE));
        assert!(sheet.sections.is_empty() && sheet.link.contains("c1"));
    }
}
