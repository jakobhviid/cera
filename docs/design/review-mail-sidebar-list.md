# Review: the GNOME Mail window's sidebar and list

A design review of the first built piece of Cera's GNOME Mail window, at `develop` 8199fd8 (2026-12-26): the code in
`linux/cera/src/mail_window.rs`, `sidebar.rs` and `message_list.rs`, and two screenshots from the GNOME 50 VM at
1280x800 with the lab accounts (`Default/review/cera/cera-mail-merged-inbox.png`, `cera-mail-account-section.png`).
Read against DESIGN.md, `docs/design/gnome.md` and `docs/parity.md`.

What is already recorded as not done (Favorites, context menus, Categories, search and filter, New Message, hover
actions, label chips, expiring and snoozed marks, the reading pane, Cera's icons) is not repeated, except where this
review says how it should look.

**Priorities:** Must (wrong, or breaks the HIG or DESIGN.md), Should (clearly better, do before the first beta),
Could (polish). **Where:** "code" or "DESIGN.md" (a design change, with its parity row where one exists).
"Checked" means read in a source this session; "unverified" means not.

## Top findings

1. **S1** Must: the sidebar says "All Drafts" and "All Sent", the SDK's stored names. In a merged sidebar "All"
   reads as "all accounts".
2. **S2** Must: choosing Inbox ▸ Jane Doe titles the list "Jane Doe" and drops "Inbox".
3. **S3** Must: account sections are drawn as tree rows (bold, a leading arrow, keyboard focus) instead of section
   headers; they misalign by account.
4. **S4** Must: per-account rows under a merged place lose their indent and icon, so they read as siblings.
5. **H1** Must: the list stretches to 960 px. Build the three-pane frame now, so rows are tuned at their real width
   (about 400 px).
6. **H2** Must: the main menu has no About Cera (HIG; DESIGN.md principle 10 puts the non-affiliation notice there).
7. **L1** Should: the row's marks are all on the sender line; gnome.md puts them on the subject line, and the bare
   conversation count reads as an unread count.
8. **L5** Should: avatars. The SDK gives Proton's own avatar data, and with no preview they are the only scanning aid
   left.

## 1. The sidebar

**S1. "All Drafts" and "All Sent"** (Must, code)
- Seen: the merged places read Inbox, All Drafts, All Sent, Starred, and so on.
- Why: the names come from the SDK's store (`v001_proton_mail_default_labels.rs`: "All Drafts", "All Sent"). The SDK
  picks All Drafts or Drafts, All Sent or Sent, by Proton's "show moved" setting (`mail-common/src/sidebar.rs`,
  checked). The place is right; the name is internal. In Cera, "All" is the merged view's word ("All Accounts"),
  so two rows look merged and the rest do not.
- Change: name system places from `Kind` in Cera's own strings: Inbox, Snoozed, Scheduled, Drafts, Sent, Starred,
  Archive, Spam, Trash, and All Mail or Almost All Mail. This also makes them translatable. Whether Proton's own apps
  show "Drafts" for All Drafts is unverified; DESIGN.md already says Drafts and Sent.

**S2. A per-account row loses its place** (Must, code)
- Seen in the code: `Entry::selected` gives the child row's name as the title, so Inbox ▸ Jane Doe shows "Jane Doe"
  with no subtitle.
- Change: title is the place ("Inbox"), subtitle the account's label ("Jane Doe"), with the count as in H3.

**S3. Account sections as section headers, not rows** (Must, code)
- Seen: "Jane Doe" is a bold row with a leading arrow, indented like a place. "John Smith", with no folders or
  labels, has no arrow and sits 20 px further left in the first screenshot, but lines up with Jane Doe in the second.
  Heading rows are not selectable but still take keyboard focus, so Down stops on rows that do nothing.
- Why: libadwaita 1.9's `AdwSidebar` draws a section title as a `.header` with a full-colour `.heading` label, 12 px
  from the list's edge, not as a row (`adw-sidebar.c`, `create_header`, checked). GNOME 50's apps will look like that.
- Change, as gnome.md already plans: GTK 4.12 sections. Make the root a `GtkFlattenListModel` (a `GtkSectionModel`)
  of one model per section: the places, then each account's folders and labels. Draw headers with the list view's
  header factory. libadwaita already styles `listview > header` as `.heading` with 18 px top and 6 px bottom padding
  (`_lists.scss`, checked); give the label `margin-start: 10px` to land at AdwSidebar's 12 px. The places section has
  no header, as AdwSidebar's first untitled section.
