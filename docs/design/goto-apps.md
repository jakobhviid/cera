# Go To across the family's apps

Decided with the maintainer on 2026-12-29. Not built. The same design holds for Vox Nubis (its `docs/palette.md`,
"Go To across the family's apps"), and for Verso when it joins. DESIGN.md, "The family's apps in Go To", is the short
form; this note has the reasons and what was not chosen.

## What it is

With Vox Nubis installed beside Cera, Go To in each has a tab for the other. Tab goes to the other app's list, with the
text typed so far, and Shift+Tab back. A person types "pet" in Cera, presses Tab, and sees Vox Nubis's Peters, each
row doing what it does in Vox Nubis's own Go To. The two apps work as one where the task crosses them, and each list
stays what it is.

## What a person sees

- **A strip at Go To's edge,** one entry per app: its symbolic icon and its name, the current one marked. A click is
  the same as Tab. A screen reader says the app and its place ("Vox Nubis, 2 of 2").
- **Go To always opens on its own app's tab,** whatever was shown last, so Ctrl+K then Enter does what it always did.
- **Tab and Shift+Tab** go round the apps. The text typed carries over, and is sent to the other app only then.
- **The order is fixed:** the app's own first, then the others by name. An app's tab is in the same place every day.
- **An app that is not running keeps its tab,** with one row, "Open Vox Nubis", which does that. A tab that came and
  went with the other app running would make Tab mean different things on different days.
- **An app that does not answer** shows a sentence in its tab ("Vox Nubis is not responding") and no rows. An app whose
  version cannot be spoken to says so the same way ("Update Vox Nubis to use it here").
- **Enter on a row** does it in the app that owns the row. Where that opens something, the owning app comes to the
  front and Go To closes; a "›" row opens its list in place, as in the app itself.
- **The strip shows at Go To's top level only.** In a level (a person's actions), in a picker (Move to…, Label As…)
  and in the search field's suggestions there are no tabs, and Tab does not switch.
- **With no other app of the family installed, or the switch off,** Go To is exactly as it is without this: no strip,
  and Tab as before.

## Another app's tab is thinner than the app

It shows what makes sense from outside: the places, the people and their actions, the events, the app's commands (New
Message, New Event, Preferences…) and the settings. It leaves out:

- **Commands on the selection.** The other app's selection is not on the screen, so the test fails: the person could
  not tell what "Archive" would archive.
- **"What is in view comes first".** Nothing of the other app is in view.
- **Shortcut keys.** A key shows only where it does exactly the row, and the other app's keys do nothing here.
- **The other app's message mode,** in the first version.

## Who does what

- **The app that owns a list delivers it:** it gathers what is searched when its tab opens, matches and ranks each
  text, learns from the picks, and acts on Enter. Its list in another app's Go To is ranked as its own is.
- **The app showing it only draws:** it sends the text, draws the rows it gets in Go To's own row (title, second
  line, kind, the mark), and sends back which row Enter was pressed on.
- **Its one duty towards the other app** is knowing whether it is installed, running and answering.

### Not chosen: the showing app ranks a copy

A copy of the other app's entries, ranked by the showing app with the same engine, would never wait on anyone. But an
app's list is more than its entries (Vox Nubis puts two call rows under its best match, in its own code), so the copy
would rank a little differently from the app's own Go To, and every app would have to carry the engine at a matching
version. What the copy protected is kept another way, below.

## Rules that keep it fast and still

1. **Rows hold still (rule 7).** The owning app gathers its set once, as its tab opens, and keeps it until Go To
   closes. One answer for each text replaces the list; an answer for a text already typed past is dropped.
2. **Enter never acts on an old list.** Pressed before the answer for the text now in the field has come, it waits
   for that answer, briefly, and then acts on its first row; if none comes in time it does nothing.
