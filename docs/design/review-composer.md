# Review: the composer window (GNOME)

An independent review of the composer as it stands on 2026-12-26, from the screenshots `composer-formatting.png`,
`composer-from-two-accounts.png`, `composer-delete-draft.png`, `composer-draft-saved-toast.png` and
`composer-drafts-open-draft.png`, and from the code in `linux/cera/src/composer/`. Earlier design notes were not read,
on purpose. The app was not run: the screenshots show the main states, and what is said below about narrow widths and
long messages comes from reading the code, and says so.

Measurements are in logical pixels, read off the 770 x 648 screenshots, so they are approximate to a pixel or two.

## 1. First impression

It looks like a competent form that was built row by row, not designed as one surface. Nothing is broken, the native
parts (the From popover, the alert dialog, the spelling underline) are right, and the body renders formatting well.
But the eye cannot settle. The only colour, Send, sits in the top right corner squeezed between a kebab and the close
button; the bold words (the title, the From address, "Cc", "Bcc") are the wrong things; the left edge of the window
zig-zags; and the bottom of the window is a heavy grey band of boxed buttons with a lonely "Aa" and "Saved" under it.
The window feels as if it has two control areas that do not know about each other. The controls are not wrong one
by one; the feeling of "off" comes from how they add up.

## 2. Component by component

### The header bar and title

- **What and where.** An `AdwHeaderBar` in an `AdwToolbarView`: a centred bold title, nothing at the start, and at the
  end, from left to right, the kebab menu, Send, and the window's close button.
- **The title** is the subject, or "New Message", and with two accounts open it adds ", " and the account's label
  ("Composer check, Jane Doe ..."). The subject is fine as the title (Apple Mail and Geary do this, and it tells
  several composers apart in the overview and Alt+Tab). The account suffix is not: the From row 22 px below says the
  same thing, the suffix is usually the longest part, and it makes the bold title the heaviest text in the window.
  Keep the account in the window's title (for the overview), not in the header.
- **The start of the header is empty** while the end holds three controls. Not wrong in itself (GNOME dialogs often
  look like this), but with the clump at the end it makes the top unbalanced.
- **Kebab, Send, close side by side.** Three targets in about 140 px, with the primary action next to the close
  button. The usual libadwaita order puts the window's menu at the outer end, next to the window controls, and
  actions inside it; here Send is outermost. The menu holds one item (Delete Draft...): a menu with one entry reads as
  unfinished.

### From

- **What and where.** The first row, shown only with two accounts or an account with several addresses (good: Gmail
  and Proton hide it too when there is no choice). A dim, right-aligned "From" label and a flat `GtkMenuButton` whose
  child is the address.
- **The popover** is right: native radio items, grouped by account with a heading, the current one marked. This is
  the best part of the window.
- **The value is bold** (it is a button label, and Adwaita sets button labels bold) while To and Subject's values are
  regular. It is the boldest content in the fields, and the least often changed.
- **No affordance.** There is no chevron, so nothing says it opens until it is hovered.
- **Misaligned.** Its text starts at about x=92, while To's and Subject's start at about x=84: the button's padding
  pushes it in by 8 px.
- **No account cue.** The main window gives each account a coloured avatar in the sidebar; From could carry the same
  dot, so the account is recognised at a glance rather than read.

### To, Cc, Bcc

- **What and where.** Frameless `GtkEntry` fields for now, comma separated; Cc and Bcc as two flat buttons at the end
  of the To row, which reveal their rows (and hide themselves when the row is shown). Ctrl+Alt+C and Ctrl+Alt+B.
- **The placement** of Cc and Bcc at the end of To is the modern convention (Gmail, Proton web) and is right.
- **Their weight is not.** As button labels they are bold and each button is a full 34 px target with padding, so they
  sit about 70 px apart and are heavier than anything typed in the row. In Gmail and Proton they are small, regular,
  quiet links next to each other. Here they shout.
- **Tokens are coming;** the row's height will then grow with wrapped tokens. Plan the row to grow downwards with the
  label staying on the first line (top-aligned), not centred.

### Subject

