# Calendars from the system: the rules for recurring events

Written 2026-12-29 for ROADMAP.md's 6H, before anything is built: one way, from a calendar of this computer's into one
chosen calendar of one Proton account, the system's calendar the truth for what it holds, as "Contacts in from the
system" (ARCHITECTURE.md) is for address books. Everything that sync settles holds here too (Cera's mark, the record in
the account's store, an empty or unreadable calendar stopping the run, more than five deletions asked first, every
deletion backed up first, a change made in Proton kept as a conflict with Use This Computer's and Keep Proton's,
Keep Proton's holding until the system's side changes again). This note settles only what a recurring event adds.
The guiding rule is the maintainer's: never lose a person's change; ask rather than guess.

**Decided:** the twelve rules below, and the two additions after them (alarms; a large first run), are the
orchestrator's choice of 2026-12-29, confirmed by the maintainer (2027-01-01, D-0035: "Recommendation Approved"),
every write in a form Proton's web calendar itself makes. Built on GNOME the same day (ARCHITECTURE.md, "Calendars
in from the system"; DESIGN.md, "Calendars from the system").

## How each side holds a recurring event

- **Proton** (the web calendar, `applications/calendar/src/app/containers/calendar/recurrence/` and
  `packages/calendar/import/`): a series is one event with an `RRULE`, its deleted occurrences `EXDATE`s on it, and each
  changed occurrence an event of its own with the series' UID and a `RECURRENCE-ID`, linked to the series' start. An
  import sends the series first and the changed occurrences after, refusing one whose series is missing or does not
  repeat. Changing "all events" in the web calendar deletes every changed occurrence; "this and following" ends the
  old series with an `UNTIL` and starts a new one under a new UID (the old one with `_R<date>`). `RDATE`, the organizer
  and the attendees are not imported.
- **The system** (Evolution Data Server, iCalendar as RFC 5545 has it): the same series and changed occurrences by UID
  and `RECURRENCE-ID`, an occurrence deleted as an `EXDATE` or as a changed occurrence with `STATUS:CANCELLED`, and
  "this and following" either as Proton makes it (the old series ended, a new UID) or as one changed occurrence with
  `RECURRENCE-ID;RANGE=THISANDFUTURE`. **Seen on the GNOME VM (2027-01-02), libecal's "this and following" on the local
  backend and on the CalDAV backend: always the first.** The old series is cut by its `COUNT` (with Evolution's
  `X-EVOLUTION-ENDDATE` parameter on its `RRULE`) and the later occurrences are a new series under a new UID, nothing
  linking them. `RANGE=THISANDFUTURE` is what other writers of iCalendar may send; Cera handles both.

## The rules

