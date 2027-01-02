---
name: mac-test-vm
description: Use before touching either macOS test VM (running, installing, clicking through or screenshotting a Mac build of Cera). The two VMs are shared with Vox Nubis and Verso, one agent per VM at a time across all three projects, through the same locks on the workstation; covers taking and releasing a lock, what to check first, Dev builds' profiles, and the Mac rules. Building needs no lock (the mac-dev rules of Verso and Vox Nubis).
---

# The macOS test VMs, shared with Vox Nubis and Verso

Two throwaway macOS VMs on the maintainer's Apple hardware, kept for agents to **run and check** Mac builds on. They
never build: builds come from the build Mac (Verso's and Vox Nubis's `mac-dev` skills) and are copied over. Verso's
`../verso/.claude/skills/mac-test-vm/SKILL.md` describes what is set up on them, how to drive and look at them, and
their traps; read it before the first use. This skill is what Cera adds: that Cera shares them (maintainer,
2026-12-26).

| VM | From the workstation | Lock (on the workstation) | In the team's devices |
|---|---|---|---|
| 1 | `ssh verso-mac-vm1` | `/tmp/vox-mac-lock` | "Verso test VM 1" |
| 2 | `ssh verso-mac-vm2` | `/tmp/vox-mac-lock-2` | "Verso test VM 2" |

Both have the account `developer` and the key `~/.ssh/id_ed25519_verso_mac_vm` (in the workstation's
`~/.ssh/config`). Their addresses are in the private stacks repository (`hosts/network/ip-allocation.md`), never in
this one, which is to be public.

## One agent on each VM, whatever the project

Each VM has one screen and one session, so one agent uses it at a time, of Cera, Vox Nubis or Verso. Take the VM's
lock before anything on it, and keep it until you are done:

```sh
lock=/tmp/vox-mac-lock                 # VM 1; /tmp/vox-mac-lock-2 for VM 2
mkdir "$lock" && echo "cera-<task>" > "$lock/owner"   # mkdir is atomic: it fails when someone holds it
cat "$lock/owner"                      # who holds it
# when done, and only if the owner file is yours:
[ "$(cat "$lock/owner")" = "cera-<task>" ] && rm "$lock/owner" && rmdir "$lock"
```

- Name yourself `cera-` and your task, so another agent can tell who holds it.
- **The locks are on this workstation, never on the VM:** take, read and release them in a local shell, not inside
  `ssh verso-mac-vm1`. Three agents on 2027-01-02 looked for their lock on the VM, found none, reported it "gone"
  and left it held here.
- **Never break or remove someone else's lock.** A taken lock is someone's check under way: use the other VM, wait,
  or ask the maintainer. A lock whose holder is surely gone is the maintainer's to clear.
- **Look first:** once you hold the lock, check what runs on the VM. Never quit or reset another project's app there.
- Vox Nubis's `lab/pool.sh` (`mac_lock`, lease and return) and `lab/mac-vm/vm.sh` (`MAC_VM=1|2`), and Verso's commit
  c3224649, take the same locks; follow the convention, a script of Cera's own may come with the Mac app (M3).

## Cera leaves nothing running

Cera on the Mac is three apps and a core process with no Dock icon, which runs on after the apps quit (Keep Running in
the Background is on by default; `docs/design/mac-process-model.md`, 5). On a VM that core holds the lab accounts'
sessions and goes on asking Proton after the agent has left, where nobody watches its request count.

- **End every check with Quit Cera** (the menu bar item's last row, or each app's app menu), never by quitting the
  apps alone, and look that nothing of Cera's is left (`pgrep -fl 'Cera'`) before the lock is released.
- **Watch the core's log** for its per-minute request count while Cera runs, and quit it at once if the count climbs
  with no reason (AGENTS.md).
- A Dev build is `dev.hviid.Cera.Dev` and its siblings, with containers, an App Group and Keychain items of its own,
  so it never opens a release's stores.
- Open at Login registered for a check is switched off again before the lock is released.

## Dev builds

Both VMs are registered with the Apple team. If a signed Dev build fails to start with launch error 163, Xcode reused
a cached managed profile from before a VM was added: move that `.provisionprofile` out of
`~/Library/Developer/Xcode/UserData/Provisioning Profiles` into the checkout's git-ignored build folder, and build
again with `-allowProvisioningUpdates`.

## Cera's tree on a VM (learned in 7B, 2026-12-30)

- **The tree:** `Cera Mail Dev.app` (or `Cera Mail.app`) in Applications holds `Contents/Applications/Cera
  Calendar.app`, `Cera Contacts.app` and `Contents/Helpers/Cera.app`, the core; the nested names are the same in a Dev
  build. Build it with `mac/dev-app.sh --build-only` on the build Mac (through `mac/dev-app.command`): it leaves the
  tree zipped as `mac/build/DevData/Cera Mail Dev.zip` and no app on the build Mac (D-0140); copy the zip through the
  workstation and `ditto -x -k` it into the VM's Applications. Spotlight names a nested app by its file name, so a VM
  with both a Dev and a release tree lists "Cera Calendar" twice, each with its tree's name under it (W28P1).
