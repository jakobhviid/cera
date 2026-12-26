# Review: Go To, the pickers and the command table against their rules (GNOME)

A review of Go To (`linux/cera/src/goto.rs`), Move to… and Label As… (`linux/cera/src/pickers.rs`), how the Mail
window opens them and acts on what is picked (`mail_window.rs`, `triage.rs`), the search field's hand-off, the core's
command table (`cera_core::commands`) and pickers (`cera_core::pickers`), as they stood on 2026-12-27 at 32bfc8b,
against DESIGN.md, "What Go To is for, and its rules" (the rules by number below), and Vox Nubis's
`docs/palette.md`, section 2, where the rules come from.

**The test** each item fails: from what is on the screen, can the person tell exactly what Enter will do, without
remembering anything done earlier in the list?

Each item says what the person sees or presses, the rule it breaks, and the fix.

## Label As…

1. **A checklist with a check per label** (on every row, some rows or none), turned by a click or Shift+Return, and
   applied by Return or an Apply button, with a footer saying "Click or Shift+Return to check, Return to apply".
   What Return does depends on every check turned before it, which the screen shows only as a pattern of checks;
   Return on a highlighted label with nothing turned checks it first, and with something turned ignores the
   highlight. Rules 1 (a modifier on Enter; a click that is not Enter), 2 (the row does not say what Enter does),
   6 (checkboxes, an Apply button, a mode), and the test. **Fix:** rows that say what Enter does, no check state, no
   Apply, no footer, no Shift+Return; Enter or a click does the row and closes.
