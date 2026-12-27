---
name: lab-desktop-vm
description: Use to run and look at Cera's GNOME app on a real desktop (its windows, signing in through Proton's page, the keyring) or to take screenshots. One Fedora 44 VM with a headless GNOME 50 session on the Erebus Incus host (lab/gnome-vm/), adapted from Vox Nubis's skill of the same name; covers bringing it up, putting a build in, signing the lab accounts in, driving the window and looking at it.
---

# Cera's GNOME VM

Erebus is the maintainer's Incus host. Read `../erebus/AGENTS.md` and its `docs/traps.md` before the first call, use
its `bin/incus` wrapper only (the scripts do), and check access with
`../erebus/bin/incus info </dev/null | grep auth:` (it prints `auth: trusted`). The scripts are bash: never source
`lib/erebus.sh` from zsh.

What you get: `ind-cera-gnome-1` in project `lab`, Fedora 44 with GNOME Shell 50, the portals (Nautilus for the file
chooser, which xdg-desktop-portal-gnome hands to it), GNOME Keyring, GTK 4,
libadwaita, WebKitGTK 6 and libspelling (the composer's spelling), the user `tester` with linger. 2 vCPU and 4 GiB: Erebus is shared (Vox Nubis's VMs hold
most of its memory), so keep to this one VM and stop it when a long break comes (`incus stop`).

## The loop

**Take the VM's lock first, as its own command**, and go on only if it prints TAKEN: one agent on the VM at a time.
Every script below refuses to run unless `CERA_VM_HOLDER` names the holder, so export it once taken. From a worktree,
run the main checkout's scripts with your own build (`deploy.sh <your target>/debug/cera`) until your branch has
`lock.sh`. Release it, and stop the VM, when done; never break another's lock.

```sh
lab/gnome-vm/lock.sh take cera-<task>     # TAKEN, or BUSY and the holder: then do other work and try later
export CERA_VM_HOLDER=cera-<task>
lab/gnome-vm/up.sh                 # restore the fresh snapshot (seconds), or build it (about 90 s) the first time
lab/gnome-vm/session.sh            # the headless shell, the portals, the keyring unlocked
toolbox run -c cera cargo build -p cera     # with the linker environment (AGENTS.md)
lab/gnome-vm/deploy.sh             # the build, stripped, at /opt/cera/cera
lab/gnome-vm/run-in-session.sh -d /opt/cera/cera
lab/gnome-vm/shot.sh ~/scratch/cera-vm/shot.png      # then look at it with the Read tool
lab/gnome-vm/input.sh click 640 571                  # synthetic input (exp/input.sh: click, type, key, combo, scroll)
lab/gnome-vm/down.sh               # deletes the VM, when it is stale
lab/gnome-vm/lock.sh release cera-<task>  # when done, after stopping the VM
```

Look after each action, again about 40 s later (the event loop's interval), then do the reverse action so the lab
accounts end as they began.

**Watch the requests while the app runs** (AGENTS.md, "Never more requests than the person's own use"): Cera's log
says once a minute how many requests each account sent to Proton, by kind ("requests sent to Proton in the last
minute"). Follow it during every check; if a count climbs with nothing being done, or one kind repeats far more than
the action needs, stop the app at once and report it. Put the counts you saw in the check's results.

## Signing in

There is no browser in the VM: up.sh makes a handler that writes every address the session opens to
`~tester/opened-uris`. Click Sign In…, read the address
(`run-in-session.sh sh -c 'tail -1 ~/opened-uris'`), and open it in the Paseo browser, where the lab accounts have
web sessions: choose the account, Confirm. No password or CAPTCHA comes up. The window then shows the account.

## Traps

- **A restore signs the VM out:** the fresh snapshot has an empty keyring and no stores, so after `up.sh` the app
  needs a new sign-in, and the VM's previous session stays at Proton (it ends after 60 days unused). Keep the VM
  signed in between checks: the everyday loop is `session.sh` (if the shell is not up), `deploy.sh` and a restart of
  the app; `up.sh` only for a clean check. Between rounds the VM is stopped (`../erebus/bin/incus stop --project lab
  ind-cera-gnome-1`) and started again with `incus start` and `session.sh`, which keep its disk and its sign-ins.
- **The VM's GPU has no 3D** (virtio-gpu without virgl): WebKit's GPU path paints message bodies blank there, as on
  some real machines. Cera draws bodies on the CPU by default; the log says so ("message bodies are drawn on the
  CPU"). CERA_WEBKIT_GPU=off is the same as unset. To force the GPU for a check, run the app with
  `run-in-session.sh -d env CERA_WEBKIT_GPU=on /opt/cera/cera` (`env` puts any variable before a command).
- **The first synthetic click can be dropped:** look before assuming it landed, and click again.
- **The keyring is unlocked by hand** in session.sh (no login unlocks it); its password is the VM's own throwaway.
- **`input.sh` runs as root in the VM** and reaches the session itself: use `lab/gnome-vm/input.sh`, not
  `run-in-session.sh /opt/exp/input.sh`.
- **The app is single-instance:** a second start activates the first. `deploy.sh` stops the running one first.
- **Adwaita has no inbox icon** (nor several other mail icons): a name it lacks shows a broken picture. Check with
  `run-in-session.sh find /usr/share/icons/Adwaita -name '*name*'`.
- **Never Sign Out of a lab account from a host that shares its session:** the VM's session is its own, so signing
  out there ends only it.
