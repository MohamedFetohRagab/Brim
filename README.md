<p align="center">
  <img src="assets/icon/icon-128.png" width="96" alt="Brim icon">
</p>

<h1 align="center">Brim</h1>

<p align="center">
  A small notch at the top of your Windows screen.<br>
  Select a link, email, phone number, place, or file path anywhere,
  and Brim puts the right action in the notch. Hover it for music,
  notifications, clipboard history, notes, a camera, and more.
</p>

<p align="center">
  <strong><a href="https://github.com/MohamedFetohRagab/Brim/releases/latest/download/brim-windows.zip">Download Brim for Windows</a></strong>
</p>

<p align="center">
  Current version: 1.1.2 · Windows · Free and open source (MIT)
</p>

The download is `brim-windows.zip`. It contains `brim-setup.exe`
(the installer) and `brim.exe` (portable, no install needed).

## Select something, Brim offers the next step

This is the main idea. Select text in another app — in a browser,
an editor, a chat, a document — and if Brim recognises what it is,
the clock in the collapsed notch is replaced by the actions that
make sense for it, centred where the clock was:

| You select | Brim shows |
| --- | --- |
| A link | **Open** and **QR code** |
| A map link | **Open** and **QR code** |
| An email address | **Email** (starts a new message) |
| A phone number | **Call** |
| Coordinates or a street address | **Maps** and **QR code** |
| A file or folder path | **Open** and **Reveal** (shows it in Explorer) |

Clear the selection and the actions go away and the clock comes
back. Nothing runs on its own: an action only happens when you
click its button. Ordinary text and code show nothing, and
sensitive-looking selections (tokens, passwords, card numbers,
private keys) show nothing either. Password fields and apps you
exclude in Settings are never read.

The QR code is generated on your machine. From the notch you can
also save it as an image, which is handy when the link needs to
end up on your phone.

![Selection actions in the collapsed notch, replacing the clock](docs/screenshots/selection-actions.png)

### Copied feedback

Copy or cut something and the notch briefly shows **Copied**
centred in place of the clock, then the clock returns. It is a
small confirmation that the copy actually landed. Copies that
password managers mark as private never trigger it.

![Copied feedback in the collapsed notch](docs/screenshots/copied-feedback.png)

> **Screenshot placeholders:** the images in this README point to
> files under `docs/screenshots/`. They are placeholders to be
> replaced with real screenshots taken on Windows. Drop a PNG with
> the same filename into that folder and it will show up here.

## The notch itself

Brim sits flush with the top edge of the screen as a small pill
showing the clock, plus a bell when you have unread notifications.
Hover it and it opens into a panel of pages; move the mouse away
and it closes. Right-click the pill to hide it up into the top
edge, and touch the top-centre edge of the screen to bring it
back. Clicks outside the pill pass through to whatever is
underneath, and Brim has no taskbar button and no Alt-Tab entry —
just a system-tray icon.

Small events also peek out of the notch: volume, brightness,
Caps Lock, keyboard language, charger and low battery, and a
microphone-in-use indicator (the red dot blinks while the mic is
active). You can also set your own GIF in Settings to play in the
pill when you are idle, instead of the default mascot.

There are 12 pages: Music, Notifications, Capsule, Devices, Pen,
Timer, Apps, Shelf, Clipboard, Notes, Camera, and Settings. You
can hide the ones you do not use and reorder the rest (see
Settings below).

![The collapsed Brim pill at the top of the screen](docs/screenshots/collapsed.png)

## Features

### Smart Clipboard

The Clipboard page keeps a history of what you copy — text,
images, and files — merged with Windows' own Win+V history where
Windows allows reading it. Click an item to copy it back, pin
favourites to the top, or delete items one by one or all at once.

