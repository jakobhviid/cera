# Review: the Mail list and sidebar, relaxed (GNOME first, the Mac after)

An independent design review for ROADMAP.md package 2A, "The list and the sidebar, relaxed", and the maintainer's
note "When Mail is taken up again" (2026-12-27): a more relaxed list, hover actions, larger sender pictures, and a
divider between the list and the reading pane that keeps the list's width once set.

**Read for it:** the screenshots in `Default/review/cera/` (chiefly `cera-mail-redesign-merged.png`,
`cera-mail-sender-pictures.png`, `cera-mail-triage-several.png`, `window-switcher-mail.png`,
`sidebar-menus-label-menu.png`, `window-switcher-mail-narrow-sidebar.png`, `cera-mail-narrow.png`, all 1280 x 800 on
the GNOME 50 VM); the code at `develop` ec7e403 (`linux/cera/src/message_list.rs`, `sidebar.rs`, `mail_window.rs`,
`pictures.rs`, the CSS in `application.rs`); Proton's web client as cloned in `../proton-ref/WebClients` (321ec530,
2026-12-25); the public pages cited at the end. DESIGN.md was read only after the view below was formed.

**Not done:** no fresh screenshots. The list rows have not changed since the 2026-12-27 shots (the commits since touch
accounts, offline banners and painting, not the row), so the VM was not taken. Measurements are read off those shots
in logical pixels and may be a pixel or two out. Where a claim about another app comes from memory rather than a
source read this session, it says "unverified".

## 1. What a person sees today, and what bothers

**The numbers today.** Window 1280 wide: places 300 px (`OverlaySplitView` max 300), list 392 px
(`NavigationSplitView` fraction 0.4, min 320, max 480), reading pane 588 px. A row is 53 px from one to the next:
6 px margins, a 32 px avatar, 12 px to the text, two lines of body text 3 px apart (`message_list.rs:668-703`). The
list is styled `.navigation-sidebar`, so rows are inset pills with a grey hover and a grey selection. About 13 rows
show in an 800 px tall window.

**What a row shows.** Line one: sender (bold if unread), the conversation count pill, the account label (dim caption,
middle-ellipsized, up to 20 characters), the time. Line two: subject (bold if unread), paperclip, star. No snippet
(Proton gives none; see 3).

**What bothers, in the order a person feels it:**

1. **A wall of bold.** Unread makes both lines bold (`message_list.rs:769-775`), at the same size. In the lab Inbox
   nearly every row is unread, so the column is 26 lines of black bold text with no step between sender and subject.
   This, more than the row height, is what reads as "overwhelming": the eye has nothing to land on. Read rows are
   better but still two equal lines.
2. **The rows are tight for what they carry.** 53 px for two lines plus an avatar is denser than Proton's own
   compact density (8 px padding top and bottom, about 58 px; `DelightItem.scss`), and far denser than its
   comfortable one (16 px padding, about 76 px). Rows touch, the avatar nearly fills the row's height, and the 3 px
   between the lines makes the pair read as one block.
3. **The account label fights the sender.** "ceralab-pimb... @proton.me" sits between the sender and the time on the
   top line, middle-ellipsized, so the most distinctive part of the row (who sent it) is cut to "John Smith, J..."
   while a second copy of an address takes 160 px. With the account names from the new Preferences page this gets
   shorter, but the order of priority is still wrong: the sender should win the space.
4. **The same paperclip on every invitation** (the `.ics`) says nothing. Already found in
   `review-mail-sidebar-list.md`, L6; still open.
5. **The list looks like a second sidebar.** Same grey, same pill rows, same selection as the places. That is
   libadwaita's style and fine in itself, but with tall, relaxed rows and pictures it will read as a content list
   anyway; nothing to change there beyond the row (see 4).
6. **The divider cannot be moved.** The list is 40 % of what the places leave, so it grows and shrinks with the
   window and the reading pane cannot be given room. A newsletter at 588 px is cramped; on a 1920 px screen the list
   becomes 480 px of mostly empty line.
