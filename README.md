<p align="center">
  <img src="assets/icon/icon-128.png" width="96" alt="Brim icon">
</p>

<h1 align="center">Brim</h1>

<p align="center"><strong>Everything at the top edge.</strong></p>

<p align="center">
  A customizable Windows notch, built from scratch in Rust.<br>
  One small pill at the top of your screen for music, notifications,
  devices, drawing, files, shortcuts, a timer, clipboard history,
  quick notes, a camera, and more — 13 pages in all.
</p>

<p align="center">
  <strong>⬇️ <a href="https://github.com/MohamedFetohRagab/Brim/releases/latest/download/brim-windows.zip">Download Brim for Windows</a></strong>
</p>

The download is `brim-windows.zip`, containing
`brim-setup.exe` (installer) and `brim.exe` (portable).

## Screenshots

<!-- Real screenshots from Windows live in docs/screenshots/. -->

| Collapsed | Music | Notifications |
| --- | --- | --- |
| ![Collapsed](docs/screenshots/collapsed.png) | ![Music](docs/screenshots/music.png) | ![Notifications](docs/screenshots/notifications.png) |

| Shelf | Apps | Settings |
| --- | --- | --- |
| ![Shelf](docs/screenshots/shelf.png) | ![Apps](docs/screenshots/apps.png) | ![Settings](docs/screenshots/settings-styles.png) |

| Pen | Devices | |
| --- | --- | --- |
| ![Pen](docs/screenshots/pen.png) | ![Devices](docs/screenshots/devices.png) | |

## What it is

Brim sits flush with the top edge of the screen as a small
pill showing the clock (and a bell when you have unread
notifications). Hover it and it springs open into a panel of pages.
Move the mouse away and it collapses back. Right-click it to hide
it up into the top edge; touch the top-center edge to bring it
back. It runs in the background with only a system-tray icon —
no taskbar button, no Alt-Tab entry — and clicks outside the pill
pass straight through to whatever is underneath.

It is written in Rust with egui (no webview), with performance and
low memory use as the top priority.

## Features

- **Music** — controls whatever Windows is playing (Spotify,
  YouTube in any browser, any media app): album art that stays in
  sync with the current track, a seek bar you can click and drag,
  full-background beat bars while music plays, and clean
  Spotify/Apple-style transport buttons.
- **Notifications** — your real Windows notifications with app
  icons, a one-second peek when a new one arrives, click a card to
  open its app (WhatsApp opens WhatsApp), trash / Clear All synced
  two-way with the Windows Action Center, and an unread bell on
  the collapsed pill.
- **Devices** — connected Bluetooth devices with battery
  percentage where Windows reports it.
- **Pen** — draw directly on your screen with a transparent
  full-screen overlay: colors, thickness, a big eraser that starts
  at 100 px, right-drag to erase, a magnifier lens in the side
  column, Esc or middle-click to exit.
- **Shelf** — a safe for files: drag files in (up to 10 MB each,
  duplicates are refused), drag them back out to any folder or app.
- **Apps** — your own shortcut grid with each program's real
  icon: add programs from your installed-apps list (searchable,
  real icons there too), then launch them with one click.
- **Timer** — countdown timer, Pomodoro (25/5 and 50/10), and a
  stopwatch with laps; the collapsed pill shows the remaining time.
- **Water** — a gentle drink-water reminder with snooze.
- **Clipboard** — history of what you copy (text, images, files),
  merged with Windows' own Win+V history where Windows allows
  reading it: click an item to copy it back, pin favourites to
  the top, trash or Clear All to delete. Content that password
  managers mark do-not-store is never captured (see Privacy),
  and captured history expires after a retention window you
  choose (24 hours / 7 days / 30 days / forever; 7 days by
  default, pinned items exempt).
- **Notes** — quick notes with an in-page editor, pinning, and
  reminders (presets or an exact day/time from a calendar
  picker) that peek from the notch when due.
- **Camera** — live preview with photo and video capture,
  saved to `Pictures\Brim` by default (folder configurable in
  Settings). The camera runs only while this page is open, and
  the microphone is opened only while recording video — never
  for preview or photos (see Privacy).
- **Capsule** — save your current desktop environment (apps,
  window positions/sizes, documents where identifiable, and
  browser tabs) and restore it later with one click. Capture
  shows a preview you can trim before saving; restore modes
  are All, Missing only, Selected, and Clean (normal close,
  never forced). Chrome tabs are read locally via Chrome's
  debugging interface **only if you enable the integration
  and Chrome already exposes it** — no extension, no
  passwords/cookies, nothing leaves this PC. Without it,
  Chrome is captured partially (window only) and Brim says so.