On top of that, text entries are classified on your machine:
links, map links, email addresses, phone numbers, coordinates,
addresses, code, and file paths each get a small label, and
expanding an entry shows the actions that fit it — open, compose,
call, open in maps, reveal in Explorer, copy in another form, and
so on. For links and places there is a QR code button: the code
opens inside the same card, on the right, with the text wrapping
beside it. Press **QR code** again to close it, or use **Save QR**
to save the code as an image. Sensitive-looking entries are masked
and get no actions.

History expires after a retention window you choose in Settings
(24 hours, 7 days, 30 days, or forever; 7 days by default, pinned
items exempt). Content that password managers mark do-not-store
is never captured at all — see Privacy.

![Smart Clipboard with a classified link and its QR code open on the right](docs/screenshots/smart-clipboard.png)

### Capsule — save a workspace, restore it later

Capsule captures the desktop environment you are in the middle of
— a lesson, a project, a pile of browser tabs — so you can close
it all and bring it back later with one click.

- **Capture** records the apps you have open, their window
  positions, sizes, and monitors, the documents they have open
  where those can be identified, and your browser tabs. Capture
  shows a preview first, and you can untick any app, window, file,
  or tab before saving. Name the capsule and it waits in the
  Capsule page. You can keep up to 50.
- **Restore** relaunches what is missing and puts windows back
  where they were, adjusted to the monitors you actually have now.
  Four modes: **All** (open and arrange everything),
  **Missing only** (leave what is already open alone),
  **Selected** (pick what comes back), and **Clean** (close the
  capsule's apps first — normal close requests only, never
  forced, so unsaved work is not thrown away). A checklist shows
  progress while it works, and the report at the end marks each
  app restored or not, with a short note where one is needed.
- **Browser tabs** are opt-in and local. If you enable the Chrome
  integration in the Capsule page *and* Chrome already exposes its
  local debugging interface, Brim reads tab titles and URLs from
  `127.0.0.1` — no extension, no cookies, no passwords. Brim never
  starts Chrome with debugging flags and never touches your
  profile. Without it, Chrome is captured as a window only and
  Brim labels the capsule partial instead of pretending otherwise.
- Capsules store **references only**: app and document paths, tab
  titles and URLs, window geometry. No document contents, no
  cookies or tokens, and tab URLs carrying credentials are
  refused. It is a way back to your setup, not a backup of your
  files.

Capsule is third in the page bar by default, after Music and
Notifications.

![Capsule page with saved workspaces](docs/screenshots/capsule.png)

### Pen — draw over anything

The Pen page turns the whole screen into a whiteboard, for
teaching or presenting over whatever is already open. A toolbar
column sits at the right edge; starting to draw hides the notch
so nothing is in your way.

- Freehand drawing with a remembered colour and thickness.
- **Shapes**: square, rectangle, circle, triangle, line, and
  arrow. Pick one and drag it out.
- A big eraser (starts at 100 px), and right-drag erases while
  you draw.
- Your drawing **persists** — across pages and across restarts —
  until you press Clear. Close the pen, come back tomorrow, and
  the board is still there.
- A magnifier lens in the same column: a circular lens at 2×,
  scroll to zoom between 1.5× and 4×, right-click to go back to
  the pen.
- Esc, the ✕, or middle-click exits and brings the notch back.

![Pen shapes and a persistent drawing over the desktop](docs/screenshots/pen.png)

### Notes

Quick notes with an editor that opens inside the page — the notch
never grows to fit it. Notes can be pinned, and each can have a
reminder: a preset (15 minutes, an hour, tomorrow) or an exact
day and time from a calendar-then-clock picker. When a reminder
is due it peeks from the notch with a soft chime and Snooze /
Dismiss buttons.

![Notes page with pinned notes and reminders](docs/screenshots/notes.png)

### Camera

A live preview with photo and video capture, saved to
`Pictures\Brim` by default (the folder is configurable in
Settings). Mirror, grid, photo countdown, photo format, and video
quality are in Settings too. The camera runs only while this page
is open, and the microphone is opened only while recording video
— never for preview or photos.

![Camera page with live preview](docs/screenshots/camera.png)

### Music

