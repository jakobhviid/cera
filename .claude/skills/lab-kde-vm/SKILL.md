---
name: lab-kde-vm
description: Use to run and look at Cera's GNOME app on KDE Plasma (the same window, the tray icon in the panel's colours, notifications and their buttons on Plasma's server, the KRunner runner, the clock format, the icons Breeze lacks) or to take screenshots of it there. One Fedora Kinoite VM with a headless Plasma 6 session on the Erebus Incus host (lab/kde-vm/), adapted from Vox Nubis's skill of the same name, under the same lock as the GNOME VMs; covers bringing it up, putting a build in, signing the lab accounts in, driving Plasma and looking at it.
---

# Cera's KDE VM

Read AGENTS.md first, and the `lab-desktop-vm` skill: the lock, the timeout, the request watching, signing the lab
accounts in through the browser and what the loop looks like are the same here, and not repeated. This skill has what
differs on Plasma. Adapted from Vox Nubis's `lab/kde-vm/` and its skill (`../vox-nubis/.claude/skills/lab-kde-vm/`),
which has more on what only a Vox Nubis check needs (the Homebrew cask, the Flatpak, calls, the camera).

What you get: `ind-cera-kde-1` in project `lab` (4 vCPU, 6 GiB), Fedora Kinoite 45 as Fedora publishes it, copied from
Vox Nubis's kept base disk (`ind-vox-kde-base`, built by its `lab/kde-vm/build-image.sh`: the lab has one Kinoite, and
Cera makes none of its own), with `webkitgtk6.0`, `libspelling` and `openssl3-libs` layered on (what a Cera build links
that Kinoite lacks), Plasma 6 (KWin, plasmashell, its notification server and system tray, KRunner), Spectacle, the
portals with KDE's backend, KWallet as the Secret Service, the user `tester` (home `/var/home/tester`) with linger.

## The loop

**The lock is the GNOME VMs' lock**, taken for the KDE VM by name (a plain `take NAME` never gives it): one agent on it
at a time, as the others. Take it as its own command and go on only if it prints TAKEN.

```sh
export EREBUS_DIR=~/developer/Private/erebus        # from a worktree: common.sh's default is relative to the checkout
lab/gnome-vm/lock.sh take cera-<task> ind-cera-kde-1   # TAKEN by cera-<task> on ind-cera-kde-1, or BUSY
export CERA_VM_HOLDER=cera-<task>
lab/kde-vm/session.sh                      # starts the VM if it is stopped, then kwin + plasmashell, the portals
toolbox run -c cera cargo build -p cera    # with the linker environment (AGENTS.md)
lab/kde-vm/deploy.sh                       # the build, stripped, at /opt/cera/cera; the Dev desktop file, icons and KRunner runner
lab/kde-vm/run-in-session.sh -d /opt/cera/cera
lab/kde-vm/shot.sh ~/scratch/cera-vm/plasma.png     # then look at it with the Read tool
lab/gnome-vm/lock.sh release cera-<task>   # when done: the VM stays running and signed in
```

- `up.sh` (restore the `fresh` disk snapshot, or `--fresh` to copy the base again and set it up, about 2 minutes) signs
  the VM out and empties its wallet, as the GNOME VMs' does: the first time only, or for a clean check. `down.sh`
  deletes the VM and its disk (never the base).