1. **A series is the unit, its parts are kept one by one.** Everything with one system UID (the series and its changed
   occurrences) is one series in Proton under one mark, `cera-system-<calendar>-<event>` (two SHA-256 tags, as a
   contact's), the parts told apart by `RECURRENCE-ID` as an instant. The record keeps each part: its Proton ID, a key
   of the system's part as last written, a key of what was written, and Proton's `ModifyTime`. A conflict is held for
   the whole series and names the parts that differ ("Changed in Proton: the occurrence of 5 January"). *Why:* the
   parts are bound together (an occurrence's `RECURRENCE-ID` points into the series' rule and start, and Proton deletes
   the changed occurrences on an "all events" change), so one side's series with the other side's occurrences can make
   occurrences neither side has. The person sees one event, and chooses once for it.

2. **A change made in Proton to any part is a conflict for the series**, whatever the system did: a part whose
   `ModifyTime` moved and whose key is no longer what was written, a part with the mark that the record lacks (an
   occurrence changed in Proton is a new event under the series' UID), a part in the record that Proton no longer has.
   Nothing in that series is written until the person chooses; other series go on. *Why:* the system is the truth only
   for what it says; a change in Proton is the person's too, and silently writing over it is what the rule forbids.
   Disjoint changes (one occurrence on each side) are not merged by Cera: merging is a guess about which change the
   person meant to keep.

3. **A series changed on the system is sent as it now is, whole.** The series is put in place of Proton's (by its
   Proton ID, ten to a request in the import's order: series first, changed occurrences after), every changed
   occurrence the system still has is put again linked to the new start, and those the system no longer has (EDS's
   apps drop them when the rule or start changes, as Proton's do) are deleted in Proton. *Why:* the system's series is
   the truth for its occurrences; sending only the series would leave Proton's old occurrences pointing at a rule that
   moved.

4. **One occurrence changed on the system sends that part alone.** A new or changed occurrence is one event, linked to
   the series' start as the import links it; the series is not sent unless it changed too. An occurrence whose series
   Proton refused is not sent and is named with the series' reason. *Why:* the fewest requests (PRINCIPLES.md, 13) and
   nothing of the series written for no change.

5. **An occurrence deleted on the system becomes an `EXDATE` on the series in Proton.** A changed occurrence with
   `STATUS:CANCELLED` is read as the occurrence deleted (an `EXDATE`, as the web calendar deletes one occurrence of the
   person's own event), and a changed occurrence Cera made there earlier is deleted in Proton. A deleted occurrence
   counts toward "more than five deletions" as a whole series does. *Why:* that is Proton's own form for a deleted
   occurrence, and losing eight Mondays of a meeting is as much a loss as losing eight events.

6. **Anything that takes away from Proton is backed up first**, not only deletions: before any part Proton has is put
   in place of or deleted (which covers every change that takes occurrences away: an `EXDATE` added, the rule changed,
   shortened or ended, a changed occurrence deleted), the series as Proton has it is written to the run's `.ics` in
   `system-calendars/backups` (the export's writer, with its reminders; 0700 and 0600, as the contacts'). A series
   whose parts cannot be read whole is not changed in that run, and a backup that cannot be written stops every
   replacement and deletion of the run. *Why:* a series' change can delete occurrences, which a contact's change
   cannot.

7. **"This and following" on the system is shown in Proton as Proton makes it.** Ended as a new UID: the old series is
   a series changed (rule 3: its rule now ends, and changed occurrences after the end are deleted, backed up first),
   the new one a series made under its own mark. Written as `RANGE=THISANDFUTURE`, which Proton cannot hold: Cera
   sends Proton's own split, the old series ended with an `UNTIL` at the end of the day before (in the series' zone;
   a `COUNT` becomes the occurrences left before it) and a new series from that occurrence under the old mark with
   Proton's `_R<date>` suffix (the `RECURRENCE-ID`'s date and time, as `_R20270118T090000`), the changed occurrences
   and `EXDATE`s from it on moved to the new series; should that leave no occurrence, or Proton refuse it, the series
   is named as not copied and Proton's copy stays as it was. A split made in Proton shows to Cera as a change in Proton
   (rule 2) and a series with a mark Cera did not make, which is Proton's own and never touched. *Why:* Proton shows
   what the system shows, in the form the web calendar already reads and edits.

8. **Deleted on one side and changed on the other is a conflict, never a guess.** Each case and what each choice does:
   - An occurrence deleted on the system, changed in Proton: Use This Computer's deletes it (backed up first); Keep
     Proton's keeps Proton's occurrence.
   - An occurrence changed on the system, deleted in Proton (an `EXDATE` added there, or its event deleted): Use This
     Computer's puts it back; Keep Proton's leaves it out.
   - The series deleted in Proton while the system still has it: Use This Computer's makes it again under its mark;
     Keep Proton's leaves it out of Proton.
   - The series deleted from the system after a change in Proton: Use This Computer's deletes it (backed up first);
     Keep Proton's leaves it in Proton, no longer the system's.

   Keep Proton's holds until the system's series changes again, when rule 3 sends it as the system has it, as with a
   contact. *Why:* both are changes the person made; only they know which one they meant.

9. **Times are compared as written, occurrences matched as instants.** A part's key is made of its properties as they
   are written (each `TZID` as Proton names it, the import's `supported_zone`; an all-day date as a date), less
   `DTSTAMP`, `SEQUENCE`, `LAST-MODIFIED`, a `VTIMEZONE` and Proton's own, so a new zone database or a change of
   daylight saving time is never taken for a change. A `RECURRENCE-ID` or `EXDATE` written in another zone than the
   series' start is linked to the start's zone as the import links it, and compared as an instant, so the same
   occurrence is found whichever zone each side writes it in. A time written with no zone is read in this computer's
   zone when it is first written and when its event changes, never again for a change of the computer's zone alone. A
   zone Proton does not keep, whatever the import cannot map, has the series named as not copied. *Why:* the system
   shows a floating time in the computer's zone, and an event should change in Proton only when the person changed it.

10. **What Proton cannot hold is said, never dropped in silence.** A rule Proton refuses, a series whose rule leaves no
    occurrence, and a series with `RDATE`s (Proton keeps none) are named under "Events not copied" with why, the last
    copied without its extra dates; each is tried again once the system's event changes. A changed occurrence the
    system has with no series (an invitation to one occurrence, as CalDAV gives) is copied as an event of its own,
    under a mark of its UID and `RECURRENCE-ID`, and becomes the series' changed occurrence if the series appears.
    The organizer and the attendees are left out as the import leaves them out (a copy is never an invitation, and
    nothing is sent to anyone). *Why:* the person learns what Proton does not show, and the system's events reach
    Proton as far as Proton can hold them.

11. **With the record lost, the series is found again by its mark and nothing is deleted.** A series whose parts all
    match is noted with no request; one that differs in any part is a conflict for the person (rule 8's choices); no
    part is deleted in that run, as with a contact. *Why:* a rebuilt record knows nothing of what was in step, so it
    may only add.

12. **One unreadable part holds back its whole series.** A part EDS gives that cannot be read (a broken rule, a
    `RECURRENCE-ID` that cannot be linked) leaves that series as it is in Proton for the run, named with why, and is
    never taken for a deletion; an empty or unreadable calendar stops the run before anything is planned. *Why:* a
    series sent without one of its parts deletes that part in Proton.

## Two additions

- **Alarms follow Proton's import.** A `VALARM` Proton can hold is kept as one of the event's notifications, as the
  web import keeps it (`getSupportedAlarms`: a display or email alarm before the start, at most ten); one it cannot
  (after the start, from the end, a sound, past the tenth) is named under "Events not copied in full" by rule 10
  ("1 reminder Proton cannot keep was left out"), never dropped in silence. A reminder is part of a part's key, so a
  reminder changed on the system is a change, and one changed in Proton a conflict.
- **A large first run is paced and shown.** The first run over a large calendar goes at the import's pace, ten events
  to a request with the import's pause between, the series before their changed occurrences; 2,000 events (200 of
  them weekly series, 100 with a changed occurrence) are 211 requests, the web app's import of them
  (`tests/core/guard.rs`, `calendars_from_the_system_keep_to_their_budget`). The run is on the core's runtime, never
  the window's thread, and Preferences shows its progress ("Syncing: 12 of 211 steps"); each request's answer is
  recorded as it comes, so a quit part way loses nothing and the next start goes on.


## On the Mac: what macOS gives, measured

Measured on test VM 2 (macOS 27.2.1, no iCloud account signed in) on 2027-01-01 for ROADMAP.md's MP, with the core of
a Dev build (`Cera Mail Dev.app/Contents/Helpers/Cera.app`, sandboxed, hardened runtime) asking before it opened
anything of Proton's.

- **Who is asked for, and by whom.** The core asks (EventKit's `requestFullAccessToEvents`, the Contacts framework's
  `requestAccess`), and macOS asks the person in the outer bundle's name: "Allow “Cera Mail” to access your calendar?"
  and "…your contacts?", with the usage strings of Cera Mail's Info.plist. TCC takes the app that holds the helper as
  the one asked for, and refuses to ask at all ("Policy disallows prompt", the request answered no at once) unless the
  outer bundle, Cera Mail, holds `com.apple.security.personal-information.calendars` and `.addressbook` as well as the
  core. So both carry them and both carry the usage strings; Cera Mail's own code never calls EventKit or the Contacts
  framework, and the grant, one per person, is listed under Cera Mail in System Settings, Privacy & Security. Full
  access is what the calendar's sync needs (reading another app's calendars); write-only access would do for the
  mirror alone.
- **The local source is there, and is told apart by its kind.** With no account signed in, EventKit's sources are
  "Default" of kind `local` (which Calendar.app shows as "On My Mac"), a subscribed one and the birthdays; the default
  calendar for new events is in the local source. A calendar made there by the core (`EKCalendar` with the local
  source, `saveCalendar`) can be written, and shows in Calendar.app under On My Mac with its name and colour. iCloud's
  calendars are a source of kind `calDAV`; the mirror takes only the source of kind `local`, by its kind and never by
  its title (which is "Default" here) nor the default calendar's source, and with none it offers no mirror. **Not
  proved:** that the local source stays once iCloud's calendars are on, since the VMs have no iCloud account; a Mac
  where it is gone shows the rows off and says why, and never writes elsewhere (PRINCIPLES.md, 5). A calendar made by
  an app cannot be made read-only in EventKit: Calendar.app lets the person change a copy, and the next change in Cera
  writes over it, as the copy's words say.
- **What EventKit says of a repeating event.** No iCalendar text: each event's fields, its `EKRecurrenceRule`s, and a
  changed occurrence as an event of its own, `isDetached`, with its `occurrenceDate` and an identifier of the series'
  with `/RID=` and the occurrence's time added. **A deleted occurrence leaves no trace** (no `EXDATE`): it is simply
  missing from the occurrences a range lists, so the Mac finds it by expanding the rule over the range and taking the
  occurrences that are neither listed nor changed. **"This and following"** changed in Calendar.app or through
  EventKit (`.futureEvents`) ends the old series (its `COUNT` cut, here from 8 to 4) and starts a new one under a new
  external identifier, which is rule 7's first case, as Proton makes it. A reminder is an `EKAlarm`; the series' time
  zone is kept (`Europe/Berlin` as written).
- **The Contacts framework.** The local container is of kind `local` and has no name of its own (an empty
  `name`), which Contacts shows as "On My Mac", and so does Cera; iCloud's would be a CardDAV one. A
  card comes as vCard 3.0 from `CNContactVCardSerialization`, with **no UID** in it (only `PRODID`), so the Mac names
  each card by the contact's `identifier` (`…:ABPerson`), which is stable for the contact's life. The notes were
  readable with no entitlement of their own.
- **A server on loopback from the sandbox.** With `com.apple.security.network.server`, the core binds and listens on
  `127.0.0.1` and `[::1]`, port 8232, and is answered from other processes on both.
- **macOS's own DAV client takes the server, with Digest and the homes at the root.** Calendar's Add Account (Other
  CalDAV Account, Advanced: the username, the password, `localhost`, `/dav/`, the port, SSL off) and Internet Accounts
  use the same client, CoreDAV, in `accountsd` and `dataaccessd`. Offered Basic alone, it gets the 401 and gives up
  ("Cancelling authentication challenge for insecure connection using basic authentication"), and the sheet says
  "Unable to verify account name or password": it sends no password by Basic over plain http, even to `localhost`.
  Offered Digest, it answers with Digest. Signed in, it takes the path it was given as the principal and asks it for
  `calendar-home-set`, never following `current-user-principal` to another path ("Missing calendar home" otherwise).
  So the server offers Digest (RFC 7616, MD5, `qop=auth`) before Basic, every other client keeping Basic, and the
  root gives the signed-in account's homes as the principal does (ARCHITECTURE.md, "The local CalDAV and CardDAV
  server"). With both, Calendar lists the account's calendars under "Localhost" with their events, the account's
  name from the principal, refreshed every 15 minutes by the person's setting there. **Not yet seen:** Contacts' CardDAV
  account (the same client, so expected to behave alike), and an event changed from Calendar. Internet Accounts' own
  sheet in System Settings takes no synthetic click, so it was not driven; it is the same client behind it.

### Measured with the build (MP2, 2027-01-01)

On test VM 2, with the Dev build's core and lab account A, over EventKit through Cera's adapter:

- **The identifiers hold.** The `calendarItemIdentifier`s the commit gave stayed each record's through the later
  passes (changes and removals found their records by them), and no record was written twice. Whether one read before
  the commit is always the one after it was not seen apart: a write cut short between the two is the fake store's
  test alone.
- **A series' record is its first occurrence.** `calendarItem(withIdentifier:)` gives the series with its rule and the
  first occurrence's start, so expanding the rule from it gave exactly the occurrences Calendar lists; the one deleted in
  Calendar ("Delete Only This Event") was the only one missing, and became the only `EXDATE` in Proton.
- **The mirror's series is one repeating event** in Calendar (the lab account's weekly event on each Friday), its
  calendar in the Proton calendar's name under On My Mac.
- **Calendar's own Import** of an `.ics`, with New Calendar… chosen, makes a calendar in the local source: the easy way
  to make a test calendar by hand.
- **Not seen:** an all-day event or a floating time through EventKit (the fake store covers both), and "this and
  following" changed in Calendar on a synced calendar.