Controls whatever Windows is playing — Spotify, YouTube in a
browser, any media app. Album art stays in sync with the current
track, the seek bar can be clicked and dragged, and beat bars run
across the background while music plays. There is no volume
slider; Windows and your keyboard already do that.

![Music page while a song is playing](docs/screenshots/music.png)

### Notifications

Your real Windows notifications, with app icons. A new one peeks
from the notch for a second, and the collapsed pill shows an
unread bell. Click a card to open its app. The trash button and
Clear All stay in sync both ways with the Windows Action Center,
so dismissing here dismisses there and the other way round.

![Notifications page with notification cards](docs/screenshots/notifications.png)

### Devices

Connected Bluetooth devices, with battery percentage where
Windows reports it.

![Devices page showing Bluetooth devices and battery levels](docs/screenshots/devices.png)

### Timer

A countdown timer, Pomodoro (25/5 and 50/10), and a stopwatch
with laps. While something is running, the collapsed pill shows
the remaining time.

![Timer page with countdown, Pomodoro, and stopwatch](docs/screenshots/timer.png)

### Shortcuts (Apps)

Your own shortcut grid with each program's real icon. Add
programs from your installed-apps list — searchable, with real
icons there too — then launch them with one click.

![Apps page with program shortcuts](docs/screenshots/shortcuts.png)

### Shelf

A holding tray for files. Drag files in, drag them back out to
any folder or app. Files are copied to the shelf and stay there
across restarts until you remove them. Limits: 10 MB per file,
50 files, 100 MB total, and the same file cannot be added twice.

![Shelf with files waiting to be dragged out](docs/screenshots/shelf.png)

### Settings

Settings is always the last page. From there you can:

- **Pages** — show or hide each page and drag to reorder them
  (arrow keys work too when a row is focused). A hidden page is
  fully off: no icon, no background polling, and its peeks and
  reminders stop as well.
- **Appearance** — three styles for the whole notch (Dark,
  Tinted, Light; Tinted follows the album art), an accent-colour
  picker that every control follows live, panel width and height,
  and the idle GIF.
- **Context & Clipboard** — the privacy controls for the
  selection actions and Smart Clipboard: turn smart selection,
  the contextual notch actions, or smart clipboard on and off,
  hide the text preview, set the selection delay and minimum
  selection length, list excluded apps, disable individual
  actions, pause context monitoring entirely, and clear the
  clipboard history. Clipboard retention lives here too.
- **Camera and Notes options** — save folder, mirror, grid,
  format, quality, countdown; note colour and reminder sound.
- **Behaviour** — auto-hide when idle, peek duration, battery
  peek, private notifications, the mic-in-use indicator, and
  Start with Windows.

![Settings page with page order, styles, and accent colour](docs/screenshots/settings.png)

## Brim as a RustyFiles add-on

