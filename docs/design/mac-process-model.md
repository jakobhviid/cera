# Cera on the Mac: three apps and one core process

How Cera Mail, Cera Calendar and Cera Contacts are three apps on the Mac, each with its own Dock icon, over one process
that owns the accounts. The design the Mac app (ROADMAP.md, M3) is built on; of it, the wire's frame and its first
slice are built, on Linux (section 3; ARCHITECTURE.md, "The wire"), and the process frame as empty apps (`mac/`,
7B). Written
2026-12-29 for the maintainer's approval before any Mac code, and reviewed the same day against Apple's
documentation, the developer forums and the family's own measurements (the review's corrections are in the text;
what it could not settle from a desk is section 11). `docs/design/mac.md` says how each window looks and behaves;
this says which process each part runs in, and why.

**The maintainer's decision** (2026-12-29, settled): three separate apps on the Mac, each its own Dock icon, as on
Linux, where one process shows three launchers with their own icons and running dots (ARCHITECTURE.md, "The app ID of
each window"). "I cannot leave the idea behind that it should be 3 separate icons", and "the background process thing
and multiple icons we should consider before we write our code". The Mac gives one Dock icon to one process, so the
three icons need a process model. This is it.

**Measured on the test VM (2026-12-30, 7B).** The claims about macOS that section 11 lists were checked on a macOS 27
test VM with empty apps in the real bundle tree, signed for development and then with Developer ID and notarised;
each finding is written where its claim is, and section 11 gives every row's result. What is still marked **to
prove** has not been measured, and is checked by the package that first rests on it (PRINCIPLES.md, 8).

## 1. The shape

```
 Cera Mail ──┐        Cera Calendar ──┐        Cera Contacts ──┐      (three apps: windows, menus, Dock icons;
 (SwiftUI)   │        (SwiftUI)       │        (SwiftUI)       │       no session, no key, no store)
 cera-client │        cera-client     │        cera-client     │
             └──────── a socket ──────┴──────── a socket ──────┘
                                      │  Cera's own messages (cera-wire), Rust at both ends, the build checked at hello
                        Cera (the core process: an app with no Dock icon)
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

**What the three icons cost, said plainly.** On Linux a window calls the core in its own process. On the Mac every
row, picture and command crosses between two processes, so the Mac needs what Linux does not: a second way into the
core (section 3), which every later feature must also pass through. That is the standing price of the decision. The
design keeps it as small as it can be (one definition of what crosses, tested where the gate runs, grown one window
at a time), but it does not go away, and section 12 sizes it.

## 2. What the core process is, and why

**An app with no Dock icon (`LSUIElement`), started through Launch Services by whatever needs it, and reached over a
Unix socket in the App Group's container.** It is an ordinary Mac app in every way but the Dock: the kind of process
every menu bar app is (Vox Nubis itself, while it has no window). There is no launchd job and no `SMAppService`
agent.

Why this kind:
- **One kind of launch, so one kind of process.** The first app to need it, a notification clicked while it is not
  running, the login start and Sparkle's relaunch all open the same bundle through Launch Services, and what starts is
  the core, whole. Nothing has to tell a "real" core from a stand-in.
- **One instance, twice over.** Launch Services does not start a second copy of a running app, and the core takes an
  exclusive lock (`flock` on `core.lock` in its own container) before it opens a store or listens: a process that
  cannot take the lock ends having done nothing (section 5).
- **Started on demand, by the app that needs it.** An app that cannot connect asks Launch Services to open the core
  from its own bundle tree, without bringing it forward, and connects again (section 5). Nothing is kept running in
  case.
- **Never restarted by the system.** A core that ends, by Quit Cera or by a crash, stays ended until a person's act
  starts it. A crash can therefore not become a loop against Proton by itself (AGENTS.md: the loop of 2026-12-27), and
  the one path that does restart it, an app reconnecting, is held by the rule of section 5 ("A core that keeps
  stopping holds back").
- **Nothing for the person to switch off by mistake that stops Cera opening.** The core is not a launchd job, so no
  switch can stop an app from starting it. With Open at Login on (and only then), macOS 27 lists the core twice in
  System Settings, General, Login Items & Extensions: under Open at Login as an application, and under Background App
  Activity with a switch of its own (measured, section 11, row 6). Turned off, that switch ends the running core at
  once and stops the login start (`SMAppService.mainApp.status` then reads "requires approval"), but an app opened
  afterwards starts the core through Launch Services as before, and it runs on. So the switch costs the person the
  login start and nothing else; Settings' Open at Login reads "requires approval" as switched off in System Settings,
  and offers to open them (`SMAppService.openSystemSettingsLoginItems`). With Open at Login off the core is in neither
  list.
- **A bundle of its own,** so it posts notifications under a name and icon (`UNUserNotificationCenter` wants a bundle),
  owns the menu bar item, shows Sparkle's window and holds the Keychain item under its own entitlements.
- **Measured in the family.** Vox Nubis opens its app from a sandboxed helper through Launch Services at login
  (measured on the test VM), and Verso serves a Unix socket from the App Group's container to a process outside the
  app (its MCP server). Cera's core is the two together.

**What it costs, and how it is met:**
- **A crash with no app open is not mended until an app is opened.** Mail's notifications stop; reminders for the next
  24 hours still fire, being scheduled with the system ahead (mac.md 3.8); the menu bar item is gone, which shows it.
  The next app opened starts the core, which says once that it had stopped ("Cera stopped unexpectedly at 02:10 and is
  running again", a notice, `cera_core::states`). Honest state over a silent restart (PRINCIPLES.md, 2).
- **The peer check is Cera's own code,** where XPC has it built in: section 3, "Who may connect".
- **An app waits for the core's start** at its first launch after a login: it draws its window at once with "Starting
  Cera…" in the list's place (never an empty list: `ListState`), and connects when the socket is there (PRINCIPLES.md,
  3).

**Not chosen:**
- **A per-user launchd agent registered with `SMAppService.agent`, with a Mach service for XPC.** It is Apple's
  recommended shape for a faceless service, and it was this design's first choice: launchd keeps one instance, starts
  it on demand and restarts it after a crash, and `NSXPCConnection.setCodeSigningRequirement` checks the peer in one
  line. It lost because Cera's core is not faceless (it posts notifications, owns a menu bar item, shows Sparkle's
  window), and a bundle that is both a launchd job and an app meets Launch Services from two sides:
  - a notification's click, Sparkle's relaunch and a login item open the bundle through Launch Services, which starts
    a process that is not the launchd job. Each such launch would have to notice, hand over what it was started for
    and quit ("every other launch is a messenger" in this document's first draft). Apple's forums hold the open
    reports: an `LSUIElement` app registered as its own agent runs as two instances (thread 745712), where a
    notification's click lands with two instances is not defined (thread 840582), and `UNUserNotificationCenter` from a
    launch agent has failed outright, the answer there being a small menu bar app (thread 679326);
  - the person can turn "Allow in the Background" off, after which launchd does not start the job and no Cera app
    opens until they find the switch again;
  - launchd's `KeepAlive` restarts a crashing core for ever, once a minute at best, each start a refresh and a poll
    per account with nobody watching;
  - a sandboxed Developer ID build has been reported refused the Mach name a development build was given (thread
    808940), which only a release-signed build on the VM would show;
  - on the shared test VMs a registered job outlives the agent that tested it, with the lab accounts' sessions.
  It stays the alternative: section 11 says which findings would bring it back, and nothing above the transport
  changes with it, since the messages are the same (section 3).
- **An XPC service** (`Contents/XPCServices`). It is private to the app that embeds it: three apps would start three
  services, three sessions. And it ends with its app, so no reminder fires once the apps quit.
- **One of the three apps as the owner, the others its clients,** with the owner fixed (Cera Mail) or moving when it
  quits. Fixed, opening Cera Calendar would put Cera Mail in the Dock unasked and quitting Mail would end Calendar;
  moving, a handover falls in the middle of a send or a fill. Rejected.
- **Three full apps, each with its own core:** three sessions signing each other out, three event loops, three times
  the requests. Rejected by AGENTS.md alone.
- **One process with three Dock icons:** a process has one Dock tile; `NSWindow.dockTile` is a minimised window's,
  not an app's. Not possible.
- **Chrome's remote windows** (below, "Precedents"): one process drawing every window and thin processes hosting
  them for their Dock identity. It would keep one process for the logic, but it is Chromium's own machinery (RemoteCocoa
  bridging every view across processes), which SwiftUI has no counterpart of.

## 3. How the apps talk to it

**A Unix socket in the App Group's container, carrying Cera's own messages, with Rust at both ends.** The core
listens on `core.sock` (0600) in the group's container; each app connects once at launch and keeps the connection.
The socket's two ends are `cera_core::remote` (the service, over the real core) and `shared/cera-client` (the apps'
library); Swift never touches a message. The core's MCP server already serves a socket this way on the core's runtime
(`cera_core::mcp::server`), so the listener, the stale socket taken over and the peer's user checked are code that
exists, and the two bind the same way (`mcp::server::bind`). The frame, hello and one slice through them (the
accounts and their standing, the sidebar's places with their counts, Mark as Read) are built and tested on Linux;
ARCHITECTURE.md, "The wire", says how.

**The messages are Rust's, not Swift's.** What crosses is defined once, in a new crate `shared/cera-wire` (serde
types, no dependency on Proton's SDK). Why:
- **One definition,** tested on Linux in the gate over the real socket, the real core and the fake Proton
  (`tests/core/remote.rs`), as the MCP server's whole conversation is tested end to end (ARCHITECTURE.md, "Cera for AI
  agents"). `cera-dev` can speak it too, so an agent drives the core through the wire with no Mac. A Swift protocol per
  question would be a second API to keep in step, untested where the gate runs.
- **The records the windows draw are the wire's.** `cera-wire`'s types are both serde's and UniFFI's records, so the
  bridge Swift needs in any design (the core's views as plain records, ARCHITECTURE.md, "What Cera adds in Rust") and
  the wire are one piece of work, not two.
- **The apps never link Proton's SDK.** A window process holds no key, no store and none of the SDK's code: a body's
  HTML cannot reach a key from where it is drawn, and each app stays small.
- **The service lives in `cera-core`,** not in the bridge, so its tests are in the core's one test binary
  (ARCHITECTURE.md, "Testing": each test binary links the whole SDK). Linux's app does not use it; the crate it adds is
  small and has no platform code.

**The rules of the wire** (each a test in `tests/core/remote.rs` or `tests/core/guard.rs`):
1. **A frame is a JSON head and an optional tail of raw bytes.** The head is serde's JSON (readable in a log when
   debugging, already a dependency); a picture, a body or a file's bytes ride as the tail, never as base64 in the
   head. A binary head only if measured to matter.
2. **The same build at both ends,** checked at hello, so the wire has no versions to keep compatible, ever. Hello
   alone has a shape fixed for good, since it is the one message two builds read; it carries the wire's own
   protocol number too, raised with each change to a message, so two builds of one's own (no build number) refuse
   each other as well.
3. **A view is a subscription** (ARCHITECTURE.md, "How state reaches the windows"): a snapshot, then changes by
   stable key. **A feed that falls behind is replaced by a fresh snapshot,** never queued without bound: a slow or
   stopped app costs the core one snapshot of memory, not a backlog.
4. **Every feed reads the store only.** Opening, closing or reopening a view asks Proton nothing; what fetches is a
   person's act (opening a place, scrolling to the end of what is held, a refresh), sent as its own message, as on
   Linux.
5. **Two windows on the same thing share its view in the core,** whichever apps they are in: two Mail viewers on the
   Inbox are one scroller and one page from Proton, not two.
6. **A command is data from the core's own tables** (`cera_core::commands` and its siblings): its name, its account,
   the rows' IDs as the views give them (the store's), its parameters. The wire has one message for commands, not one per command, so a command added to the
   core reaches the Mac's Go To, menus and keys with no wire change. Its answer is the core's (done, undo token, or
   refused with its words).
7. **A command is never sent twice.** After a lost connection the app reads its views again and shows what the store
   says; it does not replay what was unanswered (PRINCIPLES.md, 2: an outcome that cannot be confirmed is checked,
   never replayed blindly). What must survive (a send, a draft's save, a queued action) is on disk in the SDK's queue
   the moment the core has it, as on Linux.
8. **Typing never waits on the wire.** A text view holds the live text; the composer's document crosses at the
   core's save pace (`cera_core::save_pace`), Go To's and the quick-entry field's text per keystroke, answered in well
   under a frame (a round trip on a local socket is tens of microseconds; **to prove** with the core's real ranking).
9. **It grows one window at a time.** The frame (hello, views, commands, routing) is built first with one thin slice
   through it; each window's package then adds its own messages together with its Swift (ROADMAP.md, M3). No message
   is designed before the view that draws it.

**Who may connect.** The group's container is kept from other developers' processes by macOS itself (since macOS 15
the person is asked before a process outside the group reads it; section 6). Beyond that the core checks each peer
when it connects:
the socket's audit token (`LOCAL_PEERTOKEN`, public and supported since macOS 13 as Apple's engineers answer in forum
thread 850777), from it the peer's code (`SecCodeCopyGuestWithAttributes`), held to Cera's team and one of the three
apps' identifiers (a Dev build's own for a Dev build); the apps check the core the same way. A peer that fails is
closed unanswered, what the kernel holds of it said in the log. Measured both ways (section 11, row 3): Security takes
a sandboxed peer's token and names its code, in a Dev build and a Developer ID one; Apple's own `python3` connecting
to either socket is closed unanswered (`-67050`, the requirement not met). **It holds only for a tree in
`/Applications`:** Security reads the peer's bundle from disk, and the sandbox lets neither the core nor a nested app
read the others' bundles in the person's home (`~/Applications`, Downloads), so there every check fails with `EPERM`.
**So Cera runs from `/Applications` alone** (8A's choice, 2026-12-30, the disk image already asking for it): a tree
anywhere else starts no core, the core started there ends at once, and each app says "Move Cera Mail to Applications"
with why ("Cera runs from the Applications folder, where its parts can check each other."), as it does for a copy run
from the disk image (`cera_wire::tree`, read by each app through `cera-client` and by the core through `cera-bridge`). **Not chosen:** the kernel's record
(`SecTaskCreateWithAuditToken`), which needs no file: its application identifier is not vouched for, since a binary
signed ad hoc that claims `com.apple.application-identifier` as `<team>.dev.hviid.Cera.Dev.Calendar`, with no
profile, runs, and the kernel reports the identifier it claimed (measured on the build Mac, macOS 27.2.1,
2026-12-30); a check with it would let anyone who reads Cera's team from its signature in. A sandbox read exception
for the tree: a temporary exception cannot name a place the person chooses, and one for the whole home folder undoes
the sandbox. An app the core closes before it answers hello says so and waits for Try Again: connecting again at once
would be refused again, without end.

**Not chosen:** XPC to a Mach service (it needs the launchd job of section 2; with it Swift would carry each message
between `NSXPCConnection` and the two libraries, two more crossings per message and no back-pressure of its own); a
Swift `NSXPCConnection` protocol with a method per call (above); Apple Events between the apps, which need the
person's consent to automate another app and are slow; Distributed Objects, deprecated; a port on the loopback, which
every local process reaches and which needs the network entitlements; the apps reading the stores themselves, against
one owner (and SQLCipher's stores are opened by one process at a time, as the SDK keeps them).

### What crosses

| Kind | From | What |
|---|---|---|
| **Hello** | app | Its kind (Mail, Calendar, Contacts), the wire's protocol, version, build and the bundle tree it runs from. A different build of the same tree is refused with "Cera was updated; this app restarts" and the app restarts once as the bundle on disk is now; a core of another tree (a second copy of Cera Mail on the Mac) is named with its place, "Another copy of Cera is running from Downloads. Quit Cera there first.", and nothing restarts. An app and a core of different builds never talk |
| **Views** | app opens, core feeds | ARCHITECTURE.md's views as subscriptions: a place's rows, a thread, a week, the calendars, a contact list, a card, the sidebar's places and counts, the accounts and their standing, the window's notices (`cera_core::states`), the tray's `Summary`, the settings. A snapshot, then changes by stable key; closing the view, or the connection, drops it |
| **Reads** | app asks | A message's body (HTML, for the app's `WKWebView` and its scheme handler), an inline picture's bytes, a sender's picture, an attachment opened or dragged out (decrypted into the App Group's `attachments` folder, section 6), a contact's photo |
| **Commands** | app asks | The core's commands, as rule 6 says: archive, move, label, send, save a draft, save an event, answer an invitation, edit a card, the settings' changes, Undo |
| **Go To** | app asks | The text typed and the app's context (`cera_core::one_list::Context`: the window, what is in view and selected); the core's rows back, ranked; a row picked; a level opened ("›") and closed (section 4) |
| **Sign-in** | app asks, core feeds | Begin (the page's address and the code to show; the app opens the browser from the front), the wait and its end, Cancel |
| **What the app shows** | app tells | Which windows are open and shown, whether the app is in front, the conversation in the key window (the notifier's "not while that thread is open in front of them"), whether an editor or composer is open (`update_restart`), for the event loop's pace (30 s while a window is in use, 60 s behind) and the MCP server's `get_state`; and, when the core asks, a picture of one of its windows (the MCP server's `screenshot`) |
| **Routed to an app** | core tells | "Show message", "show event", "show contact", "compose to", "open draft", "new event with", "present your window", "prepare to restart", "quit": the links of DESIGN.md, "How the windows link", delivered to the app whose window it is (section 4) |
| **Changes** | core feeds | Accounts added and signed out (`Core::signed_out` at once), the request guard's word (a loop stopped, said once), the build changing, an update ready (section 7) |

**What the bridge must expose** (`shared/cera-bridge`, UniFFI, used by the core process alone): the core opened with
the platform's parts as foreign traits (the Keychain as `Keyring`; the folders; opening a URL; the clock and zone;
posting, withdrawing and scheduling a notification; the menu bar item's drawing; Open at Login's switch; the check of
a peer's code; EventKit and the Contacts framework later), the notifiers' decisions, the tray's `Summary`, Sparkle's
restart rules (`update_restart`), and the service's start with the socket's path. `cera-client` (the apps) exposes
the views as objects with a listener each, the reads and commands as async calls, Go To, and the routed commands as
one listener the app's model follows.

### Threads, and how a view reaches SwiftUI

As Vox Nubis's bridge, measured there, with what two libraries add:
- **Rust's work runs on Rust's runtime.** In the core process, the SDK's one tokio runtime (ARCHITECTURE.md,
  "Threading"); in an app, `cera-client`'s own small runtime for the socket. Swift's executor only awaits a result;
  nothing blocks the main thread on either side (`block_on` is never called from Swift's main actor).
- **Every callback arrives on a runtime thread, and Swift takes it to the main actor.** A view's listener hands its
  snapshot or change to an `@Observable` model that lives on the main actor and applies it there; the views draw the
  model. No model keeps a derived copy of its own (no unread count worked out in Swift).
- **UniFFI gives callbacks and async calls, not streams.** Where Swift wants an `AsyncStream`, it is made in Swift
  around a listener.
- **A Swift task's cancellation does not reach a Rust future** (UniFFI's Swift, as Vox Nubis found): a call that
  must stop early (the sign-in's wait, a search) takes a cancel of its own.
- **The generated bindings live in a module of their own, in Swift 5's checking,** the apps in Swift 6, as Vox
  Nubis's `VoxCore`, so UniFFI's generated code never meets the apps' strict concurrency.
- **Cera's own UniFFI version.** The SDK's UniFFI crates (0.29, pinned by Proton) are behind features Cera does not
  build (`cera-core` stands on `mail-common`; ARCHITECTURE.md, "Proton's SDK"), so the bridge's version is Cera's to
  choose, Vox Nubis's.
- **The lists are the risk, and the Mail list is an `NSTableView`** (measured, 10A, 2026-12-30). A mailbox of
  thousands of rows taking changes by key is where SwiftUI's `List` is weakest on the Mac. `mac/list-check.sh run 2`
  (`mac/Checks/ListCheck.swift`) holds 5,000 rows shaped as the Mail list's, the same model for both, on test VM 2
  (macOS 27.2.1, 60 Hz): idle and scrolling 40 points a frame, both kept the display's rate. With a change every 100 ms
  (a row in at the top, one gone, three changed, as the core's view sends them), SwiftUI's `List` took 4.8 to 7.2 ms of
  the main thread per change (95th percentile 8 to 10.5 ms, worst 18 ms) and missed 1 to 16 % of the frames while
  scrolling and 3 to 15 % with ↓ held, over four runs; the `NSTableView`, told each change as its removals, inserts
  and reloads, took 1.6 to 2.2 ms (95th percentile under 2.7 ms, worst 3 ms) and missed none. A 120 Hz display halves
  the budget, so SwiftUI's cost would miss more. So the list is an `NSTableView` in a representable, the model
  unchanged (the view's rows, applied by key); the sidebar, with tens of rows, stays SwiftUI's.

## 4. Go To, one list across the three apps

Go To stays one list in every window of every app (DESIGN.md, "What Go To is for, and its rules", "One list,
everywhere"; `cera_core::one_list`), **served by the core process:** each keystroke sends the text and the app's
context, and the core answers with the rows, ranked and learned as on Linux (`quickpick`), so Cera Mail's, Cera
Calendar's and Cera Contacts' lists are the same list, and the same as GNOME's. What Go To has learned is kept by the
core, once, so a pick in one app is known in the others.

**An action that belongs to another app is routed to it.** Picking "Show in Calendar" on an event in Cera Mail's Go To,
or a person's New Event With…, makes the core deliver the command to Cera Calendar, the command waiting in the core
for that app's hello if it is not running. **The app in front does the activating, the core only carries the
command:** the asking app, which the person is using, opens Cera Calendar (`NSWorkspace.openApplication`) and gives
up the activation to it (`NSApplication.yieldActivation(toApplicationWithBundleIdentifier:)`, macOS 14's cooperative
activation), so Calendar comes forward with its window at the event, as the click asked. The row's words do not
change: a row says what Enter does, wherever it is met.

The test every list must pass, quoted from DESIGN.md:

> **The test** every list and every change to one must pass: **from what is on the screen, can the person tell exactly
> what Enter will do, without remembering anything done earlier in the list?**

Three apps do not change the answer: no row gains a modifier, a mode or a hidden key, and "Show in Calendar" opens the
Calendar, which is now an app of its own, exactly as the row says. Go To's levels ("›") stay inside the card of the
app that opened it; only an act that shows another app's window leaves it.

The same routing serves every link between the windows (DESIGN.md, "How the windows link": the person popover's
actions, an invitation's Show in Calendar, Show Invitation in Mail, Email Attendees…, a contact's Show Mail) and every
route in from outside: the menu bar item, a notification, the Dock menus, the Window menu's ⌥⌘1 to ⌥⌘3, `mailto:` and
`.ics` opened from Finder. From the menu bar item and from a notification the core itself opens the app: the person
has just clicked something of the core's, which is what lets it (measured, section 11, row 5: the app opened from the
menu bar item, from a notification's click and from another app's button each came to the front within 50 ms, the core
and the asking app yielding the activation first). **Drag and drop between the apps**
goes through the pasteboard, as between any two Mac apps: the source writes its item's key (account and Proton's ID, a
type of Cera's own) beside the public type (`.eml`, `.ics`, `.vcf`, "Name <address>"), and the target asks the core
for the rest (docs/design/drag-and-drop.md).

## 5. The life of the processes

**What starts the core:** an app that needs it; the login start, when Open at Login is on; a notification clicked or
answered while it is not running; Sparkle's relaunch after an update of a core that ran. Each is Launch Services
opening the core's bundle, and each starts the same core. Nothing else starts it, and an update does not start one
that was not running.

**An app's start:** it draws its window, connects to `core.sock`, and where nothing answers asks Launch Services to
open the core from its own bundle tree (never by bundle identifier, so a second copy of Cera Mail on the Mac never
starts the other copy's core), not brought forward, and tries again for ten seconds. Then it says so in the window's
place: "Cera's background part did not start." with Try Again and Copy Troubleshooting Information.

**One core.** Launch Services gives a running app's second launch to the first; and the core takes `core.lock` before
anything else. A core that finds the lock held ends at once, having opened nothing. A socket file left by a core that
ended is taken over; one a live core serves is not (the MCP server's rule).

**A core that ends unexpectedly.** Each app sees its connection close, keeps drawing what it last had with
"Reconnecting…" as its notice, opens the core again and subscribes again; no command is replayed (section 3, rule 7).
**A core that keeps stopping holds back:** the core notes each start that did not end cleanly, and after three within
ten minutes it starts held: it opens no session and asks Proton nothing, and serves one page to the apps, "Cera
stopped three times in ten minutes and is holding back." with Try Again and Copy Troubleshooting Information. The rule
is the core's (`cera_core::remote::starts`) and is tested against the fake Proton (`tests/core/guard.rs`: a held
start asks nothing), since each
start otherwise costs a refresh and a poll per account, and an app reconnecting must never drive that as a loop
(AGENTS.md).

**At login,** with Open at Login on, the core itself is the login item (`SMAppService.mainApp`, registered by the core
for its own bundle): macOS opens it at login, and it starts with no app and no window, as Linux's `cera --background`
does: the menu bar item, notifications and reminders. Vox Nubis could not use `mainApp` because an app so started
cannot tell a login from a click and opens its window; the core has no window to open, so the simpler way fits, and
it is listed under Open at Login in System Settings as "Cera", where the person expects it. Measured for the core
nested in Cera Mail (section 11, row 6): registered, listed as "Cera", an application; after a real reboot the core
started alone, with no app and no window, and read its Keychain item. The core's open event does not say it was a
login start (`keyAELaunchedAsLogInItem` absent, as Vox Nubis found), which the core does not need. Before its first
registration the status reads "not found", which is off; the Background App Activity switch above makes it read
"requires approval".
Apps running at logout are reopened by macOS itself where the person keeps that setting, and each starts the core as
any app's start does.

**When one app quits** (⌘Q, Quit Cera Mail): its connection closes, so its views close and its subscriptions go; what
the store holds is unchanged and the other apps go on. The core slows the event loop to its background pace once no
app has a window in use.

**When every app has quit:** the core runs on, as Linux's Run in Background does (on by default): the menu bar item,
notifications, reminders and the background poll of the calendars. Settings, General, **Keep Running in the
Background** (Linux's Run in Background, the same core setting) turned off makes the core quit once the last app has,
after a message on its way has gone (`sending::in_flight`, the rule of "Restarting for an update"); a notification
answered then starts it for the answer and it quits again.

**Quit Cera** (the menu bar item's last row; each app's app menu, below its own Quit, with no key; the Dock menus):
asks each app to quit (a composer saves its draft as closing does), waits for a message on its way, then quits the
core. Nothing starts it again but the person.

**⌘Q quits the app it is pressed in,** as on every Mac: Quit Cera Mail. That is the Mac's meaning of ⌘Q, and the
person with three Dock icons expects each to quit alone (decision 9).

**An app with its last window closed** stays running in the Dock, as Mail, Calendar and Contacts do; Cera Mail keeps
its unread badge there. Since the core does the background work, no app has to stay for notifications, so
"Stay in the Dock without a Window" is not needed on the Mac (decision 11).

**The core naps like any app with no window.** It holds an activity (`ProcessInfo.beginActivity`) only while a
message is on its way; otherwise macOS may slow its timers, which the event loop's background pace and the reminders
scheduled ahead both bear (PRINCIPLES.md, 12).

**On the test VMs** the core runs on after the apps quit, with the lab accounts' sessions, so an agent ends its check
with Quit Cera and looks that no Cera process is left before it releases the VM's lock (the `mac-test-vm` skill).

## 6. The parts each process holds

### The menu bar item

In the core process, since it must be there with no app open (DESIGN.md, "The tray and the menu bar item", package 6I's
design: one flat menu, the same rows as Linux's tray, the core's `Summary`). A `MenuBarExtra` with the menu style, as
Vox Nubis's and Verso's. Each row routes as Go To does: "Inbox: 12 Unread" and a message row open Cera Mail at the
place or message, an event row and "Invitations (2)…" open Cera Calendar, New Message, New Event and New Contact the
right app's new item, "Mail", "Calendar" and "Contacts" the apps. Settings… opens Settings in the app last in front,
else Cera Mail's. Show in Menu Bar off hides it; the core runs on.

### Notifications

**Posted by the core process,** under its bundle: "Cera", with Cera's mark. The core already decides them
(`cera_core::notify`, ARCHITECTURE.md, "Notifications and running in the background"), withdraws them when handled
elsewhere, and answers their buttons with no app open (Mark as Read, Archive, Trash, Accept, Maybe, Decline, Snooze, through
the core's own paths and budgets). A click routes to the app whose window it is (section 4): a message to Cera Mail, a
reminder or an invitation to Cera Calendar, "Sign in again" to the app last in front. One permission to ask, at the
first sign-in (mac.md 3.7), one entry in System Settings, Notifications, and Cera's own Settings, Notifications for the
kinds. The communication notification for mail (`INSendMessageIntent`) and the time-sensitive reminder are the core
bundle's entitlements. Reminders for the next 24 hours are scheduled with the system ahead (mac.md 3.8), so they fire
if the core has quit; a click or an answer then opens the core's bundle, which is the core.

**Not chosen:** each app posting its own kind under its own name. An app would have to be running to post, so the core
would start Cera Mail for each new message, putting it in the Dock unasked, and the person would be asked three
times for permission.

### The Dock

Each app has its own Dock icon, running dot and menu, and appears in ⌘Tab and Mission Control as its own app. **Cera
Mail's badge** is the unread count (Inbox Only, All Unread, None: Settings, General), set on its own tile
(`NSApp.dockTile.badgeLabel`) from the core's count, while it runs; badges through `UNUserNotificationCenter` belong to
the poster, the core, which has no tile. **Cera Calendar's badge** is the invitations waiting, as Calendar.app's.
Cera Contacts has none. The Dock menus: Mail's New Message and New Viewer Window, Calendar's New Event, Contacts'
New Card, and in each the other two apps.

### The Keychain

**Only the core process uses the Keychain.** The one session key (ARCHITECTURE.md, "What is kept, and where") is a
generic password in the data-protection Keychain (`kSecUseDataProtectionKeychain`),
`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, as Vox Nubis keeps its app password ("The Keychain", measured on
the VM): readable at a login start, never carried to another Mac.

**Its access group is the core's own, `<team>.dev.hviid.Cera.Core`, and never the App Group's name.** On the Mac an
app's Keychain groups are its `keychain-access-groups`, its application identifier and, where a provisioning profile
vouches for its entitlements, its App Groups too (Apple's "Sharing access to keychain items among a collection of
apps"; the developer forums on app groups as Keychain groups). A Keychain group named `<team>.dev.hviid.Cera` would
be the App Group all four processes hold and Cera Mail's own application identifier at once, so a window process could
come to read the session key the day it gained a profile, which a Dev build signed by Xcode always has. Named after
the core alone, no other process holds it by any of the three routes. The apps have no Keychain entitlement: they
hold no secret, so a window process with a message's HTML in it cannot ask for one. Measured (section 11, row 4), in
a Dev build and a Developer ID one: the core keeps and reads the item, at a login start too; Cera Mail asking for it by
the core's group, or writing into that group, is refused (`errSecMissingEntitlement`, -34018), and in its own groups
it is not found (-25300). The core's items are its keyring's (`session-key`, `device-key`, `pin-hash`), named by the
tree's identity, so a Dev build's are its own (`mac/Core/CoreKeychain.swift`).

**The locked-keyring lessons apply** (ARCHITECTURE.md, "A locked keyring stops the start, and loses nothing"): an
answer that is not the key (`errSecInteractionNotAllowed`, an empty item) is a locked Keychain, never "nothing kept",
through `cera_core::keyring::kept` as on Linux; a new key is never written over a kept one, and no store is removed for
it. The apps then show "The Keychain Is Locked" with Try Again, which asks the core to open again. The data-protection
Keychain asks the person nothing in normal use, so this is rare (mac.md 3.9).

### The sandbox and the App Group

**All four are sandboxed,** with the hardened runtime, as Vox Nubis is from the start. The App Group
`<team>.dev.hviid.Cera` (team-prefixed, which needs no provisioning entry, as Verso found, and which macOS 15 and
later open to the team's own code without asking) is shared by the four and holds only what must cross between
processes:
- `core.sock`, the core's socket (section 3);
- `attachments/`, the decrypted files an app opens with Quick Look, saves or drags to Finder, the person's alone
  (`0700`), cleared when the core opens and closes, as on Linux;
- `mcp.sock`, the MCP server's socket (ARCHITECTURE.md, "Cera for AI agents"; docs/parity.md's row), served by the
  core, reached by the stdio tool an agent starts, which is Cera's own signed binary inside the bundle, as Verso's.

**A socket's path is short on the Mac:** `sockaddr_un` holds 104 bytes, and a group container's path with a long
account name or a home on a network volume can pass it. The group's name is short for that reason and stays so; the
core measures the path and, past the limit, binds with the longer address macOS itself takes (to 253 bytes, as
Apple's engineers describe in forum thread 817602). Measured (section 11, row 1): `core.sock` is 77 bytes for a
release and 81 for a Dev build with the VM's 9-character account name, so 99 and 103 with a 31-character one; the
sandboxed core bound and connected to paths of 103, 104, 140 and 200 bytes in the group's container, the longer ones
with the longer address. The longest a path can be is 252 bytes (`sun_len` is a byte).

**The stores are in the core's own container,** never the group's: no app process can open them, and the group holds
nothing that outlives a run. Every store is SQLCipher under a key from the Keychain's session key, which the core
alone can read (above), so nothing readable is in reach of a window process.

Entitlements, by process:

| Process | Entitlements |
|---|---|
| Core | `app-sandbox`; `network.client` (Proton, Sparkle's feed); `network.server` (the local CalDAV and CardDAV server on loopback, when it comes); `application-groups`; `keychain-access-groups` (the core's own group; a Developer ID provisioning profile, as Vox Nubis's); the notifications' communication and time-sensitive entitlements; Sparkle's `-spks` and `-spki` mach-lookup exceptions; `personal-information.calendars` and `.addressbook` (EventKit, Contacts) |
| Each app | `app-sandbox`; `application-groups`; `files.user-selected.read-write` (attach, save, import); `files.downloads.read-write`; `print` (Print…). **No code of Cera's in an app opens a connection:** remote content comes through the core and Proton's proxy |
| Cera Mail, besides | Very likely `network.client`, for `WKWebView` alone: Apple's engineers answer that it needs the entitlement even for content the app hands it, since the page is drawn in a process of WebKit's own (forum thread 116359). The body's guard is then what it is on Linux, not the sandbox: JavaScript off and a content rule list that blocks every load but Cera's scheme (ARCHITECTURE.md, "The Mac"), tested by a body that asks for a remote picture and gets none. Measured both ways (section 11, row 8): without `network.client` WebKit's content process ends at once and nothing is drawn, not even the scheme's body; with it, the body and its own picture are drawn from Cera's scheme, and a remote picture on a server of the VM's own was asked for once with the rule list off and never with it on. So Cera Mail takes `network.client`; Cera Calendar and Cera Contacts draw no web view and carry no network entitlement. Cera Mail also holds `personal-information.calendars` and `.addressbook`, for macOS to ask for the core in its name (section 6, "The system's calendars and contacts"), its own code never reading them |

**A socket in the group's container needs no network entitlement** (measured, section 11, row 1): Cera Calendar and
Cera Contacts, which hold none, and Cera Mail signed without `network.client`, connect to `core.sock`; the core,
which holds `network.client` and not `network.server`, binds and listens on it.

### The system's calendars and contacts

In the core process, behind the same core code Linux uses (ROADMAP.md, M3, MP). The person is asked by macOS in the
outer bundle's name, "Cera Mail", though the core asks: TCC takes the app that holds the helper as the one asked for,
and asks only when Cera Mail holds the calendars' and contacts' entitlements too (measured, docs/design/system-calendars.md,
"On the Mac"); Cera Mail's own code never reads them.
- **In from the system** (contacts and calendars synced one way into Proton): EventKit and the Contacts framework,
  read only, over every account the Mac has, iCloud's among them (`contacts::sync`, `calendar::from_system`).
- **Out to the system** (Proton's events shown in Calendar.app and its widgets): calendars Cera makes in the
  Mac's local source ("On My Mac") through EventKit, and nowhere else. A calendar made in the default source may be
  iCloud's, which would copy decrypted events to Apple's servers (PRINCIPLES.md, 5), so the mirror takes the source of
  kind `local` itself and is not offered where the Mac has none. Measured: the local source is there with no iCloud
  account, and a calendar made in it is written and shown under On My Mac; **to prove** that it stays with iCloud's
  calendars on, which the VMs cannot show. Built (MP2): the core's mirror over EventKit's records, Swift's adapter doing
  EventKit's plain operations only (ARCHITECTURE.md, "The mirror on the Mac").
- **For other apps** (ARCHITECTURE.md, "The local CalDAV and CardDAV server"): the core's server on loopback, added by
  the person as an account in System Settings, Internet Accounts, where the data stays on this Mac. It is also the way
  out for contacts, which the Contacts framework cannot keep in a store of Cera's own.

## 7. One bundle tree, installed and updated as one

**Cera Mail.app holds the other two and the core,** as Xcode.app holds Instruments, Simulator and FileMerge, each its
own app with its own Dock icon, updated with Xcode:

```
/Applications/Cera Mail.app                      dev.hviid.Cera            the Mail app
  Contents/Applications/Cera Calendar.app        dev.hviid.Cera.Calendar   the Calendar app
  Contents/Applications/Cera Contacts.app        dev.hviid.Cera.Contacts   the Contacts app
  Contents/Helpers/Cera.app                      dev.hviid.Cera.Core       the core process ("Cera")
```

Why: one signature tree to notarise, one disk image, one thing in Applications to drag and to delete, and one
Sparkle update that replaces all four at once, so the core and the apps are always the same build. "Cera Mail" at the
top matches Linux's main launcher (DESIGN.md, the maintainer's 2026-12-28 naming). **Where each sits decides where
macOS shows it:** on macOS 26 Spotlight's Apps view lists the apps in a bundle's `Contents/Applications`, which
Apple's engineers say is where apps meant to be opened by the person go, as Xcode's are; a reply in the same thread
has those in `Contents/Helpers` left out (forum thread 806244). So Cera Calendar and Cera Contacts should be found and
opened like any app, and the core, a helper, not offered. Finder's Applications folder shows Cera Mail alone; Cera Mail's Window menu, Dock
menu and Go To open the other two, and the first run says where they are. Measured (section 11, row 7): Spotlight's
index and its window list Cera Mail, Cera Calendar and Cera Contacts and not the core; the Apps view's search finds the
three, but its grid, browsed without a search, shows Cera Mail alone. Spotlight names a nested app by its file name,
the same in every build, so a Mac with two trees (a Dev and a release, or an agent's build left beside the install)
lists "Cera Calendar" once for each, with its tree's name under it (seen on test VM 1, 2027-01-02, W28P1); with one
tree it lists each app once. This is why the build Mac keeps no built app (ARCHITECTURE.md, "The build Mac keeps no
built app"; D-0140). Kept so, at that cost (the maintainer, 2027-01-01, D-0020: "it is important that they update together, and
can be distributed together, so we pick A even though its a real issue"): a person who finds apps by browsing the
grid does not see Cera Calendar and Cera Contacts there. An app kept in the Dock stays there, and opens the
new build, after the tree is deleted and put back as an update replaces it. The nested three have one file name in
every build (`Cera Calendar.app`, `Cera Contacts.app`, `Cera.app`), since Cera Mail embeds them by it; a Dev build's
" Dev" is in their display names alone.

**Not chosen:** three apps side by side in Applications. Each would need its own Sparkle update, run one after another
and not atomically, so an app and the core could be different builds between two of them; the disk image would ask for
three drags. A **`.pkg` installer** (Office's way): it asks for an administrator's password, and Sparkle's package
updates do too.

**Cera Mail.app run from the disk image or Downloads** is translocated by Gatekeeper to a path that goes away; the
core is not started from there, and the window says "Move Cera Mail to Applications" with Move (as many Mac apps do).
Measured with the notarised disk image marked as a browser's download (section 11, row 11): Gatekeeper asks once
whether to open it, then runs it from `AppTranslocation`; the window says "Move Cera Mail to Applications" and no core
starts. A quarantined tree copied by something other than Finder is translocated from Applications too, and each nested
app opened by itself is translocated alone, apart from its tree, so each app checks for itself (`cera_wire::tree`: a
path under `AppTranslocation`, or a read-only volume). The page (8B) says how to move it and offers Quit, and Show in
Finder for a tree elsewhere on the disk; Cera moves nothing itself, since a sandboxed app cannot write to Applications.

**The disk image:** `cera-<version>-<build>-arm64.dmg` (as the Linux files, `cera-<version>-<build>-x86_64.*`), one signed and notarised image holding Cera Mail.app and a link to
Applications, as Vox Nubis's. Signed inside out, each bundle with its own entitlements and profile (Xcode's archive
does the order), notarised once, stapled.

**Sparkle,** in the core process, since it runs longest and checks in the background (Vox Nubis's settings: Cera's own
Ed25519 key and feed, Get Beta Versions in Settings, General, the sandboxed installer service). Sparkle tells the
bundle it updates from the one it quits and opens again (`SPUUpdater`'s host bundle and application bundle, a
pairing Sparkle's documentation on bundles describes): the host is the outer Cera Mail.app, replaced whole, and the
application is the core's, which Sparkle opens again as any launch opens it. Two things follow from the core having
no Dock icon:
- **An update found in the background is said, not sprung.** Sparkle's own guidance for an app with no Dock icon is
  its gentle reminders, since a window from such an app may open behind everything: the core tells the apps an update
  is there (the window's notice, "Cera 0.2.0 is available." with its Update Cera… button, in every app's window, and
  a row leading the menu bar item's menu, "Update Cera…"), and Sparkle's window opens when the person asks.
- **Check for Updates…** in each app's app menu, after About Cera, asks the core, which shows Sparkle's window, the app
  yielding the activation (`NSApp.yieldActivation`) so the core's window comes in front.
What the sandbox needs, in the core alone (`Config/Core-Info.plist`, `Config/Core.entitlements`, measured 11A):
`SUEnableInstallerLauncherService` in the core's own Info.plist, since Sparkle reads it from the process it runs in,
and the temporary exception to look up the installer's two Mach services, whose names are the **host's** identifier
with `-spks` and `-spki` (`dev.hviid.Cera-spks`; a Dev build's `dev.hviid.Cera.Dev-spks`), not the core's. The feed's
address and the public key are Cera Mail's (`SUFeedURL`, `SUPublicEDKey`, the host's), the key also in the core's.
The feed is read with the core's `network.client`, so the downloader service is not needed. Automatic checks are on
from the start (`SUEnableAutomaticChecks`), so Sparkle never asks its first-run question, whose window would open
behind; automatic downloads stay off, Sparkle's default, so an update is said before it is fetched. The channel is
Get Beta Versions (`cera_core::updates`): Sparkle's `beta` channel where it is on, none otherwise, and its default is
decided once, the first time the feed is read (on where the running build is newer than the newest release, or there
is no release yet, so a beta tester stays on betas), and kept in the preferences.
A Dev build reads a feed only from its command line (`-updateFeed URL`), so no release ever replaces it;
`-checkForUpdates YES` checks with Sparkle's window, `background` as the scheduled check does, `download` the same
with automatic downloads on (Updates/Updates.swift).

**Restarting what was open** (ARCHITECTURE.md, "Restarting for an update", the core's `update_restart`, as on
Linux): Sparkle is held where it would install (`willInstallUpdateOnQuit`'s immediate install, for an update
downloaded on its own; `shouldPostponeRelaunchForUpdate`, for Install and Relaunch in its window) and the core asks
`update_restart`; a message on its way and an editor open hold the restart as on Linux (each app tells the core while
an event or contact editor is open, `ToCore::Editing`); the core notes the apps with a window shown, routes Quit to
every app, and each composer closes as its window would, its draft saved and noted (`restart.json`, in the core's
container); once the apps have gone the core lets Sparkle go on, which ends the core, installs and opens the core
again; the new core opens again each app that had a window shown (with `activates` off), each window as at any start,
each composer on its draft. An app that was not open is not started; a core that ran alone comes back alone.

**The Homebrew cask:** the Mac's part of `jakobhviid/tap/cera` and `cera@beta` (`ci/cask.py`, written when a release is
published with `--mac`): `on_macos` with the disk image `cera-VERSION-BUILD-arm64.dmg`, `depends_on arch: :arm64` and
`macos: :tahoe` (the deployment target, 26), one `app "Cera Mail.app"` (the disk image holds that bundle alone, the
other two apps and the core inside it), `uninstall quit:` the four bundle IDs in that order, the apps first and the core
last (a core quit alone makes the apps open it again; a quit asks the core to finish first, as Quit Cera does), and
`zap trash:` the four containers, each by its exact name, the group container `*.dev.hviid.Cera` and the empty
Application Scripts folders macOS makes for each (their glob the same), never `dev.hviid.Cera*`, which would take a Dev
build's too. Open at Login's registration goes with the bundle. The session's
Keychain item is not a file: `zap` leaves it, and Keychain Access removes it. **`auto_updates true`**: Sparkle updates
the app (`SPARKLE` in `ci/cask.py`), so `brew upgrade` leaves it, as Vox Nubis's cask does.
A release made without the Mac's part (`publish` with no `--mac`) carries the tap's Mac part over as it stands
(`--keep-mac-of`), so it never takes the Mac's away. The Linux part is as it was.

### Names fixed for good

Each of these is written into a person's Mac the first time Cera runs. Changing one later signs every account out,
loses settings or strands an update, so they are settled before the first beta and never after (decision 3):

| Name | Value | What changing it would cost |
|---|---|---|
| The four bundle identifiers | `dev.hviid.Cera`, `dev.hviid.Cera.Calendar`, `dev.hviid.Cera.Contacts`, `dev.hviid.Cera.Core` (a Dev build's begin `dev.hviid.Cera.Dev`) | A new container: the stores, the settings and the notification permission start over; the Dock's kept icons break |
| The App Group | `<team>.dev.hviid.Cera` | The socket's and the attachments' place; short on purpose (section 6) |
| The Keychain's access group | `<team>.dev.hviid.Cera.Core` | The session key is unreachable: every account signs in again |
| Sparkle's feed address and Ed25519 key | Cera's own (section 7) | No installed copy finds or trusts an update |
| The URL schemes and the pasteboard and file types of Cera's own | set with the features that need them | Links, drags and Spotlight's items made by an older build stop opening |
| The notifications' identifiers and categories | the core's (`mail/{account}/{message}` and its siblings) | A posted notification can no longer be withdrawn or answered |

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
- **Verso** (`../verso`, ARCHITECTURE.md, "Verso Drive on the Mac", "Verso for AI agents"): two processes, the gallery
  and the File Provider extension, sharing a team-prefixed App Group (no provisioning entry needed) and a Keychain
  group; only the extension opens the store; and a Unix socket in the group's container served to a process outside
  the app. Cera takes the team-prefixed group, one opener of the store and the socket; it differs in sharing no
  session and no Keychain group, since Proton's refresh rotates and Immich's does not.
- **Vox Nubis** (`../vox-nubis`, ARCHITECTURE.md, "The Mac's build" to "Running in the background on the Mac"): the
  bridge to Swift (UniFFI, `mac/build-rust.sh`, the generated bindings in a module of their own, XcodeGen's
  `project.yml`), the sandbox from the start, the data-protection Keychain with its access group, Sparkle inside the
  sandbox, a sandboxed helper opening the app through Launch Services at login (measured on the VM), and
  `UpdateRestart`. One app and one process there; Cera adds the split.

## 9. What changes elsewhere, and what does not

- **Linux:** nothing in what the person meets. It stays one process with three launchers, and its windows call the
  core directly; `cera_core::remote`, `cera-wire` and `cera-client` are not used by the GNOME app. **Flatpak impact:**
  none (nothing in the Flatpak changes, and nothing here assumes more than one process on Linux).
- **What GNOME's windows decide moves into the core first.** "Nothing in Swift decides" (ROADMAP.md, M3) holds only
  if nothing in GTK decides either: where `linux/cera` keeps a rule or a state that is not drawing (the Undo of a
  window and its ten minutes, the selection after a move, a message's flight and its words, the files it keeps
  itself), the Mac would have to write it again in Swift or go without. An inventory of those, each moved into the
  core with its test or named as drawing, comes before the wire is cut around them (ROADMAP.md, M3, 7D).
- **The core:** has the service (`cera_core::remote`) and the request-budget tests for it (`tests/core/guard.rs`):
  three apps opening the same views ask Proton what one window does (and the same Go To, once Go To is on the wire);
  an app's crash and its reconnect ask nothing; a client's views read the store only; a held start asks nothing. A
  guard tripping in these tests is a bug.
- **The core has never been built for the Mac.** Its SQLCipher on CommonCrypto, the SDK's C code and the whole test
  suite on the fake Proton are assumed to work there (ROADMAP.md, M0, item 3). That is the first thing checked, on
  the build Mac, before any bundle (ROADMAP.md, M3, 7A).
- **The design** (`docs/design/mac.md`): each app has its own menu bar, so the one menu bar whose View followed the
  window becomes three apps' menus, each Apple's own app's (mac.md, "The menu bar"); the Dock section and Settings
  follow this document; and mac.md, "What is the Mac's, what is Proton's, and what is the same on both", holds the
  rules for a person who uses both platforms.

## 10. The maintainer's decisions

All fourteen settled by the maintainer on 2026-12-29, each as recommended unless said; what the VM shows can bring
one back (decision 2 by finding 7 of section 11).

1. **Outside the App Store.** Developer ID, signed and notarised, updated by Sparkle and the cask, as Vox Nubis and
   Verso; the App Store would need another updater and its review of a helper and three apps in one.
2. **Calendar and Contacts inside Cera Mail.app** (Xcode's way): one update and always one build. Finder's
   Applications folder shows Cera Mail alone, while Spotlight and its Apps view list all three. **Splitting them out
   later** keeps every person's data, since settings, the Keychain item and the group's container follow the
   identifiers and the team, not the path; it costs one release that moves the two apps out and registers the login
   item again, Dock items pinned to the old place lost once, and Sparkle updating three bundles one after another, so
   the wire would have to take the build before it for good.
3. **The names fixed for good,** as section 7's table lists them (`dev.hviid.Cera`, `.Calendar`, `.Contacts`,
   `.Core`, the group and the Keychain group); changing one after the first beta signs people out or loses their
   settings.
4. **The oldest macOS: 26,** as Vox Nubis: one look to design and check, and the VMs run 27.
5. **Apple silicon only,** as Vox Nubis: one architecture halves the bridge's build and the disk image.
6. **Settings: the same pages in every app, named as GNOME's,** General, Accounts, Mail, Calendar, Notifications,
   Privacy and Security, AI Agents, drawn as the Mac's own Settings tabs, as Verso's and Vox's (the maintainer: the
   native window, nothing invented; mac.md 3.6).
7. **The main actions in one order on both platforms:** GNOME's built order in the Mac's toolbar too (Reply, Reply
   All, Forward; Archive, Trash; Move To, Label As, Snooze). The toolbar stays the person's to rearrange.
8. **Notifications are posted by the core process, as "Cera",** with one permission.
9. **⌘Q quits only the app it is pressed in,** with Quit Cera, for all four, in the menu bar item, the app menus (no
   key) and the Dock menus.
10. **Keep Running in the Background,** on by default, as Linux's Run in Background.
11. **An app with no window stays in the Dock until ⌘Q,** as Apple's three do.
12. **No window switcher in the sidebars,** as GNOME left it out once the dock showed three icons (2026-12-28): each
    app has its own identity; ⌥⌘1 to ⌥⌘3, the Window and Dock menus and Go To stay.
13. **Cera Calendar's Dock icon showing today's date** while the app runs is drawn by the app from the core's frame; with the app not running, a Dock tile plug-in in Cera Calendar's bundle (`mac/DockTile/`, MR2) draws it from the system calendar, since the Dock's process has no connection to the core, the weekday in the person's first language as the app's own drawing names it (`mac/Shared/Frame/DateSymbols.swift`, one file both build; FF). Built; seen loading and drawing today's date with the app not running on test VM 1 (2027-01-01, W22P3): with Cera Calendar in the Dock, its Dock Tile extension on in System Settings, Login Items and Extensions (it was on already), and the app opened once and quit (the tile stayed the plain icon after pinning and a Dock restart alone), the Dock's own process logged "the Dock tile plug-in was loaded" after it restarted and the tile said the day. The Dock loaded it from the app nested in Cera Mail's Contents/Applications.
14. **Four processes' memory is accepted** (three small SwiftUI apps and the core with the SDK).

## 11. To prove, in the order it is checked

On the macOS test VM, with empty apps in the real bundle tree, Dev identities and then a release-signed build
(ROADMAP.md, M3, 7B). Each finding is written back into this document before anything is built on it.

| # | To prove | If it fails |
|---|---|---|
| 1 | Three sandboxed apps and the sandboxed core talk over a socket in the group's container, with no network entitlement in the apps; a 31-character account name still binds | With the entitlement: the apps take `network.client` and the core `network.server`, said in section 6. Not at all: the launchd agent and its Mach service (section 2, "Not chosen") are measured next, with every point the forums report |
| 2 | Launch Services starts one core from three apps opened at once; the lock holds a second; a stale socket is taken over | The lock alone decides, and the apps wait for the socket rather than the launch |
| 3 | The peer check: `LOCAL_PEERTOKEN` and Security's code check on a sandboxed peer, both directions | The container's own protection and the socket's mode stand alone, said in section 3 |
| 4 | The Keychain item in the core's own group: kept, read at a login start, and refused to an app process, in a Dev build and a release-signed one | The item's group and the profiles are reworked before any account is kept |
| 5 | A notification posted by the core; its click and its buttons with the core running and not; the app opened and brought forward from Go To, the menu bar item and a notification | The asking surface is changed (the app posts the click's follow-up itself), never the rule that the core decides |
| 6 | Open at Login through `SMAppService.mainApp` from the nested core: registered, listed as "Cera", a real login starting it with no window | Vox Nubis's helper |
| 7 | Cera Calendar and Cera Contacts in Spotlight and the Apps view, kept in the Dock across a replaced bundle; the core not listed | The first run's words and the Window menu carry more; decision 2 is asked again with what was seen |
| 8 | `WKWebView` in Cera Mail with and without `network.client`: a body from Cera's scheme drawn, a remote picture refused by the rule list | Section 6 already takes the entitlement as likely |
| 9 | Sparkle in the core replacing the outer bundle with four processes of the old tree handled; the gentle reminder; the relaunch | Sparkle moves to Cera Mail, which then updates only while it runs, said to the maintainer |
| 10 | A release-signed, notarised build of the same empty tree passes 1 to 6 as the Dev build did | Whatever differs is fixed while the tree is still empty |
| 11 | Translocation: Cera Mail run from the disk image says Move and starts no core | The words and the check are corrected |
| 12 | The MCP tool, Cera's own signed binary run from a terminal, reaches `mcp.sock` in the group's container without macOS asking the person | The socket moves to a place of the person's own that the sandboxed core is let into, decided then |

**What the VM showed** (2026-12-30, 7B; macOS 27.2.1 on test VM 2; the empty apps of `mac/`, Cera Mail Dev signed for
development, then Cera Mail 2.3.0 signed with Developer ID, notarised and installed from its disk image). The rows
were proved with a hello of the frame's own in JSON lines; once the wire's frame and hello were built (7C), the
apps and the core were changed to speak them (a Swift stub of each end, since replaced by `cera-client` in the apps, 8B) and rows 1, 2,
3, 5 and 12 checked again on the Dev build: the three hellos welcome on protocol 1, a route carried and one held for an
app's hello, a command answered, the reconnect after `kill -9` in 0.2 s, Quit Cera, a line through `mcp.sock`.

1. **Holds.** The three sandboxed apps, Cera Calendar and Cera Contacts with no network entitlement, connected to the
   sandboxed core over `core.sock` in the group's container, in both builds; paths of 103 to 200 bytes bound and
   connected (section 6). The launchd agent was not measured, as the row held.
2. **Holds.** The three apps opened at once each asked Launch Services for the core and one core started; a second core
   started by its binary, and one by `open -n`, found `core.lock` held and ended having opened nothing; after a
   `kill -9` the three apps said "Reconnecting…", opened the core again, which took the socket left behind, and were
   connected 0.2 s later. Both builds.
3. **Holds** both ways, both builds, for a tree in `/Applications`; **fails** for a tree in `~/Applications` or
   Downloads, where the sandbox denies reading the peer's bundle, so Cera runs from `/Applications` alone (section 3,
   "Who may connect", 8A).
4. **Holds**, both builds, at a login start too (section 6, "The Keychain").
5. **Holds**, both builds: the core posts as "Cera" (one entry in System Settings, Notifications, with time-sensitive
   notifications offered); a click opens Cera Mail and brings it forward with the core running and with none (Launch
   Services starts the core for the click, which holds the "present" for Cera Mail's hello); Archive and Mark as Read
   are answered with the core running and with none, no app opened, the answer reaching a started core 0.1 s after its
   start. On macOS 27 the buttons are under the banner's Options. Go To's way (an app yielding its activation to
   another) and the menu bar item's rows brought the other app forward.
6. **Holds**, both builds, with one correction to section 2: Open at Login also lists the core under Background App
   Activity, whose switch ends the core and stops the login start (sections 2 and 5).
7. **Partly.** Spotlight lists Cera Calendar and Cera Contacts and not the core; the Apps view finds them by search but
   its grid shows Cera Mail alone; a kept Dock item survives a replaced tree (section 7). Decision 2 stands on this
   unless the maintainer weighs the grid otherwise.
8. **Holds**: Cera Mail needs `network.client`, and the rule list is what refuses a remote load (section 6).
9. **Holds** in a Dev build (2026-12-31, 11A; test VM 2, macOS 27.2.1, Cera Mail Dev signed for development, from a
   feed served on the VM): Sparkle in the sandboxed core read the feed, said the update (the notice in Mail's and
   Contacts' windows), downloaded and checked it against Cera's key, and its installer, launched through the host's
   `-spks` service, replaced Cera Mail Dev.app whole from outside the sandbox; the core relaunched as the new build and
   opened again the apps that had a window shown, all four bundles the new build and the tree's signature valid. Asked
   from Sparkle's window it waited for an open contact editor and went once it was cancelled; downloaded on its own it
   restarted Mail, Calendar and Contacts in four seconds. The same in a Developer ID build is checked with the first
   beta that carries the Mac (ROADMAP.md).
10. **Holds**: the Developer ID build passed rows 1 to 6 as the Dev build did. The core needs a Developer ID profile
    (`mac/release-profile.py`), which Xcode cannot make itself with the team's API key; the apps need none.
11. **Holds** (section 7, the disk image's copy translocated, the words said, no core).
12. **Holds** for the placeholder: the core's binary with `--mcp`, run from Terminal.app (which holds no Full Disk
    Access on the VM), reached `mcp.sock`, passed the core's peer check and echoed its lines, with no prompt, in both
    builds. **8C** (2026-12-30): the MCP server itself is on that socket now (the core's `mcp::server`, the tool's code
    checked by the core as an app's is), and the tool from Terminal.app and from SSH listed the tools, read the lab
    account's inbox places and returned a picture of Cera Mail's window, with no prompt (ARCHITECTURE.md, "Cera for AI
    agents", "On the Mac").

**What 8A showed** (2026-12-30; macOS 27.2.1 on test VM 2; Cera Mail Dev with the real core process through
`cera-bridge`, signed for development, in `/Applications`). The core took `core.lock`, raised its open files to 10240
from 256, served `core.sock` on protocol 2 and passed Cera Mail's check of its signature. Sign In… asked the core,
which opened Proton's page in Safari with the code; the lab account signed in there (Proton named the session
"Proton Mail for macOS", the Mac's own, apart from Linux's) and the core said `signed-in` to the app 1 s after the
confirmation. The guard's lines: 31 requests in the first minute, the account's first fill, then 6 or 7 a minute, the
event loops of the core, mail and contacts; a start again on the item kept in the core's Keychain group, with no
sign-in, 21 in its first minute (the start and the background's first calendar and contacts fills, section 5), then 9;
the guard stopped nothing. With Keep Running in the Background off the core ended once Cera Mail quit; with it on, Quit
Cera from the menu bar item quit Cera Mail and the core ended 20 ms later, no process left. The core's first look at
the calendar was refused by Proton (2011, "The time zone is not supported"): the VM's zone is `US/Pacific`, an alias
Proton does not take, which Cera sends as the system names it (ROADMAP.md).

**What 8E showed** (2026-12-30; macOS 27.2.1 on test VM 1; Cera Mail 2.4.0, the wave 8 frame signed with Developer ID,
notarised, from `cera-2.4.0-202612300559-arm64.dmg`, which `ci/release.sh build --mac` made). The app and the disk image were
each accepted by the notary service and stapled, and `spctl` said "Notarized Developer ID" of both. On the VM the image
marked as a download passed Gatekeeper; its copy in `/Applications` marked the same way was run translocated and
started no core (row 11), and without the mark the core started, passed Cera Mail's check of its signature and the
core's check of the app, and the web view drew the body. The release-signed sandbox refused nothing a Dev build is
given: the socket in the group's container, the Keychain, the notification entitlements (the core posted its test
notification; macOS allows none until the person does). The core's Keychain item was refused to the app (-34018), and
after Quit Cera the core started again on the session kept in its group with no sign-in, which is the Developer ID
profile covering the Keychain group in a release. Lab account A signed in through Proton's page in Safari ("Proton Mail
for macOS", apart from the Dev build's session). The guard's lines: 30 requests in the first minute, then 6 a minute;
the start on the kept session 20 in its first minute, then 9; nothing stopped.

## 12. Building, testing, and the size of the work

- **The gate tests the wire where it runs.** `cera-wire`, `cera_core::remote` and `cera-client` build and are tested
  on Linux, over a real socket and the fake Proton, with the request budgets; `cera-dev` drives a core through it. A
  Mac is needed only for what is the Mac's: the bundles, the entitlements, AppKit and SwiftUI.
- **The Mac's checks** are Vox Nubis's: `mac/check.py` compiling each check with the sources it checks, on the build
  Mac, and the bridge's own tests in the gate.
- **The core on a Mac, proved (2026-12-30, 7A):** the core and `cera-dev` build on the build Mac with no `cfg` of
  their own and no patch to the SDK, and the workspace's tests but `linux/`'s pass there against the fake Proton,
  the request budgets among them (`mac/build-rust.sh test`; ARCHITECTURE.md, "The Mac"). What it found for the core
  process: one core with one account holds 74 files open, and macOS starts an app allowed 256, so the core process,
  which holds every account's stores, raises its own limit at its start (`stores::allow_open_files`, in
  `Core::open`); nothing in the apps changes, since they open no store.
- **The windows are checked on the shared test VMs** (the `mac-test-vm` skill): the lock first, the lab accounts'
  kept sessions signed in once, the log's per-minute request count watched, Quit Cera before the lock is released.
  With no `osascript` over SSH, an agent looks at and reads the windows through the core's MCP server (its Interface
  group, ARCHITECTURE.md, "Cera for AI agents"), so that part comes early (ROADMAP.md, M3, 8C).
- **The size.** GNOME's app is about 56,000 lines of Rust over a core of about 73,000, calling some 300 of the core's
  types and functions. The Mac draws the same features in Swift, and each of those calls also crosses the wire: a
  message, its handling in the service and its call in the client, a dozen or so lines each, written with the window
  that needs it. The wire is therefore not a package of its own after its frame; it is a share of every window's
  package, and the waves are cut that way (ROADMAP.md, M3).

## Sources

Read on 2026-12-29. The forum threads were read as search results' summaries; each is read in full again when its
point is checked on the VM.

- Apple: [`SMAppService`](https://developer.apple.com/documentation/servicemanagement/smappservice),
  [`yieldActivation(toApplicationWithBundleIdentifier:)`](https://developer.apple.com/documentation/appkit/nsapplication/yieldactivation(toapplicationwithbundleidentifier:)),
  [App Groups entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.application-groups),
  [Accessing app group containers](https://developer.apple.com/documentation/xcode/accessing-app-group-containers),
  [Sharing access to keychain items among a collection of apps](https://developer.apple.com/documentation/security/sharing-access-to-keychain-items-among-a-collection-of-apps),
  [Placing content in a bundle](https://developer.apple.com/documentation/bundleresources/placing-content-in-a-bundle),
  [`NSDockTilePlugIn`](https://developer.apple.com/documentation/appkit/nsdocktileplugin).
- Apple's developer forums: a launchd agent's Mach service under an App Group's prefix
  ([745720](https://developer.apple.com/forums/thread/745720), [703702](https://developer.apple.com/forums/thread/703702),
  [835003](https://developer.apple.com/forums/thread/835003)) and a Developer ID build refused one
  ([808940](https://developer.apple.com/forums/thread/808940)); an agent registered for a running app starting a second
  instance ([745712](https://developer.apple.com/forums/thread/745712)); a notification's click with two instances
  ([840582](https://developer.apple.com/forums/thread/840582)); `UNUserNotificationCenter` from a launch agent
  ([679326](https://developer.apple.com/forums/thread/679326)); Unix sockets in a sandbox and their paths
  ([788364](https://developer.apple.com/forums/thread/788364), [756756](https://developer.apple.com/forums/thread/756756),
  [817602](https://developer.apple.com/forums/thread/817602));
  `LOCAL_PEERTOKEN` ([850777](https://developer.apple.com/forums/thread/850777)); `WKWebView` and the network
  entitlement ([116359](https://developer.apple.com/forums/thread/116359)); group containers on macOS 15
  ([758358](https://developer.apple.com/forums/thread/758358)); apps in `Contents/Applications` shown by macOS 26's
  Spotlight ([806244](https://developer.apple.com/forums/thread/806244)).
- Sparkle: [updating bundles](https://sparkle-project.org/documentation/bundles/),
  [Gentle update reminders](https://sparkle-project.org/documentation/gentle-reminders/),
  [Sandboxing](https://sparkle-project.org/documentation/sandboxing/).
- Chromium: [Mac App Mode](https://www.chromium.org/developers/design-documents/appmode-mac/),
  [`chrome/app_shim`](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/app_shim/),
  [`components/remote_cocoa`](https://chromium.googlesource.com/chromium/src/+/HEAD/components/remote_cocoa/).
- Microsoft Office's group container `UBF8T346G9.Office`, as Microsoft's and universities' support pages describe it
  (for example [Brown University's](https://ithelp.brown.edu/kb/articles/office-365-on-macos-read-only-issue)).
- The family: `../verso/ARCHITECTURE.md` ("Verso Drive on the Mac", "Verso for AI agents"),
  `../vox-nubis/ARCHITECTURE.md` ("The Mac's build", "The bridge", "The Keychain", "The sandbox", "Updates with
  Sparkle", "Open at Login", "Running in the background on the Mac"), `../vox-nubis/mac/project.yml` and
  `mac/LoginItem/main.swift`.
