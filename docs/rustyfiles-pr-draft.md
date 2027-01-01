# RustyFiles add-on PR draft — Brim

> Draft only. Replace every `<PLACEHOLDER>` before opening the PR.
> Append the entry from `docs/rustyfiles-addon-entry.json` (with real
> sha256/size filled in) to the `addons` array in `addons.json`.
> Nothing else in the list should be touched.

## PR title

Brim joins the add-on list

## PR body

Hi Özer — following up on #8727, here is Brim for the add-on list.

Brim is a resident Dynamic Island-style notch for Windows, written in
Rust: music controls, notifications, a full-screen pen + magnifier for
teaching, clipboard history, notes with reminders, camera, a file
shelf, and Capsule (capture/restore a desktop workspace). I use
rustyfiles as my full Windows shell and built Brim to sit alongside it.

### Release chain

- Source: https://github.com/MohamedFetohRagab/Brim
- Licence: MIT — https://github.com/MohamedFetohRagab/Brim/blob/v1.0.2/LICENSE
- Tag: `v1.0.2` — <PLACEHOLDER: tag URL>
- Public CI run that built and published the release:
  <PLACEHOLDER: Actions run URL> (build, clippy, audit, Windows tests
  and a real-Windows smoke cycle all green; the release assets were
  attached by `github-actions[bot]`, nothing hand-uploaded)
- Release: <PLACEHOLDER: release URL>
- Package: `brim-1.0.2-x64.zip`, containing `brim.exe` at the ZIP root
  (plus README beside it)
  - size: <PLACEHOLDER: exact byte count of the released ZIP>
  - sha256: <PLACEHOLDER: 64 hex digits, computed on the released ZIP>
- x64 only for now; no ARM64 build yet.
- Brim also remains a standalone Windows download
  (`brim-windows.zip`, with `brim.exe` + `brim-setup.exe`) on the
  same release; the add-on package above is an additional channel,
  not a replacement.
- Screenshots: the catalogue field is optional, so the entry omits
  `screenshots` for now rather than pointing at stale pictures.
  The author will upload fresh screenshots and add their HTTPS URLs
  to the entry before the PR is opened if pictures are wanted for
  the listing.

### Network use

Nothing leaves the machine. No accounts, analytics, telemetry,
downloads, or internet requests, and Brim never updates itself
(updates are left to rustyfiles).

The only socket Brim ever opens is opt-in and localhost-only: if the
user enables Chrome integration in the Capsule page (off by default,
with an explanation shown before enabling), Brim talks to Chrome's
local DevTools endpoint on 127.0.0.1 — only if Chrome already exposes
it — to read tab titles/URLs for a capsule and to reopen tabs on
restore. It never reads cookies or passwords, never launches Chrome
with debugging flags, and never kills or restarts Chrome.

Locally, Brim reads Windows media sessions, notifications, clipboard
(password-manager opt-out copies are never recorded) and camera
(preview/photo only while the Camera page is open; microphone only
while recording) solely to display them in the notch.

### Changes outside its folder, and cleanup

- Settings and data (notes, clipboard history, shelf, capsules) live
  in `%APPDATA%\Brim`, outside the installation/version folders, and
  remain after removal. This is stated in the entry.
- Start with Windows is off by default; the sign-in (Run) entry is
  only created if the user turns it on in Brim Settings.
- Brim does not create its own Start Menu shortcut when run as an
  add-on (only the separate standalone installer does).
- The entry declares `"uninstall": "--uninstall"`. Remove runs it
  before anything else: it removes the sign-in entry, removes the
  Brim Start Menu shortcut if present, and stops a running copy.
  It is idempotent, exits promptly, and leaves user data alone.
- No administrator rights are requested.

### Appearance (look.json)

Brim follows the live appearance file by default: it reads
`RUSTYFILES_LOOK` (falling back to `look.json` two directories above
the executable for a direct start), re-checks the modification time
every 2 seconds, keeps the last good snapshot on a parse failure, and
applies the resolved theme (light/dark/black) and accent live to the
open notch. `--theme`/`--lang` launch arguments are accepted and
unknown arguments are ignored; a direct shortcut launch with no
arguments works, falling back to Brim's own style when no look file is
available. The user can override this in Brim Settings > Appearance
("Follow RustyFiles appearance", on by default).

Honest limit: Brim currently follows theme + accent only. It does not
yet apply the full `colors` palette, font, text size, or material/
glass values from look.json — the notch is a custom-shaped overlay
with its own surface. Happy to extend this if you want more of the
palette honoured before listing.

### Behaviour notes

- Resident program, single instance (per-user named mutex): pressing
  Open again while Brim is running starts a second copy that exits
  immediately; the running notch stays where it is. Cleanup
  (`--uninstall`) is handled before the single-instance check.
- Disabled pages stop their background polling; the camera is only
  accessed while its page is open and expanded.

### Tested / not tested

Tested on Windows <PLACEHOLDER: Windows version/build>:

- [ ] Install from the add-on store (or local manifest): package
      downloads, hash verifies, `brim.exe` extracted under
      `<root>\brim\1.0.2\`
- [ ] Open, then Open again while running (single instance)
- [ ] Direct launch with no arguments
- [ ] Live look change: switch rustyfiles theme/accent while Brim is
      open and watch the notch follow
- [ ] Remove with the program running: sign-in entry and shortcut
      gone, process stopped, `%APPDATA%\Brim` data retained
- [ ] Remove again after a clean install (idempotent)
- [ ] Catalogue tests: `.\scripts\cargo-guard.cmd test -p rf-app --lib addons`
      with this entry in the list — <PLACEHOLDER: result>
- [ ] CI smoke cycle on windows-latest screenshots every page
      (13 pages) — <PLACEHOLDER: run link>

Not tested / known limits:

- <PLACEHOLDER: anything not covered above, e.g. ARM64 (no build),
  update-from-previous-listed-version (first listing, nothing to
  upgrade from), leak check measurements / idle CPU-GPU numbers>
- Capsule Chrome tab capture only works when Chrome already exposes
  its DevTools endpoint; otherwise the capsule stores the window only
  and says so.

### Checklist (from docs/addons.md)

- [ ] Source tag, public CI run, release and licence linked above;
      downloaded assets checked against the entry
- [ ] `cargo-guard test -p rf-app --lib addons` run with the proposed
      entry in the repository list
- [ ] Install, Open twice, direct launch, live look change, update
      and Remove with the program running tried; Remove checked again
      after a clean install; Windows version, measurements, pictures
      and anything untested stated above
- [ ] Network use, external changes, cleanup and what stays stated
      above; appearance handling and fallback described above

Thanks for rustyfiles either way — questions welcome here or on the
issue (#8727).

— Mohamed Fetoh