- `session.sh [WxH]` (1440x900) starts `kwin_wayland --virtual` with plasmashell as the unit `plasma-headless` of
  tester's user manager, sets the environment a Plasma login gives (`XDG_CURRENT_DESKTOP=KDE`), starts
  `lab-session.target` and restarts the portals. Run it again to restart the session. It starts a stopped VM first (the
  reap timer powers a VM off after 2 free hours, from inside, as Incus' stop hangs on Kinoite).
- `deploy.sh` also runs `kbuildsycoca6`, so Plasma knows the Dev desktop file (name, icon) and the runner; KRunner reads
  the runner's file when it starts: `run-in-session.sh kquitapp6 krunner` after a change.

## Signing in, and the wallet

Sign in as on GNOME (`lab-desktop-vm`, "Signing in"): the Sign In… button writes the address to `~tester/opened-uris`
(`up.sh` made a handler for it), open it in the Paseo browser, choose the account, Confirm. **Both lab accounts are
signed in on `ind-cera-kde-1` since 2026-12-28; keep them (do not `up.sh`).** The second goes in through the main menu,
Add Account….

**KWallet asks to make a wallet the first time** Cera keeps its key (no login made one): its dialog opens behind the
app's window, which shows "Opening…" meanwhile. Click the unnamed task in the task manager (about 300,868), pick Blowfish
(511,421), Next, Finish, type `lab`, Tab, `lab`, and click OK (the "Passwords match" banner moves the button down: look
first). **After each `session.sh` the wallet is locked again:** Cera asks KWallet to unlock it as it starts, and the
"KDE Wallet Service" password dialog opens behind the window, which shows "Opening…" meanwhile: click the dialog's task
at the task manager's end (about 463,868), click into the field, type `lab`, Return. Cancelled, the window says "The
Keyring Is Locked" with Try Again. Whether the wallet is locked:
`run-in-session.sh busctl --user get-property org.freedesktop.secrets /org/freedesktop/secrets/collection/Default
org.freedesktop.Secret.Collection Locked`.

## Driving Plasma

- **Cera's log** is `~/.cache/cera-dev-build/logs/cera.log` in the VM: once a minute "requests sent to Proton in the last
  minute" per account; watch it as on GNOME and stop the app if a count climbs with nothing being done.
- **`input.py`** (`run-in-session.sh input.py ...`): click, right click, drag, wheel, `key Return`, `combo Control Alt 2`
  (a modifier list, then the key), `type text`. Its docstring lists them. **`act.py`**: the accessibility tree by app
  name (`act.py apps`, `act.py tree cera`).
- **The tray icon** is at the panel's right end (about 1201,868); a click opens its menu, `input.py mclick` is the
  middle click (Mail). A state you want to see on a
  dark panel: `run-in-session.sh plasma-apply-colorscheme BreezeDark` (BreezeLight back); the app follows at once.
- **KRunner:** `run-in-session.sh busctl --user call org.kde.krunner /App org.kde.krunner.App display`, then
  `input.py type jane`, Down, Return. What Cera answers, as KRunner would ask: `run-in-session.sh busctl --user call
  dev.hviid.Cera.Dev /dev/hviid/Cera/KRunner org.kde.krunner1 Match s "cera lab"`.
- **Notifications as they go over the bus:** `run-in-session.sh -d sh -c 'dbus-monitor
  "interface=org.freedesktop.Notifications" > /tmp/notify-monitor.txt'`, then read the file (`Notify`: app name, actions,
  `desktop-entry`, `urgency`). A new message makes one when it arrives in a notified place (a message from one lab
  account to the other lands in Spam the first time; a reply to an existing thread reaches the Inbox): send one with
  `cera-dev send`, wait the event loop's 30 s, and **delete what you made afterwards** (`cera-dev act <account>
  move:7 <id>`, then `delete:7`). The popup hides in a few seconds: open the history from the bell in the tray, where
  the buttons show (View, Archive, Mark as Read, Reply).
- **The clock:** Plasma's digital clock keeps its 12 or 24-hour choice in `~/.config/plasma-org.kde.plasma.desktop-appletsrc`
  (`use24hFormat`, 0: 12, 2: 24, in the clock applet's `[Configuration][Appearance]`); `run-in-session.sh kwriteconfig6
  --file plasma-org.kde.plasma.desktop-appletsrc --group Containments --group 2 --group Applets --group 23 --group
  Configuration --group Appearance --key use24hFormat 2` changes it as Plasma would, and a window opened afterwards
  (Ctrl+Alt+2) shows 24-hour times; `--delete` puts it back. The VM runs `en_US`, so the region's clock is 12-hour.
- **Plasma's own keys,** for a clash check: `~/.config/kglobalshortcutsrc` holds every global shortcut as the session
  registered it (`docs/shortcuts.md` lists what was checked against it).
- **Icons,** a name GTK cannot find under Breeze: in the session, `python3` with `Gtk.IconTheme.has_icon(name)`
  (Cera's own `cera-*` icons exist only while Cera runs).

## Traps

- **`incus stop` hangs on Kinoite** (SDDM and Plasma's power management keep the power button): the scripts power the
  guest off from inside (`systemctl poweroff`); do the same by hand.
- **`EREBUS_DIR` from a worktree:** export it (common.sh's default is right for the main checkout only).
- **Fedora 45 has OpenSSL 4:** Cera builds its own OpenSSL into SQLCipher, so no build needs the system's; the VM
  still carries `openssl3-libs` from before, harmless (a binary that says `libcrypto.so.3: cannot open shared object
  file` is a 0.1.0 beta, built before that).
- **Plasma keeps a tray icon it has drawn in memory:** after `deploy.sh` puts new drawings under an icon's same name
  (a redrawn icon), the panel goes on showing the old one, even from a newly started Cera. `session.sh` restarts
  plasmashell, and then the panel draws the new files (unlock the wallet again, as above).
- **Plasma's tray looks an icon name up with its last dash-parts cut** (`dev.hviid.Cera-unread-symbolic`, then
  `dev.hviid.Cera-unread`, then `dev.hviid.Cera`) in the theme before it reads the item's `IconThemePath`: with only
  the app icon installed, the tray shows the app icon. `deploy.sh` installs the symbolic icons into the theme as the
  tarball does; a check of the cache folder's icons alone (Dev builds elsewhere) needs the app icon absent.
- **The first message between the lab accounts goes to Spam** (Proton's filter), where no notification is made.
- **`run-in-session.sh -d` logs the whole command line:** never a secret in it.
- **KWallet gives an empty secret, and no error, for an item in a locked wallet.** A Cera from before 2026-12-29
  handed it to the SDK and would not start: "The length of the key is invalid" (the SDK's words for a key of the wrong
  length; the lab's wallet was only locked, nothing was lost). Cera now unlocks first and refuses an empty secret
  (ARCHITECTURE.md, "Signing in"). To see what the wallet answers without Cera, a Python `dbus` client in the session
  can `OpenSession("plain")`, `SearchItems({"application": "dev.hviid.Cera.Dev"})` and `GetSecret`, printing the
  secret's length only.
- **The seat needs a pointer that stays.** Each `input.py` call brings KWin's fake input device and takes it away when
  it ends, and the VM has no mouse, so the seat lost its pointer after every call; GTK 4 then crashed Cera (SIGSEGV in
  `gdk_seat_get_topmost_grab_surface`, a `GDK_SCROLL` from "Wayland Wheel Scrolling" with no seat) on a scroll it still
  held, often at a later click, and a click after a scroll was lost. `session.sh` starts `input.py hold` as the unit
  `lab-input-hold`, one device held for the session: if a GTK app crashes so, check that it is active
  (`run-in-session.sh systemctl --user is-active lab-input-hold`).
- **A crash's backtrace on the VM:** `coredumpctl list`, `coredumpctl dump PID -o /tmp/core.PID`, then as root
  `DEBUGINFOD_URLS=https://debuginfod.fedoraproject.org/ gdb -batch -iex "set debuginfod enabled on" -ex bt
  /var/opt/cera/cera /tmp/core.PID` (GTK's symbols come from Fedora's debuginfod; Cera's build is stripped).
- **`pkill -f <pattern>`** in a command line that holds the pattern kills its own shell: `pkill -x cera`.
- **Never Sign Out of a lab account.**