- **The log** is the subsystem `dev.hviid.Cera` (`dev.hviid.Cera.Dev` for a Dev build), one category per process
  (`mail`, `calendar`, `contacts`, `core`): `/usr/bin/log show --last 2m --style compact --predicate 'subsystem
  BEGINSWITH "dev.hviid.Cera"'`.
- **Quit Cera** is the menu bar item's last row (left of the input menu in the menu bar); `pgrep -fl Cera` after it.
  `pkill` of the core alone makes the apps reopen it within a second, by design.
- **Open at Login** is switched by the core: `open ".../Contents/Helpers/Cera.app" --args -openAtLogin off` with
  **no core running** (`open --args` to a running app passes nothing), then `sudo sfltool dumpbtm` shows the
  disposition. Leave it `disabled` before the lock is released.
- **A fresh bundle's notifications** are off until allowed in System Settings, Notifications (the request's banner
  goes unanswered over SSH); choose Persistent there to click them at leisure. On macOS 27 a notification's buttons
  are under its Options, which shows on hover.
- **What a person's terminal meets:** SSH has Full Disk Access on the VMs and Terminal.app has not, so a check of a
  prompt (a group container read from outside the app) runs as a `.command` file opened in Terminal
  (`open -a Terminal x.command`, its output to a file).
- **A reboot clears `/tmp`** on the VM; servers and files a check put there are gone after one. macOS reopens the apps
  that were running (and not quit) at the reboot, which starts the core on its own: Quit Cera before rebooting to test
  the login start.
- **A disk image as a download:** `xattr -w com.apple.quarantine "0083;$(printf %x $(date +%s));Safari;" FILE.dmg`
  before mounting; Gatekeeper's first-open question is then answered by a click on Open.
- **Clicking where a screenshot shows:** VM 2's screen is 4770 pixels wide and 2385 points; `cliclick` takes points.
  A screenshot scaled to 1400 wide (`sips -Z 1400`) is multiplied by 1.70; one of a region (`screencapture -R`) is in
  pixels, halved. `cliclick p` says where the pointer went, `screencapture -C` draws it.
- **cliclick's arrow keys leave fn held** (9D, 2026-12-30): after `kp:arrow-down` the next `t:` text carried fn, so an
  "e" was fn-E and opened Emoji & Symbols over the window. Send `ku:fn` after an arrow, before typing again.
- **Look before typing a secret** (10E2, 2026-12-31): a modifier left down turns `cliclick t:` text into shortcuts, so a
  lab user name typed into Proton's page became ⌘T, ⌘O, ⌘I and more in Safari and Finder (nothing typed as text, but
  windows to close after). Release them first (`cliclick ku:cmd ku:fn ku:shift ku:alt ku:ctrl`), type one harmless
  character into the field and look, then delete it and type the value.
- **A real click, a real drag, keys with modifiers and the scroll wheel** (W23P2, 2027-01-02): `mac/Checks/vmdrag.sh VM
  COMMAND ...` copies `mac/Checks/vmdrag.swift` to the VM, compiles it with `swiftc` into `/tmp/cera-vmdrag` (keyed by
  the source's hash, removed after the check) and runs it; never osascript. `drag X1,Y1 X2,Y2`, `click X,Y [--count 2]
  [--right] [--mods cmd,shift,alt,ctrl]`, `down`/`to`/`up` (a drag in parts, a screenshot between), `move`, `key CODE
  [--mods]` (Return 36, Escape 53, Tab 48, arrows 123 to 126), `scroll X,Y DY` (negative scrolls down), `pos`. Points,
  as `cliclick` takes them. What it did that `cliclick` could not: opened the menu bar panel and its "…" menu, closed a
  crash dialog, moved a file into a Finder folder, started the Mail sidebar's and list's drag sessions, held ⌘ and ⇧
  through a row drag, dragged in Customize Toolbar. Traps: **a short drag (under about 50 points, within a row or the
  next) in the sidebar only follows the selection and starts no session**; make a long first leg (`down`, `to` 140
  points away, `to` the target, `up`); **overlapping runs leave a modifier or the button down** (`cliclick ku:cmd
  ku:fn ku:shift ku:alt ku:ctrl` and `vmdrag up X,Y`); a sidebar that stops taking clicks after many synthetic drags
  takes them again when Mail is quit and opened (keys worked all the while); **a file dragged out by an app is given
  its type's extension by the system**, so check the name it lands under.
- **VoiceOver and focus rings without a System Settings click:** `cliclick kd:cmd kp:f5 ku:cmd` toggles VoiceOver (its
  caption panel shows what it says; `pgrep -l VoiceOver` tells if it runs), `vmdrag key 124 --mods ctrl,alt` moves it
  on; press the same keys again to turn it off. `AppleKeyboardUIMode` reads 2 already on the VMs; a focus ring was not
  seen in Mail's sidebar with Tab (W23P2), so look at a screenshot after each Tab rather than assume.
- **VM 2's zone is America/Los_Angeles** while the lab accounts' Proton zone is Europe/Berlin: an event at a European
  morning lies above the grid's first shown hour; scroll the grid up or find it with Search Events.
- **Cera runs from `/Applications` alone:** the peer check holds only there (mac-process-model.md, section 3), so a
  tree in `~/Applications` or Downloads starts no core and each app says Move to Applications; a second copy for a
  check goes nowhere in the home folder.

## A release from its disk image (8E, 2026-12-30)

A release build is `dev.hviid.Cera` and its siblings, apart from a Dev build's `dev.hviid.Cera.Dev`: its own containers,
App Group and Keychain items, so a lab account is signed in once more on it, with the Dev build's session untouched.
`ci/release.sh build --mac` makes `target/builds/VERSION-BUILD/cera-VERSION-BUILD-arm64.dmg` (a build without `--mac` has no Mac part); on the VM (`ssh verso-mac-vm1`,
`verso-mac-vm2`; `cliclick` is `/opt/homebrew/bin/cliclick`, not on the SSH PATH):
- **Copy and judge it as a download:** `scp` it to `/tmp`, `xattr -w com.apple.quarantine "0083;$(printf %x $(date
  +%s));Safari;" FILE.dmg`, then `spctl --assess --type open --context context:primary-signature -v FILE.dmg` and
  `xcrun stapler validate FILE.dmg` say "Notarized Developer ID" and worked.