- **HUD peeks** — volume, brightness, Caps/Num Lock, keyboard
  language, charger and low-battery, and microphone-in-use
  indicators slide down from the notch.
- **Styles** — three looks for the whole notch: Dark, Tinted,
  and Light, plus an accent-color picker and adjustable panel
  width/height. Every page except Settings can be shown or
  hidden and drag-reordered in Settings (Capsule is third
  by default; Settings always stays last), and a hidden page
  is fully off — its peeks and reminders stop too. Tinted
  is a warm translucent-looking
  palette, not real backdrop blur: Windows' DWM blur
  (Mica/Acrylic) paints over the whole transparent,
  click-through window rectangle instead of just the pill, so it
  cannot be used here without changing the window architecture.
- **Idle GIF** — upload your own GIF in Settings and it plays
  in the pill when you are idle, instead of the default mascot.
- **Settings** — everything above is configurable, and settings
  persist between runs.

## Install

Download Brim above, unzip it, run **brim-setup.exe**, and click **Install**.

- Installs to `%LOCALAPPDATA%\Programs\Brim` — no admin rights
- Start Menu shortcut, and an entry in Windows Settings > Apps
- Optional "Start with Windows"; launches after install
- Only one copy runs at a time; right-click the tray icon for
  Open Settings / Show-Hide / Quit

> The exe is not code-signed, so SmartScreen may warn on first run:
> **More info > Run anyway**.

Prefer portable? Just run **brim.exe** directly,
no install.

## Uninstall

Windows Settings > Apps > Brim > Uninstall, or run
`uninstall.exe` in the install folder. This removes the app, its
shortcut, settings, and registry entries.

## Usage

- **Hover** the pill to open it; move away to close.
- **Right-click** the pill to hide it into the top edge; touch the
  top-center edge of the screen to reveal it.
- **Switch pages** with the icon bar at the bottom of the panel.
- **Settings** (sliders icon) controls pages, styles, sizes,
  peek duration, auto-hide, and start-with-Windows.

Settings are stored in `%APPDATA%\Brim\brim.json`
(settings from earlier names are migrated automatically).

## Privacy

Brim is local-first: no accounts, no analytics, no telemetry,
and **no network calls at all**. Everything below stays on
your machine, under `%APPDATA%\Brim` unless noted.

- **Notifications, media, Bluetooth** — read from Windows on
  your machine to show the Notifications/Music/Devices pages
  and HUD peeks. Notification text is never written to disk
  or to the log.
- **Clipboard** — when the Clipboard page is enabled, Brim
  captures what you copy (text, images, file lists) into a
  local history, merged with Windows' Win+V history where
  Windows allows reading it. Content that other apps mark
  do-not-store — password managers set
  `ExcludeClipboardContentFromMonitorProcessing`,
  `CanIncludeInClipboardHistory` = 0, or the legacy
  "Clipboard Viewer Ignore" format — is **never captured,
  stored, or remembered**. Captured history expires after the
  retention window in Settings (24 hours / 7 days / 30 days /
  forever; **7 days by default**, pinned items exempt).
  Deleting an item leaves only a one-way hash tombstone so
  Windows' history cannot resurrect it — the deleted content
  itself is not kept. Turning the Clipboard page off stops
  capture. Clipboard content is never logged.
- **Camera and microphone** — the camera runs only while the
  Camera page is open, under Windows' normal camera
  permission. Preview and photos are **video-only: the
  microphone is not opened**. The microphone is opened only
  while you are recording video (and if it is denied, the
  recording falls back to video-only). Photos and recordings
  are saved to `Pictures\Brim` by default, or the folder you
  pick in Settings; nothing is uploaded anywhere.
- **Capsule** — capsules store references only (app paths,
  document paths, tab URLs/titles, window geometry) in
  `%APPDATA%\Brim\capsules.json`. No document contents,
  cookies, passwords or tokens. Tab URLs with credentials
  and internal browser pages are never stored.
- **Notes, shelf, settings** — notes and reminders, shelf file
  copies (up to 10 MB each), pins, and settings persist in
  `%APPDATA%\Brim` so they survive restarts. Uninstalling
  removes them.
- **Log** — `%APPDATA%\Brim\log.txt` records operational
  facts only (startup, config/worker/registry errors, panics)
  — never notification text, clipboard or note content, or
  file paths you picked.

See [SECURITY.md](SECURITY.md) for the security model and how
to report a vulnerability.

## Troubleshooting

