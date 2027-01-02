---
name: lab-desktop-vm
description: Use to run and look at Cera's GNOME app on a real desktop (its windows, signing in through Proton's page, the keyring) or to take screenshots. Several Fedora 44 VMs with a headless GNOME 50 session on the Erebus Incus host (lab/gnome-vm/), adapted from Vox Nubis's skill of the same name; covers bringing it up, putting a build in, signing the lab accounts in, driving the window and looking at it.
---

# Cera's GNOME VM

Erebus is the maintainer's Incus host. Read `../erebus/AGENTS.md` and its `docs/traps.md` before the first call, use
its `bin/incus` wrapper only (the scripts do), and check access with
`../erebus/bin/incus info </dev/null | grep auth:` (it prints `auth: trusted`). The scripts are bash: never source
`lib/erebus.sh` from zsh.

What you get: `ind-cera-gnome-1`, `-2` and `-3` in project `lab` (several agents can check at once, one per VM), each Fedora 44 with GNOME Shell 50, the portals (Nautilus for the file
chooser, which xdg-desktop-portal-gnome hands to it), GNOME Keyring, GTK 4,
libadwaita, WebKitGTK 6 and libspelling (the composer's spelling), GNOME's AppIndicator extension (so Cera's top bar icon shows, "The top bar" below), the user `tester` with linger. Each has 2 vCPU and 4 GiB; Erebus
(64 GiB) is shared, so take one VM, not two, and leave the others to the next agent. A new VM is made with
`GNOME_VM=ind-cera-gnome-4 up.sh --fresh` under a lock on it (add the name to `CERA_VMS` in `locklib.sh`).

## The loop

**Take a VM's lock first, as its own command**, and go on only if it prints TAKEN: one agent on a VM at a time. Every
script below refuses to run unless `CERA_VM_HOLDER` names the holder of a VM, and works on that VM by itself (set
`GNOME_VM` only to be sure of which). From a worktree, run the main checkout's scripts with your own build
(`deploy.sh <your target>/debug/cera`) until your branch has `lock.sh`. Release the lock when done; never break
another's.

```sh
lab/gnome-vm/lock.sh take cera-<task>     # TAKEN by cera-<task> on <vm>, or BUSY and the holders: do other work, try later
lab/gnome-vm/lock.sh who                  # every VM and its holder
export CERA_VM_HOLDER=cera-<task>
lab/gnome-vm/session.sh            # starts the VM if it is stopped, then the headless shell, the portals, the keyring unlocked
toolbox run -c cera cargo build -p cera     # with the linker environment (AGENTS.md)
lab/gnome-vm/deploy.sh             # the build, stripped, at /opt/cera/cera, the Dev desktop files (Mail's, Calendar's, Contacts')
                                   # (without it GNOME Shell shows none of its notifications) and the Dev
                                   # search provider (the Shell reads it as it starts: session.sh once)
lab/gnome-vm/run-in-session.sh -d /opt/cera/cera
lab/gnome-vm/shot.sh ~/scratch/cera-vm/shot.png      # then look at it with the Read tool
lab/gnome-vm/input.sh click 640 571                  # synthetic input (exp/input.sh: click, type, key, combo, scroll)
lab/gnome-vm/lock.sh release cera-<task>  # when done: the VM stays running and signed in, for the next agent
```

`up.sh` (restore the fresh snapshot) and `down.sh` (delete the VM) are rare: `up.sh` signs the VM out (see Traps), so
use it only for a clean check or the first time.

## Several VMs, the lock and the timeout

(The KDE Plasma VM, `ind-cera-kde-1`, is under the same lock and timer, taken by name; its skill is `lab-kde-vm`.)

- **One lock per VM**, a directory under `/tmp` named for the VM (`/tmp/cera-gnome-vm-lock` is `ind-cera-gnome-1`'s,
  as before; the others add `-<vm>`). `lock.sh take NAME` takes the first free VM, `take NAME <vm>` a given one,
  `release NAME` gives back whichever you hold (and says so; it does not stop the VM), `who` lists every VM and its
  holder, with a STALE mark past 4 hours. `lab/gnome-vm/locklib.sh` holds the list (`CERA_VMS`).
- **Release and leave it running** unless you know no one will need the VM for hours: a start takes real time, and
  the VM costs little. Do not `incus stop` it yourself otherwise.
- **The timeout is a timer on the workstation** (`reap.sh`, every 10 minutes, a user systemd timer, no root). It stops
  a RUNNING Cera VM that has had no lock holder for 2 hours, counted from its last release (or from when the timer
  first saw it free), and logs a lock held for more than 4 hours as stale; it never breaks one, so release yours.
  The log is `~/.local/state/cera-gnome-vm/reap.log`. A stopped VM keeps its disk and its sign-ins: `session.sh`
  starts it again.
- **Install or update the timer** on the workstation with `lab/gnome-vm/install-timer.sh` (it copies `reap.sh` and
  `locklib.sh` to `~/.local/share/cera-gnome-vm/` and enables `cera-gnome-vm-reap.timer`; run it again after either
  changes). Check it with `systemctl --user list-timers cera-gnome-vm-reap.timer` and
  `lab/gnome-vm/reap.sh --dry-run` (it says what it would stop).
- The VMs 2 and up carry `user.keep=true`, so no one's `up.sh` sweeps them for their 72-hour expiry and loses their
  sign-ins.

Look after each action, again about 40 s later (the event loop's interval), then do the reverse action so the lab
accounts end as they began.

**Watch the requests while the app runs** (AGENTS.md, "Never more requests than the person's own use"): Cera's log
says once a minute how many requests each account sent to Proton, by kind ("requests sent to Proton in the last
minute"). Follow it during every check; if a count climbs with nothing being done, or one kind repeats far more than
the action needs, stop the app at once and report it. Put the counts you saw in the check's results.

## The top bar

Stock GNOME shows no StatusNotifierItem, so Cera's tray icon needs the AppIndicator extension
(`gnome-shell-extension-appindicator`). `up.sh` installs and enables it (`appindicator.sh`: the package, and a system dconf
default of `enabled-extensions`, so no session state is needed). A running VM gets it without a rebuild, its sign-ins
kept: `CERA_VM_HOLDER=<holder> lab/gnome-vm/appindicator.sh` then `session.sh` (a running shell reads the setting only at
start). Check with `run-in-session.sh gnome-extensions info appindicatorsupport@rgcjonas.gmail.com` (`State: ACTIVE`) and
`busctl --user list | grep StatusNotifierWatcher`.

- The icon is at the top bar's right, left of the network icon (about x 1130, y 16 on 1280x800); a click opens the menu
  (`input.sh click 1130 16`, then each item by its y). Zoom a crop for the icon's state:
  `ffmpeg -i shot.png -vf "crop=200:32:1080:0,scale=iw*4:ih*4:flags=neighbor" crop.png`.
- Clicks go through the extension, which sends an activation token: a window a click opens takes the focus
  (`Shell.Eval 'global.display.focus_window.get_title()'` says which).
- The item's state is on the bus: `busctl --user get-property :<unique name> /StatusNotifierItem
  org.kde.StatusNotifierItem Status IconName ToolTip` (the unique name from the watcher's
  `RegisteredStatusNotifierItems`). The tooltip is the status line.
- **A state you cannot make** (an account to sign in again without signing one out; offline while mail is unread, since
  unread comes first): serve a stand-in item with that icon name, `IconThemePath` at the app's icon folder
  (`~/.cache/cera-dev-build/icons`), and look at the real bar.
- **Join, the next event:** `CERA_DEV_LOCATION=https://meet.google.com/abc-defg-hij cera-dev create-event ...` makes an
  event with a meeting link; make it a month ahead, `update-event` it to ten minutes from now, open the Calendar window
  on the VM once (the window reads the weeks; the tray then shows their events with or without it, and reads the
  menu once a minute), and delete it
  after. `~tester/opened-uris` shows the link Join opened.
- **Holding two VMs under one name** (to put the extension on each): `release NAME` gives back every VM the name holds,
  so take the one you still need again at once, and give `GNOME_VM` to the scripts.

## Signing in

There is no browser in the VM: up.sh makes a handler that writes every address the session opens to
`~tester/opened-uris`. Click Sign In…, read the address
(`run-in-session.sh sh -c 'tail -1 ~/opened-uris'`), and open it in the Paseo browser, where the lab accounts had
web sessions: choose the account, Confirm. No password or CAPTCHA comes up. The window then shows the account.
**When the Paseo browser has no lab session** (it had none on 2027-01-02), `lab/gnome-vm/lab-sign-in.sh A|B` does it:
click Sign In… (or Add Account… in the main menu), then run it with `CERA_VM_HOLDER` set. It takes the address from
`~tester/opened-uris`, loads it in a headless Chromium, types the account's user name and password and the
authenticator code made from its secret, all read from `.env.local` as it runs, and presses Confirm on Proton's page.
It prints only the step it is at (`credentials`, `two-factor`, `confirm`, `done`), never a value from the file or the
page, and stops at once, never trying again, on a CAPTCHA or an error. `--look` lists the page's controls and types
nothing (for a form Proton has changed); `--shots <folder>` keeps a screenshot of each step (it may show the user name
and the IP address: keep it out of the repository, and delete it). It needs Playwright's Chromium headless shell in
`~/.cache/ms-playwright` and, run in the `cera` toolbox as the wrapper does, `nss` and `nspr` there; no npm package.
Every sign-in counts against Proton's rate (AGENTS.md): once per account per run, a kept session reused. To try it
with no new account, use Add Account… with an account Cera already has: Proton's page signs it in, and Cera says
"Already in Cera" and keeps the session it had (tried 2027-01-02, lab A on `ind-cera-gnome-3`: one sign-in, in the
first run). Never type a password or TOTP through a tool call whose arguments land in a transcript.

**Sign both lab accounts in once on each VM**, and keep them signed in (the restore of `up.sh` is what signs a VM out).
Never copy session files between VMs: a refresh token is single-use, so a copy would sign one of the two out. Never
Sign Out of a lab account.

## Cleaning up what a check made

An agent removes from a lab account what it made there, named so it is plainly a test's, and never anything it did not
make (AGENTS.md). Most of it goes with `cera-dev` and no password: `delete-event`, `discard-draft`, `delete-contact`,
`delete-group`, `delete-place`, and `remove-holidays` for one of Proton's holiday calendars. **A calendar** of the
account's own, or a subscription by address (`cera-dev calendars <account>` says each one's kind), asks Proton's
password scope (error 9101), which the app never unlocks (its Delete Calendar… opens Proton's page). For a lab account
alone, `cera-dev delete-calendar <account> <calendar id>` unlocks it once with the account's password and an
authenticator code made from its secret, both read from `.env.local` (the main checkout's, found from the folders up
from where it runs, or named by `CERA_LAB_ENV`; never printed, and refused with `CERA_LOG` set), removes the calendar
as Proton's web calendar does and gives the scope back. It refuses any account whose user is not a lab account's.
Check with `cera-dev calendars` that it is gone. One unlock per calendar, and if Proton answers with a CAPTCHA or a rate
limit, stop: never try again in a loop.

## cera-dev on the VM, on the app's own stores

Some checks need the app's own stores changed with no window for it yet (a contacts bond, recorded in the follower's
store, 2026-12-30). `CERA_DEV_APP=1 cera-dev ...` works on the app's folders (`cera-dev-build` for a debug build) and
its keyring, and refuses while the app runs: push a stripped `cera-dev` beside the app (`objcopy --strip-debug`, then
`inc file push --project "$P" <file> "$VM/opt/cera/cera-dev" --mode 0755` from a bash that sourced `common.sh`, with
`EREBUS_DIR` set when the main checkout's default does not find Erebus), stop the app, and run it in the session
(`run-in-session.sh sh -c 'CERA_DEV_APP=1 /opt/cera/cera-dev accounts'`, which needs the session's keyring). Mask the
addresses in what it prints (`sed -E "s/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+/<addr>/g"`). A bond for a check is joined with
`only "Cera test:"`, kept in the bond's record so the app's runner touches nothing else; Save Contacts In must name the
main account for the runner to run (the app's `settings.json`, `saveContactsIn`; put it back after).

## A meeting for a check (Meet)

Lab A in Cera on the VM, lab B on the workstation (W23P3, 2027-01-02; A alone in B's Personal room needs no B):
1. `tools/meet-try/target/debug/meet-try "John Smith" --stage api --link-file <file mode 600>` writes B's Personal room
   link (one fork for B; no waiting room); remove the file after. In a build of one's own a debug run needs
   `CERA_MEET_TEST_SOURCES=1` on the VM (`run-in-session.sh -d env CERA_MEET_TEST_SOURCES=1 /opt/cera/cera`): two test
   tones, two test patterns and a test screen stand for what the VM lacks.
2. Set `"meetLinks": "cera"` in `~tester/.local/share/cera-dev-build/settings.json` (app stopped), start the app.
3. `meet-try "John Smith" --stage media --seconds 110 --video clip.ivf --audio tone.ogg` (B joins and sends; the two
   files are made with the ffmpeg lines in its header), then open the link in Cera as a **`proton-meet://`** address (the
   launch takes that scheme only: `run-in-session.sh -d /opt/cera/cera "$(sed 's#^https://#proton-meet://#' <file>)"`),
   click Join Meeting (a first synthetic click may drop: look), and look. B's report at the end counts the frames it
   opened of A's microphone and camera. Leave, then Close, with the window's buttons.
4. `pkill -x cera` does not stop the app (it ignores SIGTERM): `deploy.sh` or `vm pkill -9 -x cera`.

## Evolution Data Server's calendars and books, for the system sync

`lab/gnome-vm/eds.sh` makes, changes and removes events and contacts in the session's EDS through libecal and libebook
(PyGObject, run in the session by `eds.py`; `eds.sh calendar SOURCE list|create|modify MOD|remove UID [RID [MOD]]`,
`eds.sh book SOURCE list|create|modify|remove`, `\r\n` in an argument is a line end, `@file:PATH` a VM file's text). EDS's
objects live only while the opener's connection does, so `busctl` one call at a time cannot drive a backend. Each call
takes about half a minute. `EREBUS_DIR` must be set when it runs from a worktree.

A CalDAV test calendar without anyone's account: `dnf -y install radicale` as root, run it as the user (`systemd-run
--user --unit=NAME python3 -m radicale --storage-filesystem-folder=... --auth-type=none`; `/usr/sbin/radicale` refuses
any user but its own; MKCOL the collection's parent before the calendar), and a source file in
`~/.config/evolution/sources/` with `[Calendar]` and `[WebDAV Backend]` pointing at it. Take it all away after: the
source file, the unit, the data and `dnf history undo` of the install. Objects a check makes are named as a test's and
removed from EDS; Cera's sync deletes their copies from the lab account only while the calendar has other events (an
emptied one never empties Proton), so the last ones are deleted at Proton with `cera-dev delete-event` or
`delete-contact`, and set the source's choice back to Off in Preferences, Sync.

## The Flatpak

The VMs carry no Flatpak; a check of the bundle (`linux/flatpak/build.sh`, or a build's `.flatpak`) brings it and
takes it all away after.

- **In:** `dnf -y install flatpak` as root, then **reboot the VM** and `session.sh` (the user manager adds Flatpak's
  exports to `XDG_DATA_DIRS` only as it starts, and without them the Shell sees neither the app nor its search
  provider). As tester: `flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo`,
  push the bundle (`inc file push`) and `flatpak install --user -y` it. Run it with
  `run-in-session.sh -d flatpak run dev.hviid.Cera`. Its files are in `~/.var/app/dev.hviid.Cera/` (the log
  `cache/cera/logs/cera.log`, the settings `data/cera/settings.json`); it signs in on its own (its keyring is its own),
  once, as "Signing in" says.
- **Stuck at "Opening…"** is the Secret portal not answering: unlock the keyring (session.sh's way) and restart the
  portal so it has the session's environment (`systemctl --user restart xdg-desktop-portal.service`), then start the
  app again. What worked on 2026-12-28: the keyring's own user units (`systemctl --user start
  gnome-keyring-daemon.socket gnome-keyring-daemon.service`) in place of session.sh's, unlocked, then the portal
  restarted.
- **Its search provider comes switched off** (Flatpak adds `DefaultDisabled`): `gsettings set
  org.gnome.desktop.search-providers enabled "['dev.hviid.Cera.desktop']"`. The Shell keeps one provider per
  `ObjectPath`, and the Dev build's has the same: move `/usr/local/share/gnome-shell/search-providers/dev.hviid.Cera.Dev.search-provider.ini`
  aside while checking, and back after. The Shell reads providers as it starts, and `session.sh`'s restart of it
  kills the Flatpak's window too: start the app after. A search typed before its core opened shows "No results"
  until the words change.
- **The first close's notice** shows only with no tray icon: set `showInTopBar` false in its settings first.
  Background Apps: `Main.panel.statusArea.quickSettings._backgroundApps.quickSettingsItems[0].menu.open()` through the
  Shell's `Eval`; the portal's own view is `org.freedesktop.background.Monitor`'s `BackgroundApps` property.
- **Out, leaving the VM as found:** `flatpak kill dev.hviid.Cera`, `flatpak uninstall --user -y --delete-data
  dev.hviid.Cera`, `flatpak uninstall -y --all` (user and system), `flatpak remote-delete` flathub, remove
  `~/.config/autostart/dev.hviid.Cera.desktop` (the portal's, which uninstalling leaves), `gsettings reset
  org.gnome.desktop.search-providers enabled`; then `dnf history undo` of the install, `rm -rf /var/lib/flatpak
  ~tester/.var ~tester/.local/share/flatpak ~tester/.cache/flatpak`, reboot the VM (or the user manager keeps
  Flatpak's `XDG_DATA_DIRS`), `session.sh`, and start the Dev build again if it ran before.

## Traps

- **A restore signs the VM out:** the fresh snapshot has an empty keyring and no stores, so after `up.sh` the app
  needs a new sign-in, and the VM's previous session stays at Proton (it ends after 60 days unused). Keep the VM
  signed in between checks: the everyday loop is `session.sh` (which starts a stopped VM), `deploy.sh` and a restart
  of the app; `up.sh` only for a clean check. A stopped VM keeps its disk and its sign-ins.
- **The VM's GPU has no 3D** (virtio-gpu without virgl): WebKit's GPU path paints message bodies blank there, as on
  some real machines. Cera draws bodies on the CPU by default; the log says so ("message bodies are drawn on the
  CPU"). CERA_WEBKIT_GPU=off is the same as unset. To force the GPU for a check, run the app with
  `run-in-session.sh -d env CERA_WEBKIT_GPU=on /opt/cera/cera` (`env` puts any variable before a command).
- **The first synthetic click can be dropped:** look before assuming it landed, and click again.
- **The keyring is unlocked by hand** in session.sh (no login unlocks it); its password is the VM's own throwaway.
  A daemon started again later begins locked (Cera then says "No user secret found"), so `run-in-session.sh -d`
  unlocks the login collection first whenever it reads as locked.
- **`input.sh` runs as root in the VM** and reaches the session itself: use `lab/gnome-vm/input.sh`, not
  `run-in-session.sh /opt/exp/input.sh`.
- **The app is single-instance:** a second start activates the first. `deploy.sh` stops the running one first.
- **An app icon in the system theme shadows the program's own:** the window, About and Preferences find a look by
  its name, and the icon theme (`/usr/local/share/icons/hicolor`) is searched before Cera's cache folder. Never put a
  `dev.hviid.Cera.Dev*.svg` there by hand (on 2026-12-28 two such copies of the old Calendar and Contacts icons showed
  red seals in the Dev build); `deploy.sh` puts in only the release's `dev.hviid.Cera.Calendar.svg` and
  `.Contacts.svg`. Check with `run-in-session.sh sh -c 'ls /usr/local/share/icons/hicolor/scalable/apps'`.
- **App Icon on the VM:** the Shell's dash shows a new look once Cera starts again, its app grid once the Shell does
  (`session.sh`); the entries Cera writes are `~tester/.local/share/applications/dev.hviid.Cera.Dev*.desktop`. In a
  combo's list, keys work better than the scroll (`input.sh repeat Down N 300`, then `key Return`). Put the look back
  to the default after a check.
- **Adwaita has no inbox icon** (nor several other mail icons): a name it lacks shows a broken picture. Check with
  `run-in-session.sh find /usr/share/icons/Adwaita -name '*name*'`.
- **Never Sign Out of a lab account from a host that shares its session:** the VM's session is its own, so signing
  out there ends only it.
- **The first synthetic click on a toast's button can be dropped** (TT2, 2026-12-31: an Undo click did nothing). Check
  that the toast closed and the change went back, or use the key (Ctrl+Z) instead.