7. **The places take 300 px** for names of at most ten letters. The account headings, which are long addresses
   today, are what pushed it to the maximum.

**What is good and should not be lost:** the two-line structure; the time format ("04:28", "Yesterday", the weekday,
the date); the count as a pill, not a bare number; marks in fixed places; the context menu; the row being read keeping
its selection when it moves; the sidebar's merged places, its counts drawn in place, and its hover-only disclosure.

## 2. How modern mail apps lay out their list

| App | Density options | What a row shows | Hover actions | Sender pictures | Divider | Narrow and touch |
|---|---|---|---|---|---|---|
| **Proton Mail web and desktop** (the desktop app is the web client) | Comfortable and Compact (user setting `Density`); column or row layout | Sender, time; subject with count and icons; in Comfortable, label chips on a third line (up to five, one on a small screen); in Compact, one chip inline (`ItemColumnLayout.tsx`). No snippet | Mark read or unread, Trash (Delete permanently in Trash), Archive, Star, and Snooze in the Inbox (`ItemHoverButtons.tsx`); they replace the date and the marks on hover (`DelightItem.scss`, `:hover:has(.item-hover-action-buttons)`) | 32 px (`$conversation-icon-size: 32`), initials or a logo; the same spot turns into a selection box on hover | Draggable: min 360 px, max 60 % of the area, default 35 %, remembered, double-click resets, Left and Right keys move it (`useResizableUtils.ts`, `ResizeHandle.tsx`) | Mobile apps swipe; the web collapses to one pane |
| **Apple Mail (macOS)** | List Preview: None to 5 lines; classic or default layout | Sender, date; subject; preview lines; blue unread dot | None (two-finger swipes) | "Show contact photos" (not in classic layout) | Native split view, resizable | iPad and iPhone: Edit gives selection circles; swipes |
| **Gmail web** | Default, Comfortable, Compact; Default alone adds attachment chips | One line on wide screens: sender, subject and snippet, date | Archive, Delete, Mark as read, Snooze, at the row's right end in place of the date; can be turned off in Settings | Not in the desktop list (unverified for 2026); 40 px on Android | Reading pane optional, resizable when on | Mobile apps: tap the avatar to select, swipes |
| **New Outlook** | Roomy, Cozy, Compact; Roomy alone shows sender pictures and attachment previews | Sender, subject, preview line, time | Delete, Archive, Flag, Pin, Mark read, configurable (unverified detail, well known) | Only in Roomy | Reading pane right, bottom or off; draggable | Mobile apps swipe |
| **Spark (Mac)** | Preview lines chosen, or hidden | Sender, subject, preview | Swipe pairs, configurable; hover actions on the row in Spark 3 (unverified) | On, or only in the list, or only in the viewer, or off | Resizable | Swipes on iOS |
| **Mimestream** (unverified, from memory) | Preview lines and avatars are settings | Sender, subject, snippet | Swipes and toolbar | Optional | Native, resizable | Mac only |
| **Superhuman** (unverified, from memory) | One dense layout | One line, no avatars, keyboard first | Few; the keys are the point | None in the list | Full-screen list, then the message | Mobile app |
| **Thunderbird Supernova** (115 to 128) | Compact, Default, Relaxed for the whole app; Cards or Table view | Cards: sender, date; subject; star; many users complained cards were too tall and sparse (Bugzilla 1858578, 1864393) | None | Optional in cards (unverified) | Resizable panes | Not adaptive |
| **Geary** | One | Sender, date; subject; preview | None | None in the list (unverified for 46) | Paned, resizable | Adaptive with leaflets since 40, judged brittle on phones (issue 1396); selection mode entered with Ctrl or Shift click (2017 commit) |
| **GNOME HIG** | Not addressed | Boxed lists are for small static lists, not content; sidebars are for locations | Not a GNOME pattern | `AdwAvatar` | `AdwNavigationSplitView` has none; `GtkPaned` does | `AdwBreakpoint` with split views that collapse |

