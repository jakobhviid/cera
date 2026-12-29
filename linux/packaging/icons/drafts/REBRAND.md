# Package: the new icon

The maintainer approved a new icon for Cera on 2026-12-29, replacing the wax tablets and envelopes. This is the
package for building it. The name stays Cera. The drafts are `rebrand.py` beside this file; the sheets the maintainer
saw are `review/cera/icon-rebrand-concepts.png`, `icon-rebrand-round2.png` and `icon-rebrand-round3.png` (round 3 is
the approved one).

## Why

The maintainer found the current icon old and dated: a picture (wood grain, a cord, glossy wax, a copperplate C),
not a mark, and a red dot on a brown rectangle at 16 pixels.

## What was approved

- **One dot of wax in three roles.** On Mail it is the seal at the flap's point; on Calendar it is today among the
  days; on Contacts it is the person's head. The dot is the identity.
- **No letter in the seal.** Earlier drawings of a C read as the copyright sign (the maintainer, 2026-12-29). Nothing
  is pressed into the dot.
- **Flat and geometric:** soft gradients and one soft shadow under what lies on the ground, no texture.
- **Two frames, one drawing.** On the Mac all three stand in Apple's rounded square, as Vox Nubis's icon is framed.
  On GNOME each is its own object with a lower edge: a landscape letter, a page, a portrait card.
- **On Linux the Mac's frame is a choice too** (the maintainer, 2026-12-29): under App Icon a person may take the
  rounded square instead of GNOME's objects, in every ground and wax, as Rounded Tablet was offered. Linux has that
  freedom; the Mac is held to its rounded square by Apple's design, so GNOME's objects are not offered there.
- **Three grounds:** Ivory, the default on both platforms and the only one used for branding (the README, About,
  packages, releases); Ink (near black) and Red as choices under App Icon. Ivory and Ink carry a red seal, Red an
  ivory one.
- **The nod to Proton:** a violet seal (`#6d4aff`) on Ivory and on Ink, a choice as Seal Wax is today. Never a violet
  ground: a violet envelope is Proton Mail's shape (PRINCIPLES.md, 9).
- **Contacts' body is a tone of the ground** (sand on Ivory, grey-violet on Ink), so the dot stays the only wax.
  **The other body, the whole person in wax, is kept** (`icon(..., body="wax")`, written as `*-contacts-wax.svg`): the
  maintainer asked for both to be saved; it is not offered in settings unless the maintainer says so.

`rebrand.py OUT_DIR` writes every one of these as SVG (`<ground>-<wax>-<mac|gnome>-<mail|calendar|contacts>.svg`) and
the sheet. Its colours and geometry are what was approved; refine edges and pixel fit at 16, 24, 32 and 48, do not
redesign.

## What to build

1. **`linux/packaging/icons/draw.py`:** the new drawings replace the nine designs. Looks become a ground (Ivory, Ink,
   Red) and a wax (red, violet; Red has its ivory seal only), each for Mail, Calendar and Contacts, in GNOME's frame
   and the Mac's. The Dev build keeps its blue seal on the same drawings. `--sheet` keeps working.
2. **App Icon in Preferences, Appearance** (`preferences/appearance.rs`, `cera_core::app_icon`,
   `cera_linux::app_icon`, `icons.rs`, `preferences.rs`, `settings_rows.rs`, `dock.rs`): the new looks in place of
   the old, Ivory in GNOME's frame the default in both styles, and the frame a choice on Linux (GNOME's objects or
   the Mac's rounded square). A stored look that no longer exists falls back to the default (there
   are no real users yet, so no migration beyond that).
3. **The colour tray icons** (`dev.hviid.Cera-tray*.svg`): redrawn from the new Mail drawing.
4. **Whatever takes its colours from the icon:** the sign-in page's palette (DESIGN.md, around "A letter sealed with
   wax, on a writing desk": ivory, honey wood, wax red) loses the wood; propose its new tones from Ivory's and show
   the maintainer.
5. **The docs with the change:** DESIGN.md, "The icon" (rewritten to the current state, the decisions dated
   2026-12-29), ROADMAP.md, "Priority: the app icon" (the Mac's part now reads: the Mac's frame of these drawings),
   ARCHITECTURE.md where it names the looks, docs/parity.md's rows, the README if it shows the icon.
6. **Packaging:** the hicolor icons in the tarball, the Flatpak manifest and the cask template follow the new files'
   names.
7. **Seen on the VMs:** the dash, the app grid, About, the sign-in page and Preferences on GNOME, and the panel on
   KDE Plasma, with screenshots for the maintainer in `review/cera/`.

8. **The top bar icon** (approved by the maintainer, 2026-12-29: "yours was better than what exists now, so
   approved"): candidate 1 of the round 3 sheet, `sym("flap", ...)` in `rebrand.py`, a solid letter with the flap cut
   as one line, and the desktop's red dot at its upper right for new mail (the letter cut away round the dot).
   `dev.hviid.Cera-symbolic.svg` and its states are redrawn from it in `draw.py`: unread as above; sign in again and
   offline keep today's marks (the amber disc with the exclamation mark; the whole icon faded) on the new letter. The
   Mac's menu bar template images follow from it with the Mac app. DESIGN.md, "The icon" and "The tray and the menu
   bar item", say so. Seen in the real top bar on the GNOME VM and on Plasma's panel, light and dark, with and without
   the dot, screenshots in `review/cera/`. The colour tray icons are as item 3 says.

Flatpak impact: none beyond the files' names; App Icon stays hidden in the Flatpak, which shows Ivory.

## Decided since

- **Dark mode keeps Ivory as the default** (the maintainer, 2026-12-29: "on dark mode, we still use the ivory version
  there as default, the user can change it as wanted"), on Linux and on the Mac: no day and night drawing by default;
  Ink is a choice under App Icon.
- **Released as 2.0.0** with the fixes of the same days, as the rebrand is a new identity (the maintainer,
  2026-12-29).