3. **Typing never waits.** Every call is asynchronous, with a deadline; the app's own tab makes no call at all.
4. **Nothing is sent until Tab.** Opening Go To and typing in the app's own tab cost what they cost today.
5. **No request to Proton or Nextcloud.** A list is answered from the store and Go To's engine. In Cera the answering
   side has a request-budget test (`tests/core/guard.rs`).
6. **Either app works alone.** With the other absent, older or newer, nothing but the other's tab is affected.

The times are the builder's to set and measure; as a start, an answer is expected within 100 ms, Enter waits up to
300 ms, and a tab says "not responding" after 1 s.

## The icon in the strip

Each app is shown by its **symbolic icon**, the one it already has for the top bar, notifications and empty states,
in the text's colour, dim where it is not the current tab:

| App | Icon | What it is |
|---|---|---|
| Cera | `dev.hviid.Cera-symbolic` | The top bar's icon, whatever DESIGN.md, "The icon", has it as: the rebrand of 2026-12-29 redraws it as a solid letter under the same name, and the strip follows |
| Vox Nubis | `dev.hviid.VoxNubis-symbolic` | The cloud with the waveform cut out, as in "No Conversation Open" and the top bar |

The strip shows the plain icon, never a state of it (unread's dot, sign in again, offline). No drawing is made for
the strip, by either app, and an app's coloured icon is never used there: its look is the
person's choice (App Icon) and would not sit beside another app's. The showing app takes the icon by its name from
the icon theme, where the owning app installs it, and shows the name alone where the theme has none (a build run
without an install). On the Mac it is the same drawing as a template image.

## Direct, not a standard

The two apps are integrated directly (maintainer, 2026-12-29). Immich Crosslink is a standard because apps that know
nothing of each other must agree; here one author has both, and the Mac's channel works only between one developer's
apps. So there is no announcement, no spec and no public name: each app knows the family's app IDs and looks for them.
Kept from Crosslink, because it costs little:

- **The messages are one small crate,** kept in Vox Nubis beside `quickpick` under MIT and copied whole into Cera
  with its revision, as `quickpick` is (Cera is AGPL, so the copy can only go this way). Open a tab, a text, the rows,
  Enter on a row, close.
- **A version in the first message, and unknown fields ignored,** since the apps are released apart.
- **One file of example messages** that both apps test against, as Crosslink's test links.
- **Nothing in the messages names an app,** so Verso joins by adding its ID.

Should an app from someone else want to take part, the crate and its examples are most of a spec.

## The channel

- **Linux:** an interface on D-Bus on each app's own name, beside its search provider. A call never starts the
  other app; "Open Vox Nubis" starts it as the desktop does. Where Enter brings the other app forward, the showing app
  hands over its activation token, as KRunner's runner takes one.
- **The Mac:** a socket in an App Group the family's apps share, as Cera's core and both apps' MCP servers use one.
  Not verified; it is checked before the Mac's Go To is built.
- **Not a URL scheme.** Any web page can open a link of a registered scheme, and Enter here can call a person.
- **A Dev build speaks to Dev builds only,** as its MCP socket never answers for an installed app.

**Flatpak impact:** each app's manifest gains `--talk-name` for the other's ID. Starting the other app from inside
the sandbox, and reading its symbolic icon there, are not verified. Cera has no D-Bus service file, so it cannot be
started by a call; whether it gets one for this is open.

## Settings

One switch per other app, in Preferences: "Show Vox Nubis in Go To", on by default while Vox Nubis is installed
(maintainer, 2026-12-29), and absent when it is not. Off, Cera shows no tab for it and does not answer it.

## Later, on the same channel

Not searches, so not tabs, but the same messages and channel:

- **Add Talk Meeting** in New Event: Vox Nubis makes the conversation and gives its link back.
- **Join Meeting** on an event whose link is a Talk link of a server Vox Nubis is signed in to opens the call in Vox
  Nubis, not the browser.

## Rule 1's wording

Rule 1 names the keys that switch Go To to another of its lists. Tab and Shift+Tab join them (maintainer,
2026-12-29): they move between the apps' lists and act on no row. "No Tab or → for actions" stands.
