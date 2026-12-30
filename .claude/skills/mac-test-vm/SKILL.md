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
  build. Build it with `mac/dev-app.sh --build-only` on the build Mac (through `mac/dev-app.command`), copy it with
  `ditto -c -k --keepParent` there and `ditto -x -k` into the VM's Applications, through the workstation.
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
- **Cera runs from `/Applications` alone:** the peer check holds only there (mac-process-model.md, section 3), so a
  tree in `~/Applications` or Downloads starts no core and each app says Move to Applications; a second copy for a
  check goes nowhere in the home folder.

## The Mac rules (Vox Nubis's AGENTS.md, Verso's mac-dev skill)

- No `osascript` over SSH, ever.
- No System Settings, `sudo` or `defaults write` on the build Mac. `sudo` and settings are allowed on the test VMs
  only.
- Never write the Mac's address or the signing team into a public repository.