Brim keeps a small log at `%APPDATA%\Brim\log.txt`
(rotated to `log.old.txt` past 256 KiB). It records operational
facts only — startup, config save/load failures, worker and
registry errors, panics — never notification text or file paths you picked. If something misbehaves,
check the log first and include the relevant lines in a bug
report.

## Performance

- Single small native binary (~5 MB), no webview, no runtime
- Repaints on demand instead of rendering constantly
- Event-driven where Windows allows it, with light polling only
  as a fallback

## Building from source

You need a Rust toolchain and, for the embedded exe icon,
`windres` (from llvm-mingw or MinGW). On Windows:

```powershell
cargo build --release
```

This produces `target\release\brim.exe`. To build the
installer with the app embedded in it, point `BRIM_EXE` at
the app exe first:

```powershell
$env:BRIM_EXE = "$PWD\target\release\brim.exe"
cargo build --release --bin brim-setup
```

Cross-building from Linux works too, with the
`x86_64-pc-windows-gnu` target and llvm-mingw on your PATH:

```bash
cargo build --release --target x86_64-pc-windows-gnu
BRIM_EXE=$PWD/target/x86_64-pc-windows-gnu/release/brim.exe \
  cargo build --release --target x86_64-pc-windows-gnu --bin brim-setup
```

If `windres` is not found the build still succeeds, just without
an embedded exe icon.

Every push also builds on GitHub Actions
(`.github/workflows/build.yml`). The release packages are
cross-compiled from Linux with a checksum-verified llvm-mingw
(mirroring the local verified build), gated by
`cargo fmt --check`, `cargo audit` (dependency advisories), a
check that neither exe imports a non-system DLL, and a size
budget on `brim.exe`. Actions are pinned by commit SHA.
Unit tests cannot run on Linux (winit has no supported
platform with this feature set), so a `windows-latest` job
runs `cargo test` natively, and another runs the built
`brim.exe` through every page (`BRIM_SMOKE=1`), screenshots
each one, and asserts the exit code is 0 and no shot is
blank. A clippy job runs `--all-targets -- -D warnings` on
the Windows target as a hard gate. Publishing a `v*` tag (or a
manual dispatch) requires the build, clippy, audit, test, and smoke
jobs to all pass, and the release includes `SHA256SUMS` for
both zips.

### Source layout

- `src/win/` — all Windows integration, split by responsibility:
  `window` (click-through, DPI), `media` (GSMTC sessions),
  `notifications`, `devices` (Bluetooth), `clipboard`,
  `camera`, `system` (HUD peeks poll), `tray`, `shell`
  (launch, installed apps, pickers), `common` (shared
  helpers). Non-Windows builds get inert stubs so
  `cargo check` works on Linux.
- `src/app.rs` + `src/app/` — the notch itself: `animation`
  (spring), `peeks` (peek/HUD types and gating), `pill`
  (outline/shoulder drawing).
- `src/pages/` — one file per page: music, notifications,
  devices, pen, timer, water, shortcuts (Apps), shelf,
  clipboard, notes, camera, capsule, settings (13 pages).
- `src/state.rs`, `src/config.rs`, `src/theme.rs` — shared
  state/pure logic, settings and local stores, the three
  styles/design tokens.
- `src/arabic.rs` (reshaping/bidi), `src/idle_gif.rs`,
  `src/log.rs` (file logger), `src/pen_overlay.rs`,
  `src/magnifier_overlay.rs`, `src/addon.rs` (RustyFiles
  add-on appearance), `src/icons.rs`/`src/icon_masks.rs`,
  `src/fonts.rs`, and `src/bin/tiny-notch-setup.rs` (built as
  `brim-setup`, the installer/uninstaller).

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how it
fits together, [docs/PLUGINS.md](docs/PLUGINS.md) for the
(not yet implemented) plugin proposal, and
[CONTRIBUTING.md](CONTRIBUTING.md) / [CHANGELOG.md](CHANGELOG.md).

## Credits

- Style and motion parameters inspired by
  [Notchi](https://github.com/NiAlCa/notchi) (MIT) — the notch
  look, spring animation feel, and page layout approach. No Notchi
  code or assets are used; everything here is an original
  implementation.
- Music page layout and Glass look inspired by
  [wyspa / Ripple Island](https://github.com/DrQwerciaks/wyspa)
  (MIT). No wyspa
  code or assets are used.
- Built with [egui/eframe](https://github.com/emilk/egui) and the
  official [windows](https://github.com/microsoft/windows-rs) crate.
- Some icons are [Lucide](https://github.com/lucide-icons/lucide)
  icons (ISC license), rasterized as alpha masks — see
  `assets/icons/README.md`.

## License

[MIT](LICENSE) © Mohamed Fetoh Ragab