- Collapse: a flat button at the header's end with `pan-down-symbolic` (open) or `pan-end-symbolic` (closed),
  `.dimmed`, shown on hover and keyboard focus, and always while closed. Its accessible label is "Collapse Jane Doe"
  or "Expand Jane Doe". Closing hides the section's model (a `GtkFilterListModel` that filters everything out).
  Fractal's sidebar works the same way: a dim section label with a trailing arrow
  (`src/session_view/sidebar/section_row.blp`, checked).
- While closed, the header shows the section's unread total at its end, dim and numeric, as Fractal shows a closed
  section's count.
- An account with no folders or labels keeps its header (the home of New Folder…, New Label… and, later, the
  account's problem), with no collapse button.
- Title style: full-colour `.heading` as AdwSidebar, not Fractal's `.dimmed`. libadwaita's own widget wins.

**S4. Per-account rows under a merged place** (Must, code)
- Seen: under Inbox, "Jane Doe 8" and "John Smith 13" start at about x=34, left of "Inbox" at x=62, with no icon.
  They read as siblings of Inbox, or as more account headings.
- Expected from the code: two 16 px indents plus `treeexpander`'s 4 px spacing, then the Inbox icon, which puts the
  icon under the parent's label. The code sets the icon, so the cause was not found here. Check with the GTK
  Inspector (Ctrl+Shift+D) on the VM; a widget recycled between a heading row and a child row is the first suspect.
- Change: the child's icon starts under the parent's label, and the child's label is regular weight. This is Apple
  Mail's All Inboxes look (Apple Mail's exact metrics unverified).

**S5. The arrows on merged places** (Should, code)
- Seen: a column of eight arrows down the left edge. Together with the account rows' arrows it reads as a file tree,
  not a mail sidebar.
- Answer to the question: keep a disclosure on every merged place. A place-by-place rule is harder to learn, and the
  keys must reach every one (GtkTreeExpander binds `+`, `-`, Shift+Left and Shift+Right, Ctrl+Space, checked in GTK's
  docs). But make it quiet: the arrow is invisible until its row is hovered or holds keyboard focus, and stays
  visible while open. That is the source-list habit of the Mac's sidebars; whether Mail on macOS 26 hides item
  disclosures until hover is unverified.
- How: CSS on the sidebar only. `expander { opacity: 0 }`; `row:hover expander, row:focus-within expander,
  expander:checked { opacity: .7 }`; `expander:hover { opacity: 1 }`. The .7 and 1 are libadwaita's own values for
  `AdwExpanderRow`'s arrow (`_expanders.scss`, checked). Use opacity, not a hidden widget, so the icons never shift.
  `hide-expander` would also keep the space (`gtktreeexpander.c` indents for the icon when it is hidden, checked),
  but it cannot be driven from CSS.
- On touch there is no hover. Show the arrows always when the last input was touch, or accept a long press and the
  context menu there.

**S6. Counts** (Should, DESIGN.md "The sidebar" Counts and the code)
- Seen: Inbox 21 with Jane Doe 8 and John Smith 13 under it; All Mail 21.
- Change: a merged place shows its total only while closed. Open, the children carry the counts, as Fractal shows a
  section's count only while it is closed (`section_row.blp`, checked). No count on All Mail or Almost All Mail: it
  repeats the Inbox and every folder, and a calm sidebar has one number per thing. Drafts and Scheduled keep their
  total counts, as designed.

**S7. Folder colours, label dots, folder state** (Should, code)
- Folder colours: the SDK gives each folder's colour, `None` when the person turned folder colours off at Proton
  (`CustomFolderDestination`'s doc, checked). The code always draws a grey `folder-symbolic`. Tint the icon with the
  colour, as DESIGN.md says.
- Dots: the label dot is a "●" glyph in Pango markup, so its size and position follow the font. Draw a 10 px circle
  widget (`min-width: 10px; min-height: 10px; border-radius: 50%`) centred in the 16 px icon slot, with one CSS class
  per Proton colour. `places::palette()` lists all twenty, so the CSS can be generated once, checked for contrast in
  light and dark as principle 1 asks.
- Folder state: whether a folder is open is Proton's state. `CustomFolder.expanded` is read, and
  `Sidebar::expand_folder` and `collapse_folder` queue it to Proton (SDK, checked). The code opens every folder at
  first and remembers locally. Read and write Proton's flag instead (principle 4: a setting Proton keeps is read
  from and written to Proton). Account sections stay a local view, as designed.

