# Brim architecture

How Brim is put together, for contributors. User-facing
behaviour and privacy guarantees live in the README; this
document is about the code.

## Shape of the app

Brim is a single Rust binary (`brim.exe`, ~5 MB) built on
egui/eframe (glow, no webview), plus a small installer binary
(`brim-setup.exe`) that embeds the app exe. It is Windows-only
at runtime; non-Windows builds compile against inert stubs so
`cargo check` works on Linux, but the unit tests only run on
Windows (winit has no supported Linux platform with this
feature set).

The notch is one fixed, transparent, layered, click-through
window at the top-center of the primary monitor. The pill and
expanded panel are painted inside it; the window region is
clipped to the pill so clicks outside pass through. This is
why there is no real DWM backdrop blur (Mica/Acrylic): DWM
would paint over the whole window rectangle, not just the
pill. The three styles (Dark, Tinted, Light) are palettes in
`src/theme.rs`, not OS materials. Do not reintroduce DWM blur
without a window-architecture change.

There are 12 pages: Music, Notifications, Devices, Pen,
Timer, Apps (shortcuts), Shelf, Clipboard, Notes,
Camera, Capsule, and Settings. Every page except Settings can be
disabled in Settings, and a disabled page is fully off — its
peeks, reminders, and workers stop too.

## Modules

- `src/main.rs` — entry point, eframe setup, single-instance.
- `src/app.rs` + `src/app/` — the notch state machine:
  expand/collapse spring (`animation`), peek/HUD types and
  gating (`peeks`), pill outline/shoulder drawing (`pill`),
  page routing and the bottom nav.
- `src/pages/` — one file per page. Pages are UI functions
  over state owned by the app; pure decisions belong in
  `src/state.rs` with unit tests, not in page code.
- `src/state.rs` — shared state types and pure, tested logic
  (clipboard merge/retention/opt-out/tombstones, notes
  sorting/reminders, timer, shelf, camera state, …).
- `src/config.rs` — settings (`brim.json`) and the local
  JSON stores (clipboard history/pins/tombstones, notes,
  shelf index, shortcuts). Saves are atomic (temp file +
  rename); a corrupt config is preserved as `.bad`, not
  silently reset.
- `src/theme.rs` — design tokens (spacing/radius/type/icon
  scales), the three style palettes, and shared components
  (buttons, toggles, cards, focus rings). New UI should use
  these instead of hand-rolled literals.
- `src/win/` — all Windows integration, split by
  responsibility: `window` (click-through, DPI, region),
  `media` (GSMTC media sessions), `notifications` (WinRT
  listener + Action Center sync), `devices` (Bluetooth),
  `clipboard` (capture worker, Win+V history merge),
  `camera` (MediaCapture preview/photo/record), `system`
  (HUD peek polling: volume, brightness, locks, battery),
  `tray`, `shell` (launching, installed-apps scan, pickers),
  `common` (shared helpers). `src/win/mod.rs` holds inert
  non-Windows stubs with the same signatures — keep them in
  sync with any new public function.
- `src/pen_overlay.rs`, `src/magnifier_overlay.rs` —
  full-screen transparent overlays for drawing/magnifying.
- `src/arabic.rs` (reshaping/bidi for egui), `src/fonts.rs`,
  `src/icons.rs` + `src/icon_masks.rs` (Lucide masks, ISC),
  `src/idle_gif.rs`, `src/log.rs` (privacy-bound file logger),
  `src/addon.rs` (RustyFiles add-on appearance file).
- `src/bin/tiny-notch-setup.rs` — built as `brim-setup.exe`:
  installer/uninstaller wizard; embeds `brim.exe` via the
  `BRIM_EXE` env var at build time.

## Threading

The UI thread owns egui and app state. Slow or blocking
Windows work runs on worker threads that report back over
channels: media sessions, notifications, Bluetooth, the
clipboard capture worker, the camera worker, the
installed-apps scan, and the HUD poller. Workers must never
block the UI thread, and the UI must never block on a worker.
Repaints are on demand (animation/hover), not a constant
render loop — performance and low memory are the top
priorities.

## Local data

Everything persists under `%APPDATA%\Brim` (camera saves go
to `Pictures\Brim` by default): settings, clipboard history
(retention-limited, default 7 days; do-not-store content is
never captured; deletions leave hash-only tombstones),
notes/reminders, shelf copies (≤10 MB per file), pins,
shortcuts, and `log.txt` (operational facts only — never
notification/clipboard/note content or picked paths). There
are no network calls, accounts, analytics, or telemetry.
See README "Privacy" and `SECURITY.md`.

## Build, CI, release

- Local: `cargo build --release` on Windows, or cross-build
  from Linux with the `x86_64-pc-windows-gnu` target and
  llvm-mingw on PATH (see README "Building from source").
  `build.rs` embeds the exe icon/version info via `windres`
  when available.
- CI (`.github/workflows/build.yml`): cross-compiles the
  release packages from Linux with a checksum-verified
  llvm-mingw, gated by `cargo fmt --check`, `cargo audit`,
  a non-system-DLL import check on both exes, and a size
  budget on `brim.exe`. A `windows-latest` job runs
  `cargo test` natively; another smoke-runs the built exe
  through all 12 pages (`BRIM_SMOKE=1`), screenshots each,
  and asserts exit code 0 and non-blank shots. A clippy job
  (`--all-targets -- -D warnings`, Windows target) is
  currently non-blocking until the remaining lints are
  fixed. Actions are pinned by commit SHA; only the publish
  job has `contents: write`.
- Release: pushing a `v*` tag (or manual dispatch) publishes
  `brim-windows.zip` (installer + portable + README), the
  RustyFiles add-on zip `brim-<version>-x64.zip`, and
  `SHA256SUMS` — only after build, audit, test, and smoke
  all pass. The exe is not code-signed; SmartScreen may warn
  on first run.

## Invariants worth not breaking

- No network calls; no telemetry. Ever, without explicit
  opt-in and a privacy-doc update.
- Clipboard do-not-store opt-out is absolute; retention and
  hash-only tombstones stay.
- Camera only while its page is open; microphone only while
  recording video.
- Disabled pages vanish entirely, including their peeks.
- Logging is privacy-bound (operational facts only).
- Both exes import only system DLLs (CI checks this; a stray
  `libunwind.dll` once shipped).
- A Linux cross-build or preview screenshot is not proof
  Windows behaviour works — test on real Windows.