2. **Return cannot take a label off.** With nothing turned, Return adds the highlighted label; taking one off needs a
   click or Shift+Return first and then Return. Rule 5. **Fix:** "Remove Label Travel" where every row selected has
   Travel, "Label As Travel" where none has it, both where some have it, each saying how many it changes ("adds to
   3", "removes from 2"), adding first; Enter makes every selected row match, one change, one Undo.
3. **The rows are bare names** ("Travel"), so the row does not say which way Enter goes. Rule 2. **Fix:** as item 2.
4. **The list waits for a read of the store** before it shows (`label_checks`, run as Ctrl+B is pressed): the dialog
   appears a moment after the key, and letters typed in between go to the list behind it. Rule 7 (gathered as the list
   opens). **Fix:** each row of the list carries its labels (the SDK's `custom_labels`, already in the rows it gives),
   so the counts are known when Ctrl+B is pressed.
5. **New Label “…” applies the checks as they stand** as well as making the label, so what Enter does on it depends
   on earlier clicks. Rules 6 and 9 (a creation row says what it makes). **Fix:** New Label “…” makes the label and
   adds it to the rows selected, nothing else; last, only without an exact match.
6. **The check states and their turning live in the core** (`Check`, `Check::toggled`, `label_changes`), so the Mac
   would build the same checklist. Rule 6. **Fix:** the core gives how many selected rows have each label, and the
   rows a count gives; nothing in it can hold a check.

## Move to…

7. **Rows are bare names** ("Receipts") while Go To's say "Move to Receipts": the same verb reads two ways, and the
   picker is a different list from Go To's rather than Go To narrowed to one verb. Rules 2 and 6 (in spirit). **Fix:**
   one list component; the picker's rows are Go To's move rows, "Move to Receipts", with "in Work" under a nested
   folder.
8. **A second dialog from Go To:** "Move to…" and "Label As…" in Go To close it and open another dialog, and Escape
   there closes everything rather than going back. Rules 1 (Escape goes back a level) and 2 ("Move to…  ›" opens the
   folders in the same place). **Fix:** both open their list in the same dialog with a "›" at the row's end; Escape
   or Backspace in the empty field goes back to Go To, with what was typed; from Ctrl+Shift+M or Ctrl+B the picker
   is the top level and Escape closes it.

## Go To

9. **Label As <name> can only add.** Go To's label rows are made with every label unchecked, so "Label As Travel"
   shows on rows that all have Travel (and does nothing), and there is no "Remove Label Travel". Rule 5. **Fix:** the
   label rows of item 2, in Go To as in the picker, from the same core function.
10. **Star and Unstar, Mark as Read and Mark as Unread on a mixed selection:** only Star shows when some rows are
    starred, only Mark as Read when some are unread; the opposite cannot be had from Go To. Neither row says how many
    it changes. Rule 5. **Fix:** both rows where the selection is mixed, adding first, each saying how many it
    changes ("stars 3", "unstars 2"; "marks 3 read", "marks 2 unread"); one row where the selection agrees.
11. **Unstar and Mark as Unread run the toggle** (`win.star`, `win.read`): on a mixed selection (once item 10 shows
    them) Unstar would star and Mark as Unread would mark read. Rules 2 and 5 (Enter makes every row match the row
    picked). **Fix:** each row runs its own direction; the toggle keys keep their meaning.
12. **The toggle keys on both rows:** Ctrl+D is shown on Star and on Unstar, Ctrl+U on both Mark rows, though the key
    does one of them (Star while any row is unstarred; Mark as Read while any is unread). On a mixed selection the
    other row's key would do the opposite of the row. Rule 2 (a row shows its key) and the test. **Fix:** the key
    shows on the row it does, decided by the same core function the key runs through; the other row shows none.
13. **A person's row searches their mail on Enter,** while a person has no one act people want most. Rule 3.
    **Fix:** "›" at the row's end; Enter opens, in the same dialog, the person at the top (name and address) and their
    actions, most used first, filtered by typing: Show Mail (what Enter did), New Message (the composer with the
    person in To), Copy Address. Show Contact, Edit Contact and New Event With come with the Contacts and Calendar
    windows. Escape or Backspace in the empty field goes back.
14. **Places are bare names** ("Receipts", kind Folder) beside "Move to Receipts": rule 2's and rule 4's examples word
    them "Go to Inbox", "Go to Receipts". Rule 2. **Fix:** "Go to Receipts", matched by the name alone as before.
15. **No "›" mark anywhere,** and a screen reader hears no mark. Rule 2. **Fix:** the mark at the row's end, dim, and
    "opens a list" in what a screen reader hears (as Vox's rule 2 has it).
16. **Ctrl+K with Go To open types nothing and does not close it** (the window's action finds Go To shown and adds
    empty text). DESIGN.md ("⌘K again or Escape closes it") and rule 1's keys that open or close the list. **Fix:**
    Ctrl+K closes Go To when it is open.
17. **Home and End move the caret, not the highlight.** Rule 1 lists them among the keys that move the highlight.
    **Fix:** Home and End move to the first and the last row.
18. **The last row, "Search Mail for “…”", shows no key,** though Ctrl+Shift+K is the key that does the same from
    anywhere, the key Go To exists to teach (purpose). **Fix:** it shows Ctrl+Shift+K. Ctrl+Shift+K pressed in Go To
    hands its text to the search field the same way (rule 1's key to another list).
19. **Undo is always offered,** also with nothing to undo; "Sort by Date" while the list is sorted by date, "Show
    Unread Only" while it shows only unread, and the like, do nothing. Rule 10. **Fix:** left out where they would do
    nothing.

## The command table

20. **No test that a title is unique, or that a row with a key shows it,** or that a key shown is the key that does
    the row. The table's own test checks names only. Rules 2 and 5. **Fix:** tests in the core: titles unique within
    what one context shows and across the table; every command with a key shows it where the selection agrees; on a
    mixed selection exactly one of a pair shows the toggle key, the one the key does.
21. **The table's context holds booleans** (`any_unread`, `any_starred`), so a row cannot say how many it changes.
    Rule 5. **Fix:** counts.

## What holds

- **Enter and a click act alike** in Go To and Move to… (rule 1); **the first row is highlighted from the start**
  and the list is gathered as it opens, people read in the background for the next opening (rule 7).
- **Commands that need a selection do not show without one;** Archive is left out in Archive, Move to Trash in Trash,
  Delete Forever… shows only in Trash and Spam and asks first (rules 4 and 10).
- **Move to Spam and Not Spam** are decided by the list's place, not the rows', so a selection is never mixed; search
  results (which leave Spam out unless the person's settings include it) offer Move to Spam (rule 5).
- **New Folder “…”** shows only when no folder has the name typed, last (rule 9).
- **Go To's last row** puts its text in the search field and lists the results there, to be triaged as any list
  (rule 11). The suggestions under the field are not built yet (ROADMAP.md, "Next").

## The docs

22. **`docs/shortcuts.md`, "Go To and pickers":** "A row's actions; back: Tab or Right; Shift+Tab or Left" (rule 1: no
    Tab or → for actions), "Forget a row shown before typing: Ctrl+Delete" (rule 1: no key that forgets a row; Forget
    is in Privacy), "Label As…: Space checks the row, Return applies" (rule 6), and Label As's row saying Shift+Return
    turns a check (rules 1 and 6). **Fix:** the rows as built: Enter, Escape and Backspace back, the "›" lists.
23. **`docs/parity.md`:** the pickers row says Label As is a checklist to be rebuilt; the "›" row says Designed.
    **Fix:** as built once fixed.
