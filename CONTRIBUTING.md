# Contributing

Thanks for your interest in Brim!

- **Bug reports:** open an issue with your Windows version, what you
  expected, what happened, and a screenshot if it's visual. Check
  `%APPDATA%\Brim\log.txt` first and include the relevant
  lines — the log contains operational facts only (no
  notification, clipboard, or note content, and no picked file
  paths), so it is safe to share.
- **Feature ideas:** open an issue first so we can talk about the
  idea before code is written.
- **Pull requests:** keep changes small and focused, and match the
  existing code style. Performance and low memory use are top
  priorities — please avoid heavy dependencies and background
  polling where an event exists.
- Brim is Windows-only; please test on a real Windows machine
  before submitting changes to Windows API code. A green Linux
  cross-build or preview screenshot is not proof Windows behavior
  works.

## Checks before pushing

```powershell
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

`cargo test` needs Windows: on Linux the crate does not compile
for the host target (winit has no supported platform with
eframe's feature set here), so from Linux use
`cargo check --target x86_64-pc-windows-gnu` (llvm-mingw on PATH)
and let CI run the tests. CI (`.github/workflows/build.yml`)
cross-compiles the release packages from Linux, gated by fmt,
`cargo audit`, a non-system-DLL import check, and an exe-size
budget; `windows-latest` jobs run `cargo test` natively and
smoke-run the built exe through all 12 pages. Publishing
requires build + clippy + audit + test + smoke to pass.
Clippy (`--all-targets -- -D warnings`, Windows target) is a
hard gate — please don't add new warnings.

## Where things live

- `src/win/` — Windows integration by responsibility (`window`,
  `media`, `notifications`, `devices`, `clipboard`, `camera`,
  `system`, `tray`, `shell`, `common`); keep the non-Windows
  stubs in `src/win/mod.rs` in sync with any new public
  function.
- `src/app.rs` + `src/app/` (`animation`, `peeks`, `pill`) — the
  notch state, spring animation, peek gating, pill drawing.
- `src/pages/` — one file per page (12 pages: music,
  notifications, devices, pen, timer, shortcuts, shelf,
  clipboard, notes, camera, capsule, settings). Pure logic belongs in
  testable helpers (see `src/state.rs`) with unit tests next
  to it. See `docs/ARCHITECTURE.md`.

## Ground rules learned the hard way

- **No DWM backdrop blur.** Glass/Acrylic are tinted palettes on
  purpose: Mica/Acrylic paints over the whole transparent
  click-through window, not just the pill. Do not reintroduce it
  without a window-architecture change.
- **Logging is privacy-bound.** Log operational facts and error
  codes only — never notification, clipboard, or note content,
  and never paths the user picked.
- **No network calls.** Brim makes none — no accounts, no
  analytics, no telemetry. Any future network feature needs an
  explicit opt-in, a README Privacy update, and untrusted-input
  handling (size caps, strict parsing).
- **Clipboard opt-out is absolute.** Content marked
  do-not-store (`ExcludeClipboardContentFromMonitorProcessing`,
  `CanIncludeInClipboardHistory` = 0, "Clipboard Viewer
  Ignore") must never be captured, stored, or tombstoned, and
  captured history must honour the retention setting (default
  7 days). Deleted items leave hash-only tombstones.
- **Camera/mic minimalism.** The camera runs only while the
  Camera page is open; preview and photos are video-only. The
  microphone may be opened only while recording video.
- **Release artifacts are verified, not trusted.** Both exes must
  import only system DLLs; CI checks this because a stray
  `libunwind.dll` import once shipped in a release.
