# PRINCIPLES

The invariants Cera upholds. A change that would break one is discussed with the maintainer first, and
ARCHITECTURE.md is updated with the reason. Most come from Verso and Vox Nubis, where they were earned; they are
marked so.

1. **Never lose what the person wrote.** A draft survives a lost connection, a closed window and a crash. A message
   is either confirmed sent by Proton or shown as not sent, with a way to send it again. The same holds for an event
   or a contact being saved (from Vox Nubis).

2. **Honest state.** What the app shows is what Proton said. An outcome that cannot be confirmed is shown as
   uncertain and checked, never replayed blindly (from Verso).

3. **Never hang the desktop.** Nothing waits on the network without a deadline, and the interface never waits on the
   network at all: it shows what it has and says what it is waiting for (from Verso).

4. **Proton is the source of truth.** Cera works as Proton's web app does: online first, a view with a cache, not a
   second store. The cache never decides anything Proton would (from Vox Nubis).

5. **Keys and plaintext stay on the device.** Mail, events and contacts are decrypted on the device and nowhere
   else. The password is never stored; what keeps a person signed in lives in the platform's keyring, never in a
   file. Remote content in a message is blocked until the person allows it.

6. **The shared logic lives in Rust.** Anything that is not specific to one platform (the API, the crypto, the
   cleaning of HTML mail, recurrence and time zones, the calendar's layout arithmetic, what deserves a notification)
   lives in the core, once. The platforms draw and integrate; they do not decide.

7. **Native on every platform** (from Verso). Each edition looks, reads and behaves like a first-party app of its
   platform, and integrates through the platform's own mechanisms: on GNOME the HIG, libadwaita, the keyring, the
   portals and notifications; on the Mac Apple's guidelines, the Keychain and the system's own frameworks. Platform
   conventions win over consistency between editions. No cross-platform UI toolkit, no web view for the interface
   (a message's own HTML is shown in the platform's web view, locked down), no custom theming.
   **Native components first, for the interface** (the maintainer, 2027-01-02, D-0149): on the Mac, the interface's
   components (controls, lists, menus, toolbars, sheets, popovers, token fields, text editing) are macOS's own
   wherever macOS has one that does or nearly does the job, and Cera builds its own only where none does (the
   calendar's grid); the core still decides what they show, through their delegates, never by moving logic into
   Swift. The Mac app's own components are found and replaced in the design pass (D-0148). On GNOME the same
   preference holds for new work only: nothing existing is reworked because of it ("i dont want gnome rebuilt because
   of this"), and a GNOME control changes only for a reason of its own. The backend is not touched by this rule.

8. **Measure, don't guess** (from Verso). Behaviour that depends on Proton, GNOME or macOS is verified before a design
   rests on it. Unverified claims are marked as such.

9. **Proton comes first.** This is a client for Proton, not a brand of its own over it. It never pretends to be
   official: the non-affiliation notice is always shown.

10. **Credit where credit is due** (from Verso). The README's credits and CREDITS.md stay true.

11. **No platform left behind** (from Verso). A feature added to one app is built for the other in the same piece of
    work, or gets a line in ROADMAP.md saying why not yet.

12. **Kind to the battery** (from Vox Nubis). Cera runs all day on laptops. Few, coalesced timers, nothing done for a
    window nobody sees, background work at low priority, never at the cost of a feature.

13. **Gentle with Proton.** Cera's traffic looks like the person using Proton's own web app: no more requests than
    that app would make, and it backs off when Proton asks it to. Proton can block an unofficial client at any time;
    Cera gives it no reason to.

14. **Proton's data, and the platform's only where its own app shows it.** Cera is a client for Proton. Data that is
    not Proton's (this computer's reminders, say) is shown only where the platform's own app of that kind shows it, as
    that app shows it and within what its store keeps, adding no field of its own; only once the person turns it on,
    and named by where it lives, never as if it were Proton's. Cera Calendar on the Mac shows Reminders because Apple's
    Calendar does; on GNOME, whose Calendar shows no tasks, it shows none (the maintainer, 2027-01-02, D-0110 and
    D-0130).