- **Install:** `hdiutil attach -nobrowse -quiet FILE.dmg`, `ditto "/Volumes/Cera/Cera Mail.app" /Applications/"Cera
  Mail.app"`, `hdiutil detach`; then `spctl --assess --type execute -v`, `codesign --verify --deep --strict` and
  `stapler validate` on the app. A copy `ditto` makes carries no quarantine; to meet Gatekeeper's question, mark the app
  with `xattr -w com.apple.quarantine ...` and `open` it: **it is then run translocated** (`AppTranslocation`, no core:
  the design's row 11), since only Finder's copy and a click on Open clear that. For a real run, quit that copy, take
  the mark off (`xattr -dr com.apple.quarantine "/Applications/Cera Mail.app"`), and `open` it again; a question left
  on the screen is answered by a click on Open.
- **Sign in once:** Sign In… in the frame opens Proton's page in Safari, a new tab in the window that is there (leave
  other projects' tabs alone; close yours with ⌘W). Type the lab account's user, then password and the TOTP code from the
  main checkout's git-ignored `.env.local`, **piped to the VM's stdin, never on a command line**:
  `printf '%s\n' "$value" | ssh VM 'IFS= read -r v; /opt/homebrew/bin/cliclick "t:$v" w:300'`, then `kp:return`;
  the TOTP from a short python (`hmac` over the base32 secret, 30 s steps, waiting for a fresh window); decline
  Safari's "Save Password" with Not Now; press Confirm. The frame logs `the sign-in ended: signed-in`. The script that
  reads `.env.local` stays in `~/scratch/`, never in the repository, and the screenshots of the pages (they show the
  lab user name and the VM's public address) are deleted with it.
- **Coordinates on VM 1:** the screen is 3848 pixels wide, 1924 points: a screenshot scaled to 1400 wide (`sips -Z 1400`)
  multiplies by 1.374 into the points `cliclick` takes (VM 2 is 4770 pixels: 1.70). A window from another project in
  front is no reason to touch it: click the Cera window's own title to bring it forward.
- **What to read:** the core's log (`~/Library/Containers/dev.hviid.Cera.Core/Data/Library/Caches/logs/cera.log`) has the
  guard's `requests sent to Proton in the last minute or more, by kind` line once a minute: 30 in the first minute of
  a signed-in account, 6 a minute after (the event loops); a start on the kept session, with no sign-in, 20 in its first
  minute and 9 after, which also shows the release profile covers the core's Keychain group. `Ask for the Core's
  Keychain Item` in the frame must be refused (-34018). The menu bar item (an envelope at the top right, about
  x=1647, y=14 points on VM 1) has the test notification, Open at Login, Keep Running and Quit Cera.
- **Leave it as 7B left it:** Quit Cera (the menu bar item's last row), `pgrep -fl Cera` empty, nothing of Cera in
  `sudo sfltool dumpbtm`, the app and its kept session left installed (never sign out), the lock released. Do not
  `open` the core by its path to look at it: that starts one.

## The Mac rules (Vox Nubis's AGENTS.md, Verso's mac-dev skill)

- No `osascript` over SSH, ever.
- No System Settings, `sudo` or `defaults write` on the build Mac. `sudo` and settings are allowed on the test VMs
  only.
- Never write the Mac's address or the signing team into a public repository.
