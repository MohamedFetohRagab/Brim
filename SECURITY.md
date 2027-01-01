# Security policy

## Reporting a vulnerability

Please report security issues privately through GitHub:
**Security → Report a vulnerability** on this repository
(private vulnerability reporting). If that is unavailable,
open an issue that describes the problem area without
including exploit details or anyone's personal data, and we
will follow up.

Please include your Windows version, the Brim version, what
you expected, and what happened. The log at
`%APPDATA%\Brim\log.txt` contains operational facts only (no
notification, clipboard, or note content, and no picked file
paths), so relevant lines are safe to share.

## Security model

Brim is a single-user desktop app with a deliberately small
attack surface:

- **No network calls.** No accounts, analytics, telemetry, or
  update checks. Nothing leaves the machine.
- **No admin rights.** It installs per-user to
  `%LOCALAPPDATA%\Programs\Brim` and runs as you.
- **Local data only**, under `%APPDATA%\Brim` (camera saves
  to `Pictures\Brim` by default): settings, clipboard
  history, notes, shelf copies, pins, shortcuts, and a
  privacy-bound log.
- **Clipboard:** content other apps mark do-not-store
  (password managers' opt-out formats:
  `ExcludeClipboardContentFromMonitorProcessing`,
  `CanIncludeInClipboardHistory` = 0, "Clipboard Viewer
  Ignore") is never captured, stored, or remembered.
  Captured history expires after the retention window in
  Settings (default 7 days; pinned items exempt), and
  deletions leave only one-way hash tombstones.
- **Camera/microphone:** the camera runs only while the
  Camera page is open, under Windows' normal permissions.
  Preview and photos are video-only — the microphone is
  opened only while recording video.
- **Not a sandbox boundary:** Brim does not protect against
  other software already running as your user, which can read
  `%APPDATA%\Brim` like any of your files. What Brim must not
  do is amplify exposure — e.g. by persisting secrets other
  apps marked do-not-store. Reports of that kind are exactly
  what we want.

## Release integrity

Releases are built by GitHub Actions from this repository
(`.github/workflows/build.yml`): actions pinned by commit
SHA, checksum-verified cross-compiler, `cargo audit` gate,
and publishing gated on build + tests + a real-Windows smoke
run. Each release includes `SHA256SUMS` — verify your
download against it.

The exe is **not code-signed**, so Windows SmartScreen may
warn on first run (**More info → Run anyway**). Only
download Brim from this repository's releases; check the
hash if in doubt.

## Supported versions

Only the latest release is supported. Please update before
reporting, if you can.