**What the comparison says:**

- **Density is a choice everywhere that counts:** Proton two, Gmail and Outlook three, Thunderbird three, Apple Mail
  by preview lines. Thunderbird's experience is the warning: a single relaxed default that is too tall drew a flood of
  complaints, so a relaxed default needs a compact option beside it.
- **Hover actions are the norm in web mail** (Proton, Gmail, Outlook) and absent from native Mac and GNOME clients,
  which swipe instead. All three put them at the trailing end, over the date. Proton's own users report the failure
  mode: at a narrow list the buttons appear under the pointer as it moves to the title, and get clicked by accident
  (a Proton UserVoice request found this session; its address was not kept). So: never under the text a person
  aims at, never moving the text.
- **Pictures go with room.** Outlook shows pictures only in Roomy; Proton's is 32 px in both densities; mobile apps
  use 40 px. A picture larger than 40 px wants three lines of text beside it.
- **Snippets are what most lists use to fill the second and third line; Proton has none.** Without them, the extra
  height has to come from air, not content, or from Proton's label line.
- **Every serious client lets the list be resized and remembers it.** Proton's numbers (min 360, max 60 %, default
  35 %, double-click reset, arrow keys) are a good, tested reference.

## 3. Options

### A. Density

| Option | Seen in | GNOME cost | Mac cost | Narrow widths |
|---|---|---|---|---|
| A1. Keep 53 px, change only weights | none | trivial | trivial | fine |
| A2. One relaxed height (about 72 px) | Thunderbird cards | low | low | fine, but fewer rows on a laptop and no way back |
| **A3. Two densities, Comfortable (default) and Compact** | Proton, Gmail, Outlook | low: two CSS classes on the list, the avatar size set at bind | low: a setting read by the row view | fine; both are two lines |
| A4. Three densities | Gmail, Outlook, Thunderbird | medium, and the middle one is rarely chosen | medium | fine |

A3. Proton has exactly two, and its people will expect the same choice. Cera keeps it as its own setting (Preferences,
Mail), not Proton's `Density`: a merged list spans accounts whose Proton settings may differ, and density is a view,
like the sort order ("What Cera may keep itself").

### B. Hierarchy within the row

| Option | Seen in | Notes |
|---|---|---|
| B1. Both lines bold when unread (today) | Proton, Gmail, Outlook | with no snippet line it is the whole row, so a wall |
| **B2. Sender and time bold when unread; subject at full colour; read rows' subject at 75 % opacity** | Apple Mail (weight on the sender, the dot as the extra cue); Gmail's read rows go quieter | keeps "unread is bold, no dot" on GNOME, gives the eye a step |
| B3. Add an accent dot | Apple Mail, Proton (screen-reader dot only), Outlook (bar) | DESIGN.md says no dot on GNOME; B2 makes it unnecessary |

### C. Hover actions

| Option | Seen in | GNOME cost | Mac cost | Narrow |
|---|---|---|---|---|
| C1. Replace the time with buttons, text reflows | Proton (the complaint) | low | low | bad: the subject jumps |
| **C2. An overlay at the trailing end, both lines tall, over the time and marks, with a short fade over the text behind it; nothing reflows** | Gmail, Outlook | medium: a `GtkOverlay` per row, an `EventControllerMotion`, a CSS fade | low: `.onHover` and an overlay | fine down to the 320 px minimum |
| C3. A toolbar under the row on hover | none current | the row's height changes: no | | |

**Which actions:** the maintainer's note says "Move, Archive, Trash, Star and the like"; DESIGN.md says Archive,
Trash, Snooze, Read or Unread; Proton has Read, Trash, Archive, Star, and Snooze in the Inbox. Four buttons, in fixed
places so the hand learns them, plus the star in its own mark's place:

- **Archive, Trash, Mark as Read or Unread, Move to…** (left to right, Trash never at the far edge, so a pointer
  overshooting to the window's edge lands on Move…, which only opens a picker).
- **Star** is not a fifth button: on hover the star's mark place shows an outline star, which a click turns on, as
  Proton and Gmail do. It is where the star already shows, so nothing new is learned.
- **Snooze** goes in the context menu and Go To, not on hover: it only works in the Inbox at Proton, so a button that
  comes and goes by place breaks "fixed places". This is a change from DESIGN.md (section 6).
- By place: in Trash and Spam, Trash becomes Delete Forever… (asks, as the menu's does); in Archive, Archive becomes
  Move to Inbox; in Drafts and Sent, Read or Unread is left out and its place stays empty, so the others hold still.
- A click acts on that row only, even inside a multi-selection (Gmail's rule), never selects or opens it, never marks
  it read, and is undone by the toast and Ctrl+Z, as triage is. If it was the row being read, the next row is
  followed as the triage flow does.
- Move to… opens the Move to… picker (Go To's engine, its rules unchanged) for that row.

### D. Sender pictures

| Option | Seen in | Notes |
|---|---|---|
| D1. 32 px (today) | Proton | fills a 53 px row; at 72 px looks lost |
| **D2. 40 px in Comfortable, 32 px in Compact** | Outlook Roomy, mobile Gmail, Spark | centred on the two lines |
| D3. 48 px | none in a two-line list | wants three lines |

The core fetches Proton's logos at `SenderImageSize::S64` (`senders.rs:735`): crisp at 40 px on a 1x screen, slightly
upscaled on 2x. Keep S64: a larger size is a different request per sender, and changing it would fetch every kept
picture again (PRINCIPLES.md, 13). The verified mark grows with the avatar: 12 px icon at 40 px (10 px today at 32).

### E. The divider

| Option | GNOME cost | Narrow | Notes |
|---|---|---|---|
| E1. `GtkPaned` in the wide state, `AdwNavigationSplitView` below 700sp | high: the list and the pane are reparented at each breakpoint, losing focus and scroll, and `mail_window.rs` holds `split` in a dozen places | the swap itself is the risk | native handle and keys |
| **E2. Keep `AdwNavigationSplitView`; add a handle at the list's trailing edge that sets the list's width** | medium: a 6 px wide `GtkGestureDrag` widget overlaid on the edge, cursor `col-resize`; on drag set `min-sidebar-width` and `max-sidebar-width` to the chosen width (the fraction then has no say); store it on release | unchanged: the breakpoints still fold, the handle hides when collapsed | one widget tree, adaptivity kept |
| E3. No divider, a better fraction | none | fine | not what was asked |

On the Mac the three-column `NavigationSplitView` is resizable by the system; what needs work is remembering the
width across runs (to check: SwiftUI does not reliably restore column widths; an `NSSplitView` autosave name or a
stored `ideal` width does).

### F. Touch selection

DESIGN.md has GNOME's selection mode with check buttons. This review's brief, and the spirit of the Go To rules, say
no checkboxes. Options without one:

| Option | Seen in | Notes |
|---|---|---|
| **F1. Long press on a row selects it and enters selection mode; taps then add and remove rows; selected rows take the accent selection colour; the header says "3 Selected" with Cancel; the actions in a bottom bar** | Android Gmail and Proton (long press), GNOME Files (selection by colour, no boxes) | `GtkGestureLongPress` on the row, a mode flag in the list, `AdwToolbarView` bottom bar; Escape and Cancel leave it |
| F2. The avatar becomes a check circle when selected | Gmail mobile, Proton web | close enough to a checkbox to be one; out |
| F3. No touch selection, the context menu only | Apple Mail without Edit | Ctrl and Shift click and Ctrl+A cover the pointer; a tablet would have no batch |

F1. With the pointer nothing changes: click, Ctrl and Shift click, Ctrl+A.

### G. The sidebar

| Option | Notes |
|---|---|
| **G1. Keep the structure; narrow it (min 200, max 260, fraction 0.22) and style the account headings as libadwaita 1.9's `AdwSidebarSection` titles** | gives the list 40 px at 1280; the headings stop being the heaviest text in the column |
| G2. Move to `AdwSidebar` | DESIGN.md already explains why not (no nesting or collapsible sections); agreed |
| G3. Make the places resizable too | not asked; the Mac's is by itself; leave GNOME's fixed |

## 4. Recommendation

All sizes in logical pixels (GTK) and points (the Mac), the same numbers on both.

### The row, Comfortable (the default)

- **Height 72** for two lines: 14 top, sender line 20, gap 4, subject line 20, 14 bottom. With label chips, a third
  line of 20 after a 4 gap: **96**. Rows with chips are taller, as in Proton's Comfortable; nothing else changes the
  height.
- **Insets:** the list keeps `.navigation-sidebar` (inset rows, rounded selection, the platform's hover). Inside the
  row: 12 at the start, **avatar 40**, 12 to the text, 12 at the end. 2 between rows, so pills do not touch.
- **Line one:** sender (body size; bold when unread, regular when read), the count pill, then flexible space, the
  account label, the time (caption, numeric, dim; bold when unread). The sender has priority for width: the account
  label shrinks first, at most 14 characters, ellipsized at the end, in its account's tint when one is set.
- **Line two:** subject (body size, full colour when unread, 75 % opacity when read, never bold), then the marks in
  their fixed order: attachment (files only, not an invitation's `.ics`), expiring, snoozed or scheduled, star.
- **Line three, only with labels:** chips 20 tall, 8 apart, the first two, then "+3".
- Text column at the 320 minimum: 320 - 12 (pill inset) - 12 - 40 - 12 - 12 = 232 for the sender and the time,
  enough for "Jane Doe" and "Yesterday" side by side.

### The row, Compact

- **Height 56:** 6 top, sender line 20, gap 4, subject line 20, 6 bottom; 2 between rows. **Avatar 32.** One label chip inline at the subject's end, then "+N", as Proton's Compact.
  Same weights and colours as Comfortable. It is today's row with air between the lines and the hierarchy fixed.

### Hover actions

- Four flat circular buttons, **32 x 32**, 4 apart, plus 8 at each end: a **152 wide** overlay at the row's trailing
  edge, vertically centred over both lines (over the time and the marks), with a **24 px** fade into the row's own
  background on its leading side. Text never moves.
- Shown on pointer hover after the pointer has been on the row **120 ms** (enough to skip rows the pointer only
  crosses, too short to feel slow), hidden at once on leave. Never on keyboard focus (section 6). Tooltips name the
  action and its key.
- Never on touch: a long press is selection (F1); the context menu stays on right click, the Menu key and
  Shift+F10, and in selection mode the bottom bar has the actions.
- Preferences, Mail: "Hover Actions", on by default; Go To finds it (it is already named so in DESIGN.md).

### The divider (GNOME as E2; the Mac with the system's)

- **List width: default 380, min 320, max 560**, and never wider than leaves the reading pane **420**; when the window
  is too small for both, the list holds 320 and the pane takes the rest, down to the 700sp fold.
- The list keeps its width when the window changes; only the reading pane grows and shrinks (the maintainer's note).
- Remembered across runs in Cera's own settings, one width for the window (not per place).
- The handle: 6 wide hit area over the 1 px separator, `col-resize` cursor, double-click resets to 380, focusable with
  Left and Right moving it by 16 (Shift: 64), its accessible role a separator with its value, as Proton's has.
- Hidden when the split view is collapsed.

### The places

- **min 200, max 260, fraction 0.22** (1100 wide gives 242, 1280 gives 260). Rows unchanged (libadwaita's 36 min
  height, 2 apart).
- Account headings: the title as `AdwSidebarSection` draws it (caption heading, dim), the 20 px avatar kept before it,
  so a heading reads as a heading, not as the boldest place in the column.

### Unchanged by this

No snippet. No date groups ("Today", "Yesterday" headers): with sorts other than Date they change meaning and they
put rows in the keyboard's way. No request to Proton is added; the pictures stay at S64. Flatpak impact: none (a
width and two settings in Cera's own settings).

## 5. What to keep

- The two-line row, sender over subject, and the time's forms.
- The count pill, and the marks in fixed places at the subject's end.
- No body preview, on both, as Proton's apps (DESIGN.md is right and the reason is right).
- `.navigation-sidebar` for the list: the rounded selection suits tall rows and is the platform's.
- The context menu as it is, and right click never marking read.
- The row being read keeping its selection as it moves, and a list made anew keeping the conversation.
- The sidebar's structure, merged places, counts drawn in place, the hover-only disclosure and section buttons.
- The breakpoints at 1000sp and 700sp: with a 320 list minimum and a 380 pane at 700, they still hold.
- "3 Conversations Selected" in the pane for the pointer's multi-selection.

## 6. Where I disagree with DESIGN.md

1. **"A row: an avatar (32 points ...)".** 40 in Comfortable, 32 in Compact, and Comfortable the default.
2. **"Unread is bold"** is right but the code makes both lines bold. Bold the sender and the time only; the subject
   stays regular, at full colour when unread and 75 % when read. Write this in "The list".
3. **"Hover actions ... replace the time on hover and on keyboard focus".** Not on keyboard focus: a person moving
   down the list with the arrows would lose the time of every row they pass, and the keys already do the acts (shown
   in the context menu, the tooltips and Go To). And not "replace": an overlay over the time and the marks, over both
   lines, that never moves the text (Proton's own users report misclicks where it does).
4. **"Archive, Trash, Snooze, Mark as Read or Unread".** Snooze applies only in the Inbox, so its button would come and
   go. Use Archive, Trash, Read or Unread and Move to… in fixed places, with the star clickable in its own mark's place
   (the maintainer's note names Move and Star; Proton's hover has Star).
5. **"Selection mode with check buttons and a bottom action bar for touch".** Keep the mode and the bar, drop the check
   buttons: a long press enters it, a tap toggles, selected rows show the accent selection. The Go To rules are not
   strictly about this list, but a checkbox column is the same kind of mode-in-a-list they forbid, and libadwaita's
   own selection colour says "selected" without one.
6. **"Label chips under the subject, the first two then +3"** for both densities. Keep it for Comfortable; in Compact
   one chip inline, then "+N", so Compact rows keep one height.
7. **Layout, "`AdwOverlaySplitView` around `AdwNavigationSplitView`".** Keep it, and add the handle (E2) rather than
   switching to `GtkPaned`; say so in "Layout" with the limits above, so nobody "fixes" the divider by changing the
   widget.
8. **The places' width** is not in DESIGN.md; 300 is the code's. Write 200 to 260 there.

## 7. Changes, in order (one task each)

1. **Row hierarchy:** bold on the sender and the time only; read subjects at 75 %; the account label after the
   flexible space, at most 14 characters, end-ellipsized, shrinking before the sender. DESIGN.md "The list" and the
   parity row for row marks in the same commit.
2. **Densities:** a "List Density" setting (Comfortable, Compact) in Preferences, Mail and Go To; the row built with
   the numbers in section 4 (72 or 56 high, 40 or 32 avatar, the verified mark scaled), a CSS class per density on
   the list. Test: both heights at 320 and 560 widths with long senders and four marks.
3. **The divider:** the handle on `AdwNavigationSplitView`'s edge (E2) with drag, keys, double-click reset and its
   accessible role; the width kept in Cera's settings and restored; the places to 200 to 260 at 0.22. Check it at
   1100, 1280 and 1920 and through both breakpoints on the VM.
4. **Hover actions:** the overlay, its four buttons by place, the star in its place, the 120 ms delay, acting on one
   row with the toast and Ctrl+Z, the setting to turn them off. A test that a hover action never marks read or
   selects, and the request-budget test for one archive from hover (`tests/core/guard.rs`).
5. **Invitations' paperclip:** the attachment mark only for listable files (`review-mail-sidebar-list.md`, L6).
6. **Label chips:** the third line in Comfortable, one inline in Compact.
7. **Touch selection (F1):** long press into selection mode, taps toggle, the header's count and Cancel, the bottom
   bar with the batch actions; Escape leaves.
8. **Account headings** styled as `AdwSidebarSection` titles.
9. **The Mac:** the same numbers in its row view, `.onHover` actions, the column width remembered (to check how).

## Sources

Read this session:

- Proton WebClients at 321ec530: `applications/mail/src/app/components/list/ItemHoverButtons.tsx`,
  `ItemColumnLayout.tsx`, `ResizeHandle.tsx`, `delight/DelightItem.scss`; `hooks/useResizableUtils.ts`;
  `packages/styles/scss/lib/_config.scss`; `packages/components/containers/items/ItemCheckbox.scss`.
- Proton: [Snooze emails](https://proton.me/support/snooze-emails) (hover in the Inbox only),
  [Folders and labels](https://proton.me/support/using-folders-labels) (Trash and Archive from the row),
  [Change inbox layout](https://proton.me/support/change-inbox-layout).
- Gmail: [density in Settings](https://support.google.com/a/users/answer/9696522),
  [hover actions on and off](https://supportdesk.grcc.edu/TDClient/53/Portal/KB/PrintArticle?ID=1064).
- Outlook: [Change the look of your mailbox](https://support.microsoft.com/en-us/outlook/change-the-look-of-your-mailbox-in-outlook-com-and-outlook-on-the-web),
  [density settings](https://support.microsoft.com/en-us/topic/prefer-tighter-spacing-7aedcfaf-03de-49ad-9bf8-8730134f1f3b).
- Apple Mail: [Viewing settings](https://support.apple.com/guide/mail/cpmlprefview) (List Preview, contact photos).
- Spark: [What's new in Spark Desktop](https://sparkmailapp.com/help/tips-tricks/whats-new-in-spark-desktop-3275)
  (preview lines, avatars), [Macworld review](https://www.macworld.com/article/3166306/software-productivity/spark-for-mac-review-a-great-mobile-email-client-also-quite-good-on-desktop.html).
- Thunderbird: [Bug 1858578](https://bugzilla.mozilla.org/show_bug.cgi?id=1858578),
  [Bug 1864393](https://bugzilla.mozilla.org/show_bug.cgi?id=1864393),
  [128 card view feedback](https://connect.mozilla.org/t5/discussions/thunderbird-128-redesigned-card-view-feedback/m-p/73349).
- Geary: [adaptive window MR 560](https://gitlab.gnome.org/GNOME/geary/-/merge_requests/560),
  [issue 1396](https://gitlab.gnome.org/GNOME/geary/-/issues/1396),
  [selection mode commit, 2017](https://mail.gnome.org/archives/commits-list/2017-December/msg14908.html).
- GNOME: [HIG, boxed lists](https://developer.gnome.org/hig/patterns/containers/boxed-lists.html),
  [HIG, sidebars](https://developer.gnome.org/hig/patterns/nav/sidebars.html),
  [libadwaita adaptive layouts](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1.8/adaptive-layouts.html);
  libadwaita 1.9.4 headers in the toolbox (`adw-sidebar-section.h`; no resizing on the split views).

Not verified this session, from memory: Mimestream's and Superhuman's rows, Outlook's configurable hover actions,
Spark 3's hover actions, Thunderbird's card avatars, Gmail's desktop avatars.