**S8. Places that appear only when they hold mail** (Should, DESIGN.md "The sidebar" Places, parity "Merged
places", and the code)
- Proton's rule, in the SDK's sidebar: Scheduled, Outbox and Snoozed are listed only while they are not empty
  (`mail-common/src/sidebar.rs`, checked). Cera follows that for Snoozed and Scheduled, which is right, but DESIGN.md
  lists them as always there.
- `places::merged`'s order has no `Outbox`, so an account's queued or failed sends never get a sidebar row.
- Change: DESIGN.md says "Snoozed, Scheduled and Outbox show while they hold mail, as in Proton's apps", and decides
  Outbox's place (after Drafts). Code adds `Kind::Outbox` to the order.

**S9. Icons** (Could, code; Cera's own icons are recorded)
- When choosing Cera's set, avoid icons that clash with actions to come. Inbox uses `mail-unread-symbolic` and All
  Mail `mail-read-symbolic`, which are also the natural icons for Mark as Unread and Mark as Read in the hover
  actions and the toolbar. Places want tray and stack shapes (an inbox tray, an archive box, a stack for All Mail),
  not message states.

**Folders and Labels inside an account** (Could, DESIGN.md wording only)
- DESIGN.md names **Folders** and **Labels** within each account; the build lists folders, then labels, without
  sub-headings. Keep it that way. A folder icon and a dot already tell them apart, and two header levels in one
  sidebar is heavy. Proton's web app uses headings (unverified for its current version). Say in DESIGN.md that they
  are groups with no headings, New Folder… and New Label… living in the section header's menu.

## 2. The list

**L1. Where the marks go, and the conversation count** (Should, code; matches gnome.md)
- Seen: the sender line carries the count ("2"), the account, the paperclip and the time; the subject line carries
  nothing. The bare "2" before "Jane Doe" reads as an unread count, or as part of the account's name.
- Change, as gnome.md 3.1 already says:
  - Top line: sender (hexpand, ellipsized), then the account label, then the time.
  - Second line: subject (hexpand, ellipsized), then the marks in a fixed order: attachment, expiring, snoozed or
    scheduled, count, star. Icons 16 px, 6 px apart.
- The count as Geary draws it: a pill with `background: alpha(currentColor, .15)`, `padding: 1px 6px`,
  `min-width: 1.5em`, `border-radius: 999px`, `.caption`, `.numeric` (Geary's `ui/style.css` and
  `conversation-list-row.ui`, checked). It is then plainly a count of messages, and it lines up with the star.

**L2. Time** (Should, code)
- `when()` hard-codes `%H:%M`. DESIGN.md says the desktop's clock format: read `clock-format` ("12h" or "24h"; key name unverified here) from
  `org.gnome.desktop.interface`, through the Settings portal when sandboxed, and follow its changes.
- gnome.md's steps are "14:05", "Tue", "25 Dec". The code skips the weekday. Use: today the time; yesterday
  "Yesterday"; within six days the weekday; this year "25 Dec"; older the locale's date.
- Style `.caption`, `.numeric`, `.dimmed`, not body size. Geary's date is 0.85em at 0.7 opacity (checked). Set
  `valign: baseline-center` on the top line's children (GTK 4.12) so the smaller time sits on the sender's baseline.
- Bold never applies to the time.

**L3. Account label** (Should, DESIGN.md "Accounts", and code `model::shown_name`)
- Seen: "John Smith" at the end of a row from "Jane Doe". In the lab both are people's names, so the label reads as a
  second correspondent. For real people it is worse: one person's two accounts usually share a display name, and
  `shown_name` defaults the label to the display name, so both rows say the same.
- Change: the label defaults to the account's primary address until the person names it ("Work") in Preferences.
  Say so in DESIGN.md "Accounts". In the row: `.caption`, `.dimmed`, `max-width-chars: 18`, ellipsized in the
  middle, so a long address keeps its domain.

**L4. Unread weight and hierarchy** (Should, code; DESIGN.md unchanged)
- Seen: every row is unread (invitations), so both lines of every row are bold: a wall of bold with no hierarchy.
- Keep bold on both lines for unread. It is GNOME's own mail precedent (Geary bolds participants and subject,
  `ui/style.css`, checked) and DESIGN.md's rule. Restore hierarchy elsewhere:
  - The meta goes to caption and dimmed (L1, L2, L3).
  - Read rows: sender and subject regular, the subject full colour.
- Could, if the bold wall still tires on a real inbox: bold only the sender, and dim read subjects. That is closer to
  Apple Mail's balance and still not colour alone. It changes DESIGN.md's "unread is bold" wording, so try it on the
  VM side by side before deciding.

**L5. Avatars** (Should, DESIGN.md "The list" and parity "Row marks")
- With no body preview, a row has two lines of text and nothing to catch the eye. Proton's own list has an avatar.
  The SDK gives `avatar: AvatarInformation { text, color }` on every message and conversation, and on the sender
  `display_sender_image` and `bimi_selector` (`mail-uniffi`, checked).
- Change: an `AdwAvatar` of 32 px at the row's start, 12 px before the text, vertically centred, initials from the
  sender's name. A picture only where Proton's sender-images setting is on, fetched through Proton's proxy as gnome.md
  already says for message heads. Use AdwAvatar's own colours, not Proton's hex, so it matches GNOME.
- Later, the avatar is where a click selects (Proton's web app and Gmail), alongside GNOME's selection mode.

**L6. Invitations and attachments** (Should, DESIGN.md "The list" row marks, and the code)
- Seen: every invitation shows a paperclip, because the invitation's `.ics` is an attachment. In an inbox full of
  invitations the paperclip says nothing.
- The SDK can tell: each attachment's `mime_type.category` (`Calendar`, `Key`, `Pdf` and so on) and `is_listable`,
  which Proton documents as "whether an attachment should be visible on the message/conversation list"
  (`mail-common/src/datatypes.rs`, checked).
- Change: the paperclip only for an attachment that is not an invitation or a key. A calendar mark for a message
  that carries an invitation, with the tooltip "Invitation". The Adwaita icon name is unverified; Cera's own set may
  need one. Could, later: Proton's attachment chips (name and type icon) under the subject for listable files, in
  the same row as the label chips.

**L7. "Me"** (Could, DESIGN.md)
- "John Smith, Jane Doe" lists the account's own owner as a correspondent. Gmail and Apple Mail write "me". Whether
  Proton's web app does is unverified. With merged accounts, "me" stands for any of the person's open accounts.

**L8. Spacing** (Could, code)
- Rows today: 6 px margins and 3 px between lines, about 53 px tall. Use 8 px above and below and 2 px between lines
  (Geary: `padding: 8px 10px`, `spacing: 2`, checked). With the avatar, rows come to about 58 px, still two lines.
  No separators and no date headings: neither Geary nor Apple Mail has them, and `.navigation-sidebar` rows are
  separated by their own rounding.

## 3. Header bars and the window frame

**H1. Build the three-pane frame now** (Must, code; DESIGN.md already has it)
- Seen: the list fills 960 px. Subjects run 700 px long, the marks sit far from the text, and every density choice
  is being judged at a width the list will never have.
- Change: gnome.md's frame now, before the reading pane exists. An `AdwOverlaySplitView` holds the sidebar; its
  content is an `AdwNavigationSplitView` of the list and a pane showing `AdwStatusPage` "No Message Selected"
  (gnome.md 2.4). Breakpoints 1000sp and 700sp replace today's 640sp, with the sidebar toggle
  (`sidebar-show-symbolic`, F9) at the list header's start when the sidebar overlays.
- Widths to try (unverified, check at 1280 and 1920): sidebar 220 to 280 (today 280 to 380; its longest name is
  "Almost All Mail" plus a count), list 320 to 440 with `sidebar-width-fraction` 0.4.
- libadwaita gives a sidebar pane inside a content pane the secondary sidebar colour by itself (`_sidebars.scss`,
  "Middle pane in three-pane setups", checked). So the list keeps `.navigation-sidebar` and needs no CSS of its own.

**H2. The main menu** (Must, code)
- Seen: one item, Add Account….
- The HIG: Preferences, Keyboard Shortcuts, Help and About <App> are the standard items, grouped at the menu's end,
  and every primary menu has About (HIG, Menus, checked). DESIGN.md principle 10 puts the non-affiliation notice in
  About.
- Change: three sections. New Window and Add Account…; Preferences, Keyboard Shortcuts and About Cera; Quit (gnome.md
  5 keeps Quit on purpose). Items appear as their dialogs are built, About first.

**H3. The list's title and subtitle** (Should, DESIGN.md "The list" Header)
- Seen: "Inbox" over "All Accounts". The merged Inbox is the default view, so the design's unread count never shows
  where people look most.
- Change: the subtitle carries both the scope and the count, in sentence case: merged "All Accounts, 21 unread"; one
  account's place in a merged sidebar "Jane Doe, 8 unread"; with one account "21 unread"; nothing unread drops the
  count part. The title stays the place's name (S2).

**H4. Search: the documents disagree** (Must, DESIGN.md or gnome.md and parity)
- DESIGN.md "The list" and parity row "A search field always shown in every window" say a permanent field. gnome.md
  ("Search is hidden until asked", HIG Search) and parity row "Search: server search…" say a search bar on Ctrl+F.
  Settle it before the list header is built.
- Recommendation: DESIGN.md's permanent field, a `GtkSearchEntry` at the top of the list pane. Search is a mail
  app's main way in, Geary keeps its field visible (unverified for its GTK 4 version), and keyboard first wants Ctrl+F and type-to-search either way.
  Then correct gnome.md section 5 and the parity row.

**Kept as built:** "Cera Mail" as the sidebar's title and the window's title; the close button only on the content
header; a flat header bar over the list.

## 4. HIG and what would look dated

**G1. `dim-label`** (Should, code)
- Deprecated since libadwaita 1.7. Use `.dimmed`, which is the same (style classes page, checked). Both
  `sidebar.rs` and `message_list.rs` use the old name; gnome.md already says `.dimmed`.

**G2. Heading rows in the focus chain** (Must, code; fixed by S3)
- Arrow keys stop on account headings that cannot be selected. Section headers are outside the focus chain, and
  their collapse button is reachable by Tab.

**G3. Opening a list on every arrow press** (Could, code)
- The sidebar opens a place's feed on each selection change, so holding Down through ten places opens and closes ten
  feeds. Wait about 150 ms after a keyboard selection before opening (no wait for a click). The list shows at once
  from the store, and Proton is not asked for pages nobody looks at (PRINCIPLES.md, 13).

**G4. What would look dated next to GNOME 50's apps**
- The leading arrows and bold tree-row headings (S3, S5): GNOME 50's sidebars are flat lists with quiet section
  titles.
- Full-width two-line rows with meta in body size (H1, L1, L2).
- Text glyphs as colour dots (S7).
The rest already follows GNOME: `.navigation-sidebar`, the split view, `AdwWindowTitle`, the banner, status pages.

## Changes to DESIGN.md this review asks for

- "The sidebar": Snoozed, Scheduled and Outbox show while they hold mail (S8). A merged place's count only while
  closed, and no count on All Mail (S6). Folders and labels grouped without headings (Could).
- "Accounts": the label defaults to the primary address (L3).
- "The list": the subtitle carries scope and count (H3); an avatar at the row's start (L5); an invitation mark, the
  paperclip only for files (L6); "me" if taken (L7). Update parity's "Row marks" row with the same.
- Search: settle permanent field or search bar across DESIGN.md, gnome.md and parity (H4).

## Sources

- GNOME HIG: [Menus](https://developer.gnome.org/hig/patterns/controls/menus.html) (standard items, About in every
  primary menu), [Sidebars](https://developer.gnome.org/hig/patterns/nav/sidebars.html) (silent on nesting, headings
  and counts).
- libadwaita (main branch, read 2026-12-26): [style classes](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/style-classes.html)
  (`.dimmed` since 1.7, `.dim-label` deprecated), [adaptive layouts](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/adaptive-layouts.html)
  (triple pane), `src/stylesheet/widgets/_sidebars.scss` (navigation-sidebar rows 36 px, `margin: 0 6px 2px`;
  AdwSidebar rows `padding: 3px 14px`; the middle pane's secondary sidebar colour), `_lists.scss` (`listview >
  header`), `_expanders.scss`, `src/adw-sidebar.c` (section headers).
- GTK: [GtkTreeExpander](https://docs.gtk.org/gtk4/class.TreeExpander.html) (keys, `hide-expander`),
  `gtk/gtktreeexpander.c` (indent nodes).
- Fractal: `src/session_view/sidebar/section_row.blp`, `room_row.blp`, `mod.blp` (section headers with a trailing
  arrow, counts only while closed).
- Geary: `ui/conversation-list-row.ui`, `ui/style.css` (row padding, date style, bold unread, count pill).
- Proton SDK in `third_party/proton-sdk`: `mail-common/src/sidebar.rs`, `datatypes.rs` (`is_listable`),
  `labels/custom_folder.rs`, `mail-uniffi/src/mail/datatypes.rs` (`Conversation`, `Message`, `MessageSender`,
  `AttachmentMetadata`), `core/datatypes/avatar.rs`.
- Unverified: Apple Mail on macOS 26 (hover-only disclosures, All Inboxes metrics), Proton's web app's current
  wording and headings, the Adwaita icon for an invitation, the pane widths in H1.