Brim is being prepared as an optional community add-on for
[RustyFiles](https://github.com/gelenmedya/rustyfiles), the Rust
file manager. It stays a separate program either way — the add-on
listing just lets RustyFiles install, open, update, and remove it
from its own settings. Nothing about Brim requires RustyFiles.

As an add-on, Brim follows RustyFiles' theme and accent by
default (you can turn that off in Brim Settings › Appearance),
does not start itself unless you enable Start with Windows, and
removing it cleans up its sign-in entry and Start Menu shortcut.
Your settings and data live in `%APPDATA%\Brim`, outside the
installation folder, and remain after removal, so reinstalling
picks up where you left off. Delete that folder yourself if you
want them gone.

## Install

Download Brim above, unzip it, run **brim-setup.exe**, and click
**Install**.

- Installs to `%LOCALAPPDATA%\Programs\Brim` — no admin rights
- Start Menu shortcut, and an entry in Windows Settings > Apps
- Optional "Start with Windows"; launches after install
- Only one copy runs at a time; right-click the tray icon for
  Open Settings / Show-Hide / Quit

> The exe is not code-signed, so SmartScreen may warn on first
> run: **More info > Run anyway**.

Prefer portable? Just run **brim.exe** directly, no install.

## Uninstall

Windows Settings > Apps > Brim > Uninstall, or run
`uninstall.exe` in the install folder. This removes the app, its
shortcut, and its registry entries. Settings and data in
`%APPDATA%\Brim` are left in place; delete that folder if you
want them gone too.

## Usage

- **Hover** the pill to open it; move away to close.
- **Right-click** the pill to hide it into the top edge; touch
  the top-centre edge of the screen to reveal it.
- **Switch pages** with the icon bar at the bottom of the panel.
- **Select text** in another app to get actions in the notch.
- **Settings** (sliders icon) controls pages, styles, sizes,
  and the Context & Clipboard privacy options.

Settings are stored in `%APPDATA%\Brim\brim.json`. Settings from
earlier names of the app are migrated automatically.

## Privacy

Brim is local-first: no accounts, no analytics, no telemetry,
and no internet requests of its own. When you click an action
like Open, Email, Call, or Maps, Brim hands that link to the app
Windows would normally use for it — that app may then go online,
but Brim itself does not. The only socket Brim ever opens is
opt-in and localhost-only: the Chrome connection for Capsule,
described above, off by default.

- **Selections** — Brim notices selection gestures (drag-select,
  double-click, Shift+navigation, Ctrl+A) and then reads the
  selected text through Windows UI Automation. It never
  synthesises Ctrl+C. Password fields and excluded apps are
  never read, and if Brim cannot confirm a field is not a
  password field, it reads nothing. Sensitive-looking selections
  produce no actions. Selection text is not logged and is not
  kept after the actions disappear. Turning off smart selection
  or pausing context monitoring in Settings stops the watching
  completely — hooks removed, no polling.
- **Clipboard** — when the Clipboard page is enabled, Brim
  captures what you copy (text, images, file lists) into a local
  history, merged with Windows' Win+V history where Windows
  allows reading it. Content that other apps mark do-not-store
  — password managers set
  `ExcludeClipboardContentFromMonitorProcessing`,
  `CanIncludeInClipboardHistory` = 0, or the legacy
  "Clipboard Viewer Ignore" format — is never captured, stored,
  or remembered. History expires after the retention window in
  Settings (7 days by default, pinned items exempt). Deleting
  an item leaves only a one-way hash tombstone so Windows'
  history cannot bring it back; the deleted content itself is
  not kept. Turning the Clipboard page off stops capture.
  Clipboard content is never logged.
- **Notifications, media, Bluetooth** — read from Windows on
  your machine to show the Notifications, Music, and Devices
  pages and the HUD peeks. Notification text is never written
  to disk or to the log.
- **Camera and microphone** — the camera runs only while the
  Camera page is open, under Windows' normal camera permission.
  Preview and photos are video-only: the microphone is not
  opened. It is opened only while you record video, and if it
  is denied the recording falls back to video-only. Photos and
  recordings go to `Pictures\Brim` by default, or the folder
  you pick in Settings. Nothing is uploaded.
- **Capsule** — capsules store references only (app paths,
  document paths, tab URLs and titles, window geometry) in
  `%APPDATA%\Brim\capsules.json`. No document contents, cookies,
  passwords, or tokens. Tab URLs with credentials and internal
  browser pages are never stored.
- **Notes, shelf, settings** — notes and reminders, shelf file
  copies, pins, and settings persist in `%APPDATA%\Brim` so
  they survive restarts and updates. Removing Brim leaves them
  there; delete the folder to erase them.
- **Log** — `%APPDATA%\Brim\log.txt` records operational facts
  only (startup, config/worker/registry errors, panics) — never
  notification text, clipboard or note content, selected text,
  or file paths you picked.

See [SECURITY.md](SECURITY.md) for the security model and how
to report a vulnerability, and
[docs/CONTEXT-ENGINE.md](docs/CONTEXT-ENGINE.md) for how the
selection actions and Smart Clipboard work in detail.

## Troubleshooting

Brim keeps a small log at `%APPDATA%\Brim\log.txt` (rotated to
`log.old.txt` past 256 KiB). It records operational facts only —
startup, config save/load failures, worker and registry errors,
panics. If something misbehaves, check the log first and include
the relevant lines in a bug report.

If selection actions do not appear in a particular app, that app
probably does not expose its selection through UI Automation
(some canvas, terminal, and game surfaces do not). There is no
fallback copy trick by design — copy the text instead and use
the actions on the Clipboard page.

## Performance

Brim is written in Rust with egui — no webview, no runtime.
Performance and low memory use are the top priority: a single
small native binary, repainting on demand instead of rendering
constantly, and event-driven where Windows allows it, with light
polling only as a fallback. Hidden pages do no background work
at all.

## Building from source

You need a Rust toolchain and, for the embedded exe icon,
`windres` (from llvm-mingw or MinGW). On Windows:

```powershell
cargo build --release
```

This produces `target\release\brim.exe`. To build the installer
with the app embedded in it, point `BRIM_EXE` at the app exe
first:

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
(`.github/workflows/build.yml`): formatting, clippy, and
dependency-audit gates, a check that neither exe imports a
non-system DLL, a size budget on `brim.exe`, unit tests on a
Windows runner, and a smoke run that opens the real app and
screenshots every page. Publishing a version tag requires all of
those to pass, and releases include `SHA256SUMS` for both zips.

### Source layout

- `src/context/` — classification, the action registry, and
  local QR generation. Pure logic, no Windows APIs, nothing
  executes here.
- `src/context_ui.rs` — the shared action buttons and the one
  place actions are actually run, only from an explicit click.
- `src/win/` — all Windows integration, split by responsibility:
  window handling, media sessions, notifications, Bluetooth
  devices, clipboard, camera, selection watching, system peeks,
  tray, shell helpers, Capsule capture. Non-Windows builds get
  inert stubs so `cargo check` works on Linux.
- `src/app.rs` + `src/app/` — the notch itself: spring
  animation, peeks and HUDs, the pill outline.
- `src/pages/` — one file per page: music, notifications,
  capsule, devices, pen, timer, shortcuts (Apps), shelf,
  clipboard, notes, camera, settings.
- `src/capsule/` — Capsule capture/restore and the local Chrome
  adapter.
- `src/state.rs`, `src/config.rs`, `src/theme.rs` — shared
  state, settings and local stores, the three styles and design
  tokens.
- `src/pen_overlay.rs` and `src/magnifier_overlay.rs` — the
  full-screen drawing and lens overlays.
- `src/bin/tiny-notch-setup.rs` — built as `brim-setup`, the
  installer/uninstaller.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how it fits
together, [docs/CONTEXT-ENGINE.md](docs/CONTEXT-ENGINE.md) for
the selection/Smart Clipboard design, and
[CONTRIBUTING.md](CONTRIBUTING.md) / [CHANGELOG.md](CHANGELOG.md).

## Credits

- Style and motion parameters inspired by
  [Notchi](https://github.com/NiAlCa/notchi) (MIT) — the notch
  look, spring animation feel, and page layout approach. No
  Notchi code or assets are used; everything here is an original
  implementation.
- Music page layout inspired by
  [wyspa / Ripple Island](https://github.com/DrQwerciaks/wyspa)
  (MIT). No wyspa code or assets are used.
- Built with [egui/eframe](https://github.com/emilk/egui) and
  the official [windows](https://github.com/microsoft/windows-rs)
  crate. QR codes are generated locally with the
  [qrcode](https://github.com/kennytm/qrcode-rust) crate.
- Some icons are [Lucide](https://github.com/lucide-icons/lucide)
  icons (ISC license), rasterized as alpha masks — see
  `assets/icons/README.md`.

## License

[MIT](LICENSE) © Mohamed Fetoh Ragab