- A frameless entry with a dim "Subject" label. Fine, but its row is visibly shorter than the others (about 31 px
  against 43 to 44 px for From and To, because a frameless entry is shorter than a button), so the rhythm of the three
  rows is uneven.

### The labels, and the left edge

- The labels are right-aligned in a column sized by "Subject". The result on screen is four left edges in the top
  300 px: "From" at about x=34, "To" at x=53, "Subject" and the body text at x=17, and the values at x=84 (From's at
  x=92). Right-aligned label columns are a Mac form convention (and Apple Mail's, as I remember it); on GNOME, and in
  Gmail and Proton, the labels are left-aligned or are placeholders. With right-aligned labels the body should align
  with the values, and it does not: it aligns with the longest label. This zig-zag is, I think, the single biggest
  reason the window "looks wrong" at a glance.
- The separators run edge to edge, which is fine; they do their job.

### The body

- A `GtkTextView` with libspelling, 12 px margins, the UI font at UI size, lists with drawn markers, quote bars drawn
  in the margin, links in accent colour, spelling as a red dotted underline. This renders well: the nested list, the
  quote bar and the link look right and native. Praise deserved.
- The body's left edge (x=17) does not match the field values (x=84). See above.
- The signature (here Proton's "Sent from Proton Mail.") sits a few blank lines below; fine.
- At wide windows the line length is unbounded. Mail composers mostly accept that (Apple Mail does); not a priority.

### The format bar and "Aa"

- **What and where.** "Aa", a flat toggle at the start of the footer, reveals a bar above the footer with five linked
  groups of raised buttons: Bold, Italic, Underline, Strikethrough; Bulleted and Numbered List; Quote More and Quote
  Less; Link...; Remove Formatting.
- **Position** (at the bottom, above the controls that reveal it) is Gmail's model and is a good one for a composer:
  formatting is near where one types and out of the way of the address fields.
- **The styling is the problem.** Raised, filled, linked button groups on a grey band read as a GTK 3 or office
  toolbar, not as libadwaita. The rest of the app (the main window's header icons in the drafts screenshot) uses flat
  icon buttons, so the composer speaks a different visual language from its own app. With the bar shown, the bottom
  of the window is about 96 px of grey chrome (format bar plus footer) against a 48 px header.
- **The glyphs mislead in three places.** Quote More and Quote Less use the indent icons, so they look like indent
  and outdent, which the requirements list as separate commands; the link button's glyph (a line between two arrows)
  does not read as a link; and Remove Formatting's glyph (overlapping squares with a cross) reads as "close all".
  Bold, Italic, Underline and Strikethrough use Adwaita's "a" glyphs, which are native but less instantly read than
  the B, I, U, S letterforms almost every mail client uses (taste, a mild preference).
- **Keys.** The tooltips for the lists and Remove Formatting show no key, though every format is meant to have one
  (Google's Ctrl+Shift+7 and Ctrl+Shift+8 and Ctrl+\ are the widely known ones). Indent and outdent of list items is
  on Tab and Shift+Tab only, with no button.
- **Narrow widths (from the code).** The bar is a plain horizontal box of 11 buttons, about 400 px at minimum. A
  `GtkRevealer` sliding vertically still reports its child's minimum width, so even hidden the bar likely holds the
  window wider than its 360 px minimum. It needs to wrap or overflow (`AdwWrapBox`, or a "More" menu at a breakpoint).
- **"Aa" itself** is Apple's name for the format bar and is understood; it is a text label among icons, which is
  acceptable. It shows its pressed state when the bar is shown, which is right.

### The footer and the draft's state

- An `GtkActionBar` with "Aa" at the start and the state ("Opening...", "Saved", "Saving...", "Not saved: ...") dim at
  the end. Showing the state quietly and never asking on close is the right model (Gmail, Proton).
- **Mostly empty.** A full-height bar for two small items, while every action that will soon need a home (Attach,
  Password, Expiration, Schedule) has none. It is the obvious home for them.
- **Failures are as quiet as success.** "Not saved: offline" in the same dim grey as "Saved" will not be noticed; a
  failed save deserves a warning colour or an icon.
- **Long errors (from the code).** The label is not ellipsized and shows the raw error text, so a long error widens
  the window's minimum width. Ellipsize, and put the full text in a tooltip.

### Send

- A suggested-action (blue pill) button in the header bar's end, disabled for now and shown pale blue.
- Send in the header bar is a legitimate GNOME pattern on its own (Geary's detached composer does it, as I remember
  it, and Apple Mail puts Send in the window's toolbar). It is not wrong in isolation. What is wrong is the split it
  creates: everything about how the message is sent (Schedule, Password, Expiration, attachments) will want to sit
  next to Send, and the formatting and state already live at the bottom. Also, the same view is used for an inline
  reply in the main window, which has no header bar of its own: with Send in the header bar the inline reply needs a
  second layout. See the recommendations.
- Next to the close button, a click aimed at one can hit the other. Undo Send will soften a mis-send, but close is
  silent, so the reverse error (closing when meaning to send) goes unnoticed until later.

### The menu

- A kebab with only Delete Draft.... It should become the home of the less used options (Sign, Attach Public Key,
  Request Read Receipt, free times, booking link) and Delete Draft, wherever it ends up sitting.

### Close, Escape, and the "Draft saved" toast

- Close (and Escape) close without asking, the draft kept, and the main window shows "Draft saved" with "Undo". The
  model is right. The button's word is not: closing was not destructive, so there is nothing to undo; the action
  reopens the draft. "Open" says what it does.
- Escape closing the window is convenient but risky once recipient completion and the spelling menu exist: Escape
  must first close any popover, and only a second Escape the window. (Apple Mail does not close on Escape; Gmail's
  pop-up does, as I remember it.)

### Delete Draft dialog

- A proper `AdwAlertDialog`, Cancel as default, Delete destructive. Right. The body "It is deleted from Drafts on every
  device." is accurate but reads stiffly; "The draft will be removed from Drafts on all your devices." is warmer. Minor.

### The drafts list, for context

- Selecting a draft in Drafts shows a large pencil, the subject, "To ..." and an "Open Draft" button. It costs a
  second click and shows nothing of the draft's text. Gmail and Proton open the composer on a click; Apple Mail shows
  the draft read-only in the viewer and opens it on double-click. A read-only preview with an Open button would earn
  the space better than the icon. Out of this review's scope; noted only.

## 3. The whole

**What makes it feel off.** In order of how much each contributes:

1. **Two control areas with no rule between them.** Send and the menu at the top, formatting and state at the
   bottom: half Gmail (bottom format bar, state in the footer) and half Geary or Apple Mail (Send at the top). Each
   half is a known pattern; together they make the eye travel to both ends and leave each end looking unfinished (a
   crowded top right, a nearly empty footer).
2. **The ragged left edge.** Right-aligned labels of different lengths, values indented past them, the From value
   another 8 px in, and the body back at the outer edge.
3. **Weight in the wrong places.** The bold elements are the title (with a redundant account), the From value, Cc and
   Bcc; the things that matter (the recipients, the subject, the body, Send) are regular or tucked away.
4. **Uneven rhythm.** Rows of 44, 43 and 31 px.
5. **A legacy-looking format bar.** Raised, linked, grey on grey, with three misleading glyphs.

Missing affordance on From and failures shown as quietly as success are smaller, but they add to the impression.

**Where the eye goes.** Today: the bold title, then the blue Send in the corner (the only colour, even disabled), then
the bold From address and Cc and Bcc. It should go: To (where one starts), then the body, and at the end Send, where
the writing ends.

**Against the best composers.**

- **Proton Mail web and desktop:** From at the top with a dropdown, To with Cc and Bcc as quiet links at its end,
  Subject, body; at the bottom a single row with Send (a split button with the schedule chevron) and, next to it, the
  attachment, password (lock) and expiration (hourglass) icons, a "..." menu and a trash icon, with the saved state
  nearby. I am confident of Send and the extras sitting together at the bottom; less sure of the exact order and of
  where "Saved" sits today.
- **Gmail:** the same bottom row (Send split button at the start, then "Formatting options", attach, link, emoji and
  so on, a "More" menu, trash at the end), the format strip revealed just above it. Cera's bottom half is already
  this, without Send.
- **Apple Mail:** Send (paper plane) in the window toolbar, with attach and "Aa" there too; the format bar appears
  near the top. Fields are To, Cc, Subject and then From (with the signature popup on the same row), labels
  right-aligned. I am fairly, not fully, sure of From's position below Subject.
- **New Outlook:** in the reading pane, Send sits near the top of the inline composer with Discard; formatting is a
  ribbon at the top. I am unsure of the popped-out window's details.
- **Fastmail, Spark, Superhuman, HEY:** all keep chrome very light and put the send action and its options together
  in one place; I am not certain enough of each one's exact placement to cite it.
- **Geary:** Send in the header bar of the detached composer, with a bottom toolbar of flat format buttons and the
  saved state. This is the closest GNOME precedent for the current top, and its format toolbar is flat.

**Against GNOME's HIG and libadwaita.** Libadwaita favours flat buttons in bars, a header bar that holds few things,
the main menu at the outer end, toolbars that adapt at breakpoints (`AdwBreakpoint`, `AdwWrapBox`), and a suggested
action used once. The composer follows the HIG in its dialogs and popover, and departs from it in the raised format
bar, the menu's position, the bold Cc and Bcc, and the lack of an adaptive plan for narrow widths.

## 4. Recommendations, ranked by impact

1. **Put everything about sending in one bottom bar, and Send at its end.** The footer becomes: at the start "Aa",
   Attach, Password and Expiration (each a toggle that shows its state when on), and the "..." menu; at the end the
   draft's state and Send as an `AdwSplitButton` (Send, with Tomorrow at 08:00, Monday at 08:00, Custom... on the
   arrow). The header bar keeps only the title and the close button.
   *Reasons:* the inline reply in the main window uses the same view and has no header bar, so this gives one layout
   for both (a hard reason, not taste); Send sits where the writing ends and next to its options, as in Proton and
   Gmail; it moves Send away from the close button; it fills the empty footer and empties the crowded header.
   *Send at the end rather than the start:* GNOME places the affirmative action at the end (as in the Delete Draft
   dialog itself); Gmail and Proton put it at the start because they are left-to-right web forms. Platform
   convention, with taste deciding between two good options.
2. **One left edge.** Left-align the labels in a fixed column whose left edge is the body's left edge (12 px from the
   window), and start every value, From's included, at the same x. *Reason:* removes the zig-zag. Platform convention
   on GNOME and in Gmail and Proton; the Mac keeps right-aligned labels (below).
3. **Move weight to content.** From's value in regular weight with a chevron (`pan-down-symbolic`) and the account's
   colour dot; Cc and Bcc as small, regular, dimmed buttons next to each other ("Cc Bcc"), not bold and spread apart;
   the header title the subject or "New Message" only. *Reason:* the eye should land on To and the body. Partly
   convention (affordance on From), partly taste (the dot).
4. **One row height.** Every field row the same height (about 44 px, the To row's), labels top-aligned so a To row
   that grows with tokens keeps its label on the first line. *Reason:* rhythm. Craft, not taste.
5. **A flat, adaptive format bar.** Flat icon buttons (the `toolbar` style), groups separated by space or a thin
   separator, no grey band of its own (the same surface as the footer), and an overflow at narrow widths (`AdwWrapBox`
   or a "More" menu under a breakpoint) so the window reaches 360 px. *Reason:* matches libadwaita and the app's own
   header icons; fixes the minimum width. Convention.
6. **Fix the glyphs, and add the missing commands.** A quote icon for the quote level (not indent), true Indent and
   Outdent buttons for lists, a link icon that reads as a chain, a "clear formatting" glyph (a T or A with a slash).
   Consider B, I, U, S letterforms instead of Adwaita's "a" glyphs (taste). Give the lists and Remove Formatting keys,
   and show every key in its tooltip. *Reason:* a button that looks like another command is worse than no button.
7. **Show Proton's extras as state, not just as buttons.** When Password or Expiration is on, its footer toggle shows
   the accent colour and a short text ("Password", "Expires in 3 days"), and a slim info row above the body says what
   it means ("Password protected, expires in 28 days. Change / Remove"). Tokens show Proton's lock at their start:
   end-to-end, none, or a warning with its reason on hover or click. *Reason:* these change what the recipient gets;
   they must be visible before Send, not only inside a menu. Taste in the details, convention (Proton's own) in the
   lock on tokens.
8. **Make failure visible.** "Saved" and "Saving..." stay dim; "Not saved: offline" and other failures get a warning
   icon and colour, ellipsized, the full text in a tooltip. *Reason:* the only reason not to ask on close is trust that
   the draft is safe; a failure has to break that silence.
9. **Small things.** "Open" instead of "Undo" on the "Draft saved" toast; Escape closes popovers first; attachments as
   a strip of chips between the body and the bar, with a drop overlay over the whole window ("Drop to attach") and
   pictures dropped in the text going inline; the Delete Draft body text warmer.

### Wireframe for GNOME (format bar shown)

```
+--------------------------------------------------------------------+
|                          Composer check                          X |  header: title, close
+--------------------------------------------------------------------+
|  From      (o) Jane Doe <jane@...>  v                              |  value regular, chevron, account dot
|--------------------------------------------------------------------|
|  To        [lock Anna Berg x] [! Bo Lind x] _              Cc  Bcc |  tokens; Cc Bcc quiet
|--------------------------------------------------------------------|
|  Subject   Composer check                                          |
|--------------------------------------------------------------------|
|  (i) Password protected, expires in 28 days.      Change   Remove  |  only when an extra is on
|--------------------------------------------------------------------|
|  Hello bold and italic and underlined and struck.                  |  body: same left edge as labels
|    * First item                                                    |
|  | A quoted line                                                   |
|                                                                    |
|  Sent from Proton Mail.                                            |
|                                                                    |
|  [clip report.pdf  2 MB  x]  [pic photo.jpg  x]                    |  attachments, when any
+--------------------------------------------------------------------+
|  B  I  U  S  |  :=  1.  |  >|  |<  |  "  |  link  |  Tx       ...  |  flat; overflows at narrow width
|  Aa  clip  lock  hourglass  ...                  Saved [Send | v]  |  footer: tools, state, Send
+--------------------------------------------------------------------+
```

At narrow widths: the format bar wraps or overflows into its "...", the footer folds Password and Expiration into the
"..." menu (keeping their state visible as an icon on that button), and Cc and Bcc may become one "Cc/Bcc" button.

For the inline reply in the main window: the same view without the header bar and without From unless there is a
choice; the same footer, so Send is in the same place in both.

### Where the Mac should differ

- **Send in the window toolbar** at the leading side (paper plane), with Attach, "Aa", and the Proton extras as
  toolbar items, as Apple Mail does; the bottom footer goes away in the window. The draft's state can sit in the
  window's subtitle. The inline reply, which has no toolbar, keeps a small bar of its own with Send.
- **Labels right-aligned with colons** ("To:", "Cc:", "Subject:") in a column, the AppKit form convention; and From
  can follow Apple Mail in sitting below Subject, with the signature choice on its row.
- **The format bar** shown by "Aa" between the toolbar and the fields, as Apple Mail does, rather than at the bottom.
- **Tokens** as native token fields; Schedule Send as the menu on Send's toolbar item.

## 5. Open questions for the product owner

1. Should Send sit at the start (Proton, Gmail) or the end (GNOME's convention) of the bottom bar? I recommend the
   end, but it is the one point where your own habit as a Proton user should weigh.
2. Is the format bar hidden by default, or shown by default for rich-text accounts (Gmail and Proton show theirs)?
   Should the choice be remembered?
3. Is Send disabled until there is a valid recipient (the GNOME habit), or always enabled with an explanation on
   press (Gmail)?
4. How visible should Password and Expiration be when on: a toggle's state alone, or also the info row above the
   body?
5. Should Escape close the window at all, given close never asks?
6. Should the account be visible as colour (the sidebar's account colours) in the composer, in From and perhaps the
   window's accent?
7. For the inline reply: do the fields show collapsed (one line, "To Anna Berg", expand on click), as Gmail and Proton
   do? That changes how much of the field design carries over.
8. Should the bottom of the window hold a Delete Draft (trash) button as Proton and Gmail do, or stay in the menu with
   its key, which I would prefer, away from Send?
