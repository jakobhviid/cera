# Cera on the Mac: three apps and one core process

How Cera Mail, Cera Calendar and Cera Contacts are three apps on the Mac, each with its own Dock icon, over one process
that owns the accounts. The design the Mac app (ROADMAP.md, M3) is built on; nothing of it is built. Written
2026-12-29 for the maintainer's approval before any Mac code. `docs/design/mac.md` says how each window looks and
behaves; this says which process each part runs in, and why.

**The maintainer's decision** (2026-12-29, settled): three separate apps on the Mac, each its own Dock icon, as on
Linux, where one process shows three launchers with their own icons and running dots (ARCHITECTURE.md, "The app ID of
each window"). "I cannot leave the idea behind that it should be 3 separate icons", and "the background process thing
and multiple icons we should consider before we write our code". The Mac gives one Dock icon to one process, so the
three icons need a process model. This is it.

Claims marked **to prove** are what the first package (ROADMAP.md, M3, 7A) checks on the macOS test VM before
anything rests on them.

## 1. The shape

```
 Cera Mail ──┐        Cera Calendar ──┐        Cera Contacts ──┐      (three apps: windows, menus, Dock icons;
 (SwiftUI)   │        (SwiftUI)       │        (SwiftUI)       │       no session, no key, no network)
 cera-client │        cera-client     │        cera-client     │
             └──────────── XPC ───────┴──────────── XPC ───────┘
                                      │  Cera's own messages (cera-wire), the build checked at hello
                        Cera (the core process: a launchd agent, no Dock icon)
                        the menu bar item · notifications · Sparkle · the Keychain
                                      │ uniffi
                        cera-bridge ─▶ cera-core ─▶ Proton's SDK ─▶ Proton
```

- **The core process** ("Cera", `dev.hviid.Cera.Core`) owns every account's session, the unlocked keys, the stores,
  the event loop, the request guard and all fetching, the notifications, the menu bar item and the updater. It is the
  only process that ever talks to Proton or opens a store.
- **Three apps** (`dev.hviid.Cera` for Mail, `dev.hviid.Cera.Calendar`, `dev.hviid.Cera.Contacts`: Linux's IDs) each
  own their windows, their menu bar, their Dock icon and badge, their Settings window and their keys. They hold no
  session, no key and no copy of the store: every row they draw comes from the core process, as every window on Linux
  draws what the core says (ARCHITECTURE.md, "How state reaches the windows").
- **One build, one bundle tree, updated as one** (section 7).

**Why one owner of the session:** Proton rotates the refresh token on each refresh, so two processes sharing a session
sign each other out (ARCHITECTURE.md, "The process and its windows"); and AGENTS.md's rule, never more requests than the
person's own use, is kept by construction only if one process fetches: three event loops would ask Proton three times
for the same change. With one owner, three apps open cost Proton exactly what one window on Linux costs, and the
request guard (ARCHITECTURE.md, "The request guard") sees every request Cera makes.

## 2. What the core process is, and why

**A per-user launchd agent, registered with `SMAppService.agent(plistName:)`, with an on-demand Mach service.** Its
property list is in the core's own bundle (`Contents/Library/LaunchAgents/dev.hviid.Cera.Core.plist`, its program the
bundle's executable through `BundleProgram`), naming one Mach service under the shared App Group,
`<team>.dev.hviid.Cera.core`, so that the sandboxed apps may look it up (an App Group prefix lets a sandboxed client
reach a service with no temporary exception; **to prove**, since the forums report the format matters). It has
`KeepAlive` set to restart it only after a crash (`SuccessfulExit` false) and a `ThrottleInterval` of 60 seconds, and
no `RunAtLoad`.

Why this kind:
- **launchd guarantees one instance.** A job has at most one process, so two apps opened at once cannot start two
  cores; no lock file, no election.
- **Started on demand.** The first app to connect starts it; nothing has to be launched first or kept running in
  case. A notification's click, the login item and the menu bar's own life all meet the same one process.
- **Restarted after a crash,** never after a clean quit, so Quit Cera stays quit. A crash loop is held to one start a
  minute by `ThrottleInterval`, and each start asks Proton only what is missing or stale (the store is a cache, and a
  start's budget is in `tests/core/guard.rs`), so a crashing core cannot become the loop of 2026-12-27.
- **A bundle of its own,** an app bundle with no Dock icon (`LSUIElement`), so it can post notifications under a name
  and icon (`UNUserNotificationCenter` wants a bundle), own a menu bar item, show Sparkle's window and hold the Keychain
  item under its own entitlements.
- **macOS lists it** under System Settings, General, Login Items & Extensions, "Allow in the Background", as "Cera",
  and says so once when it is registered ("Background Items Added"). That is honest: Cera does run in the background,
  as Linux's Background Apps lists it.

**The cost, and how it is met:** the person can turn "Allow in the Background" off, and then launchd will not start
the core, so no app can open. The apps then show, in place of their content, one page: "Cera cannot start its
background part. It is turned off in System Settings, Login Items." with Open Login Items
(`SMAppService.openSystemSettingsLoginItems()`). How the app learns it: the connection fails, the app opens the core's
bundle through Launch Services (below, "Every other launch is a messenger"), which reads its own `SMAppService` status,
writes it to `core-status.json` in the App Group container and quits; the app reads the file (Verso's way for an
extension's status: a file outlives the process and needs no connection).

**Not chosen:**
- **An XPC service** (`Contents/XPCServices`). It is private to the app that embeds it: three apps would start three
  services, three sessions. And it ends with its app, so no reminder fires once the apps quit.
- **The login item as the owner** (`SMAppService.loginItem`, a helper in `Contents/Library/LoginItems`). It runs at
  every login while registered and the system keeps it alive, so the owner would have to be on at login, against
  Open at Login being offered once and off by default (ARCHITECTURE.md, "Notifications and running in the background").
  The login item stays, but only as the waker below.
- **A helper started by Launch Services, reached by a Unix socket in the App Group container.** It works sandboxed
  and needs no launchd entry, but one instance needs a lock file, nothing restarts it after a crash, nothing starts it
  on demand, and the peer check is hand-made (`LOCAL_PEERTOKEN`, then a code check). It is the fallback should 7A find
  the Mach service blocked; nothing else in the design changes with it, since the messages are the same.
- **One of the three apps as the owner, the others its clients,** with the owner moving when it quits. A handover in
  the middle of a send or a fill, and reminders that stop when the owner's app quits; rejected.
- **Three full apps, each with its own core:** three sessions signing each other out, three event loops, three times
  the requests. Rejected by AGENTS.md alone.
- **One process with three Dock icons:** a process has one Dock tile; `NSWindow.dockTile` is a minimised window's,
  not an app's. Not possible.
- **Chrome's remote windows** (below, "Precedents"): one process drawing every window and thin processes hosting
  them for their Dock identity. It would keep one process for the logic, but it is Chromium's own machinery (RemoteCocoa
  bridging every view across processes), which SwiftUI has no counterpart of.

### Every other launch is a messenger

The core's bundle can also be started by Launch Services: a notification clicked while the core is not running
(reminders scheduled ahead with the system fire with no core, mac.md 3.8), the first app finding no registration, or
the login item. Such a process is not the launchd job (it holds no Mach service), so it never opens a store. It
registers the agent if it is not registered (`SMAppService.agent(...).register()`, which only the core's own bundle
can do for its own property list), connects to the Mach service (which starts the job), hands over what it was started
for (the notification's answer, "the person asked for Mail", "a login"), and quits within a second. One rule, so no
path can make a second owner. **To prove:** that a launch by Launch Services and the launchd job of the same bundle
meet as this says, and that the system's notification answer reaches the messenger.

## 3. How the apps talk to it

**XPC to the core's Mach service, carrying Cera's own messages.** Each app opens one `NSXPCConnection` to
`<team>.dev.hviid.Cera.core` at launch and keeps it. The connection is two-way, through one small protocol on each
side (`deliver(_ message: Data)`), and XPC delivers in order on a connection. The core accepts a connection only from
Cera's own signed code (`NSXPCConnection.setCodeSigningRequirement`, macOS 13: Cera's team and one of the four bundle
IDs; a Dev build's own IDs for a Dev build), so no other process on the Mac can read mail through it.

**The messages are Rust's, not Swift's.** What crosses is defined once, in a new crate `shared/cera-wire` (serde
types, no dependency on Proton's SDK), and both ends are Rust: the core's side is `cera_core::remote` (the service,
over the real core), the apps' side `shared/cera-client` (through UniFFI, as small as serde and the diffs need). Swift
only carries the bytes between XPC and the two libraries. Why:
- **One definition,** tested on Linux in the gate: the service and the client joined by an in-memory pipe, over the
  real core and the fake Proton (`tests/core/remote.rs`), as the MCP server's whole conversation is tested end to end
  (ARCHITECTURE.md, "Cera for AI agents"). A Swift protocol per question would be a second API to keep in step,
  untested where the gate runs.
- **The apps never link Proton's SDK.** A window process holds no key, no store and none of the SDK's code: a body's
  HTML cannot reach a key from where it is drawn, and each app stays small (the SDK's debug build is about 400 MB of
  test binary; three copies of it in a disk image would not be).
- **The service lives in `cera-core`,** not in the bridge, so its tests are in the core's one test binary
  (ARCHITECTURE.md, "Testing": each test binary links the whole SDK). Linux does not use it; the crate it adds is
  small and has no platform code.
- **The encoding** is serde's JSON for a start (already a dependency, readable in a log when debugging), the same build
  at both ends; a binary encoding only if measured to matter.

**Not chosen:** a Swift `NSXPCConnection` protocol with a method per call (above); Apple Events between the apps, which
need the person's consent to automate another app and are slow; Distributed Objects, deprecated; the apps reading the
stores themselves, against one owner (and SQLCipher's stores are opened by one process at a time, as the SDK keeps
them).

### What crosses

| Kind | From | What |
|---|---|---|
| **Hello** | app | Its kind (Mail, Calendar, Contacts), version and build. A different build is refused with "Cera was updated; this app restarts" and the app restarts as the bundle on disk is now, so an app and a core of different builds never talk |
| **Views** | app opens, core feeds | ARCHITECTURE.md's views as subscriptions: a place's rows, a thread, a week, the calendars, a contact list, a card, the sidebar's places and counts, the accounts and their standing, the window's notices (`cera_core::states`), the tray's `Summary`, the settings. A snapshot, then changes by stable key; closing the view, or the connection, drops it. Every feed reads the store only |
| **Reads** | app asks | A message's body (HTML, for the app's `WKWebView` and its scheme handler), an inline picture's bytes, a sender's picture, an attachment opened or dragged out (decrypted into the App Group's `attachments` folder, section 6), a contact's photo |
| **Commands** | app asks | The core's commands with their parameters, keyed by account and Proton's IDs (`cera_core::commands`, `calendar_commands`, `contacts_commands`, `composer_commands`): archive, move, label, send, save a draft, save an event, answer an invitation, edit a card, the settings' changes. The answer is the core's (done, undo token, or refused with its words) |
| **Go To** | app asks | The text typed and the app's context (`cera_core::one_list::Context`: the window, what is in view and selected); the core's rows back, ranked; a row picked; a level opened ("›") and closed (section 4) |
| **Sign-in** | app asks, core feeds | Begin (the page's address and the code to show; the app opens the browser from the front), the wait and its end, Cancel |
| **What the app shows** | app tells | Which windows are open and shown, whether the app is in front, the conversation in the key window (the notifier's "not while that thread is open in front of them"), whether an editor or composer is open (`update_restart`), for the event loop's pace (30 s while a window is in use, 60 s behind) and the MCP server's `get_state` |
| **Routed to an app** | core tells | "Show message", "show event", "show contact", "compose to", "open draft", "new event with", "present your window", "prepare to restart", "quit": the links of DESIGN.md, "How the windows link", delivered to the app whose window it is (section 4) |
| **Changes** | core feeds | Accounts added and signed out (`Core::signed_out` at once), the request guard's word (a loop stopped, said once), the build changing |

**What the bridge must expose** (`shared/cera-bridge`, UniFFI, used by the core process alone): the core opened with
the platform's parts as foreign traits (the Keychain as `Keyring`; opening a URL; posting, withdrawing and scheduling
a notification; the menu bar item's drawing; the login item's switch; EventKit and the Contacts framework later), the
notifiers' decisions, the tray's `Summary`, Sparkle's restart rules (`update_restart`), and the service's entry point,
handed each XPC connection's bytes. `cera-client` (the apps) exposes the views as Swift objects with `AsyncStream`s of
changes, the reads and commands as async calls, Go To, and the routed commands as one stream the app's model follows.
The record types the windows draw are `cera-wire`'s, so Swift sees the same types in both libraries.

## 4. Go To, one list across the three apps

Go To stays one list in every window of every app (DESIGN.md, "What Go To is for, and its rules", "One list,
everywhere"; `cera_core::one_list`), **served by the core process:** each keystroke sends the text and the app's
context, and the core answers with the rows, ranked and learned as on Linux (`quickpick`), so Cera Mail's, Cera
Calendar's and Cera Contacts' lists are the same list, and the same as GNOME's. An XPC round trip is well under a
millisecond; ranking every contact of every account is the core's work on Linux already.

**An action that belongs to another app is routed to it.** Picking "Show in Calendar" on an event in Cera Mail's Go To,
or a person's New Event With…, makes the core deliver the command to Cera Calendar, starting it if it is not running
(`NSWorkspace.openApplication`, with the command waiting in the core for the app's hello). The asking app, which is in
front, gives up the activation to the other (`NSApplication.yieldActivation(toApplicationWithBundleIdentifier:)`,
macOS 14's cooperative activation), so Calendar comes forward with its window at the event, as the click asked. The
row's words do not change: a row says what Enter does, wherever it is met.

The test every list must pass, quoted from DESIGN.md:

> **The test** every list and every change to one must pass: **from what is on the screen, can the person tell exactly
> what Enter will do, without remembering anything done earlier in the list?**

Three apps do not change the answer: no row gains a modifier, a mode or a hidden key, and "Show in Calendar" opens the
Calendar, which is now an app of its own, exactly as the row says. Go To's levels ("›") stay inside the card of the
app that opened it; only an act that shows another app's window leaves it.

The same routing serves every link between the windows (DESIGN.md, "How the windows link": the person popover's
actions, an invitation's Show in Calendar, Show Invitation in Mail, Email Attendees…, a contact's Show Mail) and every
route in from outside: the menu bar item, a notification, the Dock menus, the Window menu's ⌥⌘1 to ⌥⌘3, `mailto:` and
`.ics` opened from Finder. **Drag and drop between the apps** goes through the pasteboard, as between any two Mac apps:
the source writes its item's key (account and Proton's ID, a type of Cera's own) beside the public type (`.eml`,
`.ics`, `.vcf`, "Name <address>"), and the target asks the core for the rest (docs/design/drag-and-drop.md).

**To prove:** that the system lets the yield and the activation through from Go To, from a menu bar item's click and
from a notification's click (the core process, not in front, cannot activate an app it did not yield to).

## 5. The life of the processes

**What starts the core:** the first app opened (its connection); the login item at login, when Open at Login is on; a
notification clicked while it is not running (its messenger, section 2). Nothing else starts it, and an update does not
start one that was not running.

**At login,** with Open at Login on: the login item (`SMAppService.loginItem`, a helper in the core's bundle,
`Contents/Library/LoginItems`, as Vox Nubis's `mac/LoginItem/main.swift`, measured there on the VM) connects to the core
and quits. The core starts with no app and no window, as Linux's `cera --background` does: the menu bar item,
notifications and reminders. Why a helper rather than `RunAtLoad`: the agent must be registered for on-demand starts
whether or not Open at Login is on, and its property list cannot change; Vox Nubis measured the login item path
sandboxed, and it shows in Login Items as the person expects.

**When one app quits** (⌘Q, Quit Cera Mail): its connection closes, so its views close and its subscriptions go; what
the store holds is unchanged and the other apps go on. The core slows the event loop to its background pace once no
app has a window in use.

**When every app has quit:** the core runs on, as Linux's Run in Background does (on by default): the menu bar item,
notifications, reminders and the background poll of the calendars. Settings, General, **Keep Running in the
Background** (Linux's Run in Background, the same core setting) turned off makes the core quit once the last app has,
after a message on its way has gone (`sending::in_flight`, the rule of "Restarting for an update").

**Quit Cera** (the menu bar item's last row; each app's app menu, below its own Quit, with no key; the Dock menus):
asks each app to quit (a composer saves its draft as closing does), waits for a message on its way, then quits the core.
launchd does not start it again: it exited cleanly.

**⌘Q quits the app it is pressed in,** as on every Mac: Quit Cera Mail. That is the Mac's meaning of ⌘Q, and the
person with three Dock icons expects each to quit alone (open question 7).

**An app with its last window closed** stays running in the Dock, as Mail, Calendar and Contacts do; Cera Mail keeps
its unread badge there. Since the core does the background work, no app has to stay for notifications, so
"Stay in the Dock without a Window" is not needed on the Mac (open question 9).

## 6. The parts each process holds

### The menu bar item

In the core process, since it must be there with no app open (DESIGN.md, "The tray and the menu bar item", package 6I's
design: one flat menu, the same rows as Linux's tray, the core's `Summary`). A `MenuBarExtra` with the menu style, or
an `NSStatusItem` if a scene in an app without windows proves awkward (**to prove**). Each row routes as Go To does:
"Inbox: 12 Unread" and a message row open Cera Mail at the place or message, an event row and "Invitations (2)…" open
Cera Calendar, New Message, New Event and New Contact the right app's new item, "Mail", "Calendar" and "Contacts" the
apps. Settings… opens Settings in the app last in front, else Cera Mail's. Show in Menu Bar off hides it; the core
runs on.

### Notifications

**Posted by the core process,** under its bundle: "Cera", with Cera's mark. The core already decides them
(`cera_core::notify`, ARCHITECTURE.md, "Notifications and running in the background"), withdraws them when handled
elsewhere, and answers their buttons with no app open (Archive, Mark as Read, Accept, Maybe, Decline, Snooze, through
the core's own paths and budgets). A click routes to the app whose window it is (section 4): a message to Cera Mail, a
reminder or an invitation to Cera Calendar, "Sign in again" to the app last in front. One permission to ask, at the
first sign-in (mac.md 3.7), one entry in System Settings, Notifications, and Cera's own Settings, Notifications for the
kinds. The communication notification for mail (`INSendMessageIntent`) and the time-sensitive reminder are the core
bundle's entitlements. Reminders for the next 24 hours are scheduled with the system ahead (mac.md 3.8), so they fire
if the core has quit; their click starts the core's messenger.

**Not chosen:** each app posting its own kind under its own name. An app would have to be running to post, so the core
would start Cera Mail for each new message, putting it in the Dock unasked, and the person would be asked three
times for permission. Chrome's installed web apps faced the same and started their app shims to post under their names
(**unverified** how far that went); Cera prefers one quiet poster.

### The Dock

Each app has its own Dock icon, running dot and menu, and appears in ⌘Tab and Mission Control as its own app. **Cera
Mail's badge** is the unread count (Inbox Only, All Unread, None: Settings, General), set on its own tile
(`NSApp.dockTile.badgeLabel`) from the core's count, while it runs; badges through `UNUserNotificationCenter` belong to
the poster, the core, which has no tile. **Cera Calendar's badge** is the invitations waiting, as Calendar.app's.
Cera Contacts has none. The Dock menus: Mail's New Message and New Viewer Window, Calendar's New Event, Contacts'
New Card, and in each the other two apps.

### The Keychain

**Only the core process uses the Keychain.** The one session key (ARCHITECTURE.md, "What is kept, and where") is a
generic password in the data-protection Keychain (`kSecUseDataProtectionKeychain`), in the access group
`<team>.dev.hviid.Cera` that the core's entitlements alone name, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`,
as Vox Nubis keeps its app password ("The Keychain", measured on the VM): readable at a login start, never carried to
another Mac. The apps have no Keychain entitlement: they hold no secret, so a window process with a message's HTML in
it cannot ask for one. One access group, held by the one process that needs it.

**The locked-keyring lessons apply** (ARCHITECTURE.md, "A locked keyring stops the start, and loses nothing"): an
answer that is not the key (`errSecInteractionNotAllowed`, an empty item) is a locked Keychain, never "nothing kept",
through `cera_core::keyring::kept` as on Linux; a new key is never written over a kept one, and no store is removed for
it. The apps then show "The Keychain Is Locked" with Try Again, which asks the core to open again. The data-protection
Keychain asks the person nothing in normal use, so this is rare (mac.md 3.9).

### The sandbox and the App Group

**All four are sandboxed,** with the hardened runtime, as Vox Nubis is from the start. The App Group
`<team>.dev.hviid.Cera` (team-prefixed, which needs no provisioning entry, as Verso found) is shared by the four and
holds only what must cross as a file:
- `attachments/`, the decrypted files an app opens with Quick Look, saves or drags to Finder, the person's alone
  (`0700`), cleared when the core opens and closes, as on Linux;
- `core-status.json`, the core's registration and state for an app that cannot connect (section 2);
- `mcp.sock`, the MCP server's socket (ARCHITECTURE.md, "Cera for AI agents"; docs/parity.md's row), served by the core.

**The stores are in the core's own container,** never the group's: no app process can open them, and the group holds
nothing that outlives a run but the status file. The Mach service's name sits under the group's prefix (section 2).

Entitlements, by process:

| Process | Entitlements |
|---|---|
| Core | `app-sandbox`; `network.client` (Proton); `network.server` (the local CalDAV and CardDAV server on loopback, when it comes); `application-groups`; `keychain-access-groups` (a Developer ID provisioning profile, as Vox Nubis's); the notifications' communication and time-sensitive entitlements; Sparkle's `-spks` and `-spki` mach-lookup exceptions; later the calendars and contacts of the system (EventKit, Contacts) |
| Each app | `app-sandbox`; `application-groups`; `files.user-selected.read-write` (attach, save, import); `files.downloads.read-write`. **No network:** the apps never reach Proton or anything else; remote content comes through the core and Proton's proxy. **To prove:** that `WKWebView` draws a body from Cera's scheme without `network.client`; if it needs it, the content rule list still blocks every load (ARCHITECTURE.md, "The Mac") |

## 7. One bundle tree, installed and updated as one

**Cera Mail.app holds the other two and the core,** as Xcode.app holds Instruments, Simulator and FileMerge, each its
own app with its own Dock icon, updated with Xcode:

```
/Applications/Cera Mail.app                      dev.hviid.Cera            the Mail app
  Contents/Applications/Cera Calendar.app        dev.hviid.Cera.Calendar   the Calendar app
  Contents/Applications/Cera Contacts.app        dev.hviid.Cera.Contacts   the Contacts app
  Contents/Library/Helpers/Cera.app              dev.hviid.Cera.Core       the core process ("Cera")
    Contents/Library/LaunchAgents/dev.hviid.Cera.Core.plist
    Contents/Library/LoginItems/Cera Login Item.app                        the waker (Open at Login)
```

Why: one signature tree to notarise, one disk image, one thing in Applications to drag and to delete, and one
Sparkle update that replaces all four at once, so the core and the apps are always the same build. "Cera Mail" at the
top matches Linux's main launcher (DESIGN.md, the maintainer's 2026-12-28 naming). The nested apps are found by
Spotlight and kept in the Dock as any app is (**to prove**, and whether macOS 26's Apps view lists them); Cera Mail's
Window menu, Dock menu and Go To open them, and the first run says where they are.

**Not chosen:** three apps side by side in Applications. Each would need its own Sparkle update, run one after another
and not atomically, so an app and the core could be different builds between two of them; the disk image would ask for
three drags. A **`.pkg` installer** (Office's way): it asks for an administrator's password, and Sparkle's package
updates do too.

**Cera Mail.app run from the disk image or Downloads** is translocated by Gatekeeper to a path that goes away; the core
is not registered from there, and the window says "Move Cera Mail to Applications" with Move (as many Mac apps do).

**The disk image:** `Cera-<version>-<build>.dmg`, one signed and notarised image holding Cera Mail.app and a link to
Applications, as Vox Nubis's. Signed inside out, each bundle with its own entitlements and profile (Xcode's archive
does the order), notarised once, stapled.

**Sparkle,** in the core process, since it runs longest and checks in the background (Vox Nubis's settings: Cera's own
Ed25519 key and feed, Get Beta Versions in Settings, General, the sandboxed installer service). Its host bundle is the
outer Cera Mail.app, which it replaces whole; the bundle it relaunches is the core's, whose launch is a messenger
(section 2), so the new core starts as the launchd job. Check for Updates… in each app's app menu asks the core, which
shows Sparkle's window (the app yielding the activation). **To prove:** Sparkle with these two bundles, and the
installer waiting for four processes of the old tree.

**Restarting what was open** (ARCHITECTURE.md, "Restarting for an update", the core's `update_restart`, as on
Linux): the core asks each app to prepare; a message on its way and an editor open hold the restart as on Linux; each
composer saves and says its draft (`restart.json`, in the core's container); the apps quit; the core quits; Sparkle
installs; the new core starts and opens again each app that had a window shown (with `activates` off), each window as
the system's restoration and the core's kept place have it, each composer on its draft. An app that was not open is not
started; a core that ran alone comes back alone.

**The Homebrew cask:** the Mac's part of `jakobhviid/tap/cera` and `cera@beta` (`ci/cask.py`): `app "Cera Mail.app"`,
`auto_updates true` (Sparkle updates it), `uninstall quit:` the four bundle IDs and the login item's (a quit asks the
core to finish first, as Quit Cera does), and `zap` the containers and the group container. macOS drops the agent's
registration with its bundle.

## 8. Precedents

- **Chrome's app shims** (Chromium, "Mac App Mode", and `chrome/app_shim`, `components/remote_cocoa`): each installed
  web app is a small bundle of its own in Applications, with its own Dock icon and ⌘Tab entry, that loads Chrome's
  framework and talks to the one browser process, which holds the profile and does the work. The same split as Cera's:
  identity in the small process, state in the one. Cera's apps draw their own windows instead of hosting the browser's
  remotely (RemoteCocoa), which SwiftUI could not do and does not need.
- **Microsoft Office:** Word, Excel, Outlook and the rest are separate apps, each its own Dock icon, sharing one
  sign-in and licence through a group container of the team (`UBF8T346G9.Office`), and updated together by one
  updater, Microsoft AutoUpdate, installed by a package. Cera takes the shared container and the single update, and
  leaves the package installer.
- **Xcode:** apps of their own inside the app (`Contents/Applications`), each with its own Dock icon, shipped and
  updated as one. Cera's bundle tree.
- **Verso** (`../verso`, ARCHITECTURE.md, "Verso Drive on the Mac"): two processes, the gallery and the File Provider
  extension, sharing a team-prefixed App Group (no provisioning entry needed) and a Keychain group; only the extension
  opens the store, and status goes through a file in the group. Cera takes the team-prefixed group, one opener of the
  store, and the status file; it differs in sharing no session, since Proton's refresh rotates and Immich's does not.
- **Vox Nubis** (`../vox-nubis`, ARCHITECTURE.md, "The Mac's build" to "Running in the background on the Mac"): the
  bridge to Swift (UniFFI, `mac/build-rust.sh`, the generated bindings in a module of their own, XcodeGen's
  `project.yml`), the sandbox from the start, the data-protection Keychain with its access group, Sparkle inside the
  sandbox, Open at Login through a login item helper (measured on the VM), and `UpdateRestart`. One app and one
  process there; Cera adds the split.

## 9. What changes elsewhere, and what does not

- **Linux:** nothing. It stays one process with three launchers; `cera_core::remote`, `cera-wire` and `cera-client`
  are not used by the GNOME app. **Flatpak impact:** none (nothing in the Flatpak changes, and nothing here assumes
  more than one process on Linux).
- **The core:** gains the service (`cera_core::remote`) and the request-budget tests for it (`tests/core/guard.rs`):
  three apps opening the same views and the same Go To ask Proton what one window does; an app's crash and its
  reconnect ask nothing; a client's views read the store only. A guard tripping in these tests is a bug.
- **The design** (`docs/design/mac.md`): each app has its own menu bar, so the one menu bar whose View followed the
  window becomes three apps' menus, each Apple's own app's (mac.md, "The menu bar"); the Dock section and Settings
  follow this document.

## 10. Open questions for the maintainer

Each with the recommendation first.

1. **Outside the App Store or in it?** Developer ID, signed and notarised, outside the App Store, as Vox Nubis and
   Verso: Sparkle's sandbox exceptions and the background agent are not the App Store's, and releases stay Cera's own.
2. **The oldest macOS:** macOS 26, as Vox Nubis: the design is Liquid Glass's (mac.md), one look to check, and the VMs
   run 27; macOS 15 (Verso's) would add a second look to test with no VM for it.
3. **Apple silicon only:** yes, as Vox Nubis: one architecture halves the bridge's build and the disk image.
4. **Calendar and Contacts inside Cera Mail.app, or three apps in Applications?** Inside (Xcode's way): one update,
   always one build; the cost is that only Cera Mail shows in Applications.
5. **Who posts notifications:** the core process, as "Cera", with one permission; each app posting its own would start
   apps unasked.
6. **Settings:** each app its own Settings window (⌘,), holding the shared tabs (General, Accounts, Notifications,
   Privacy, AI Agents) and its own (Mail: Reading, Composing, Filters; Calendar: Calendar; Contacts: Contacts), as
   Apple's apps each have their own; the alternative is the same nine tabs in all three.
7. **⌘Q:** quits only the app it is pressed in (the Mac's meaning), with Quit Cera, for all four, in the menu bar item,
   the app menus (no key) and the Dock menus.
8. **Keep Running in the Background,** on by default, as Linux's Run in Background: notifications and reminders go on
   with every app quit.
9. **An app with no window stays in the Dock until ⌘Q,** as Apple's three do; "Stay in the Dock without a Window"
   leaves the design.
10. **The window switcher in each sidebar** (ROADMAP.md, M3, the review's change 5): leave it out, as GNOME did once the
    dock showed three icons (maintainer, 2026-12-28); ⌥⌘1 to ⌥⌘3, the Window and Dock menus stay.
11. **Cera Calendar's Dock icon showing today's date** (a Dock tile plug-in, as Calendar.app's and Fantastical's): yes,
    after the first cut.
12. **The cost in memory:** four processes (about three small SwiftUI apps and the core with the SDK) where Linux has
    one; accept it, as Office's and Chrome's apps do.

## Sources

- Apple: [`SMAppService`](https://developer.apple.com/documentation/servicemanagement/smappservice),
  [`NSXPCConnection`](https://developer.apple.com/documentation/foundation/nsxpcconnection),
  [`setCodeSigningRequirement(_:)`](https://developer.apple.com/documentation/foundation/nsxpcconnection/setcodesigningrequirement(_:)),
  [`yieldActivation(toApplicationWithBundleIdentifier:)`](https://developer.apple.com/documentation/appkit/nsapplication/yieldactivation(toapplicationwithbundleidentifier:)),
  [`NSDockTilePlugIn`](https://developer.apple.com/documentation/appkit/nsdocktileplugin); the developer forums on
  SMAppService agents reached from sandboxed apps under an App Group prefix
  ([thread 745720](https://developer.apple.com/forums/thread/745720),
  [thread 703702](https://developer.apple.com/forums/thread/703702)).
- Chromium: [Mac App Mode](https://www.chromium.org/developers/design-documents/appmode-mac/),
  [`chrome/app_shim`](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/app_shim/),
  [`components/remote_cocoa`](https://chromium.googlesource.com/chromium/src/+/HEAD/components/remote_cocoa/).
- Microsoft Office's group container `UBF8T346G9.Office`, as Microsoft's and universities' support pages describe it
  (for example [Brown University's](https://ithelp.brown.edu/kb/articles/office-365-on-macos-read-only-issue)).
- The family: `../verso/ARCHITECTURE.md` ("Verso Drive on the Mac"), `../vox-nubis/ARCHITECTURE.md` ("The Mac's
  build", "The bridge", "The Keychain", "The sandbox", "Updates with Sparkle", "Open at Login", "Running in the
  background on the Mac"), `../vox-nubis/mac/project.yml` and `mac/LoginItem/main.swift`.
