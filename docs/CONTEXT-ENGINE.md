# Brim Context Engine

Select text anywhere in Windows — a link, an email, a phone
number, coordinates, a file path, a snippet of code — and the
notch offers the actions that make sense for it: open, compose,
call, show a QR code, copy as Markdown, reveal in Explorer.
The Clipboard page understands the same kinds and offers the
same actions per entry.

Everything is local. Classification is string inspection on
your machine; nothing is sent anywhere, and no action runs
until you click its button.

## Phases

| Phase | What | Where |
|---|---|---|
| A — core | Pure classification (`classify`), action registry (`actions_for`), local QR generation (`qr_matrix`). No UI, no Windows APIs, nothing executes. | `src/context/` |
| B — event sources | Windows worker: low-level mouse/keyboard hooks notice a likely selection, a UI Automation thread reads it after a debounce; a message-only window reports clipboard changes (notify-only, reads no content). | `src/win/context.rs` |
| C — integration | Config + Settings section, worker lifecycle in the app, contextual notch card, action execution, Smart Clipboard page, this document, mock previews. | `src/app.rs`, `src/context_ui.rs`, `src/pages/clipboard.rs`, `src/pages/settings.rs`, `src/config.rs` |

## How it works

### Selection → contextual card

1. The hooks only notice *gestures*: drag-select release,
   double-click, Shift+navigation keys, Ctrl+A. They never read
   text and never synthesize Ctrl+C.
2. After the debounce (default 350 ms, configurable), the UIA
   thread reads the focused element's TextPattern/TextPattern2
   selection. Password fields (`IsPassword`, fail-closed),
   excluded apps, and Brim itself never produce an event.
   Selections are capped at 8,000 chars at the source.
3. The app classifies the text. Sensitive content, anything
   under the minimum length, or a disabled contextual card
   means: no card, nothing logged, the text is forgotten.
4. Otherwise the collapsed notch grows into a card: kind +
   detail (e.g. "Link · example.com"), a truncated preview,
   and action buttons. It auto-dismisses after ~8 s (hovering
   pauses that), on the dismiss button, on a click elsewhere,
   or when the notch expands. Re-selecting the same text
   refreshes the card in place instead of flickering.
5. The card never steals focus: the notch window is
   non-activating (`MA_NOACTIVATE`) unless a text field wants
   the keyboard, and hover-expand is suppressed while the card
   is up so moving to its buttons cannot blow it up into the
   pages.

### Clipboard → Smart Clipboard page

The existing capture pipeline is unchanged (capture, Win+V
merge, pins, delete/clear, retention, hash-only tombstones,
password-manager opt-outs). On top of it:

- Text entries are classified once and cached per entry
  (bounded, keyed by id + content hash — never per frame).
- Each entry shows a kind chip (URL / MAP / EMAIL / PHONE /
  COORDS / ADDRESS / CODE / PATH / TEXT / PRIVATE) and detail.
- The chevron (or the chip) expands an entry to its contextual
  actions, including an inline QR view. Clicking the entry
  body still copies it back, exactly as before.
- Sensitive-looking entries are masked (`••••••••`) and get no
  actions. Pin/trash/copy-back keep working — those are the
  pre-existing history behaviours, not context actions.
- Images and files keep their existing presentation.
- A notify-only clipboard listener refreshes the page data on
  clipboard change (throttled); content itself is only ever
  read by the existing pipeline under its own rules.

Classification on this page runs on the entry preview the
worker already caps at 600 chars, so actions operate on that
text. For links/emails/numbers/paths that is the whole value;
for a long code block, "Copy code" copies the capped preview,
not the original copy. Copying the entry back (body click)
always restores the full original from history.

### Actions

Actions are described by the Phase A registry and executed in
exactly one place (`src/context_ui.rs::execute`), only from an
explicit click:

- **Open link / Maps / Email / Call / SMS** — `ShellExecuteW`
  through a scheme allowlist (`https`, `http`, `mailto`, `tel`,
  `sms`, `geo`). Any other scheme is refused.
- **Search the web** — offered for plain text only, never run
  automatically; opens a Google search for the (truncated)
  query.
- **Copy / Copy as Markdown / Copy coordinates / …** — egui
  clipboard write.
- **Show QR code** — generated locally (`qrcode` crate, no
  network), rendered with the standard 4-module quiet zone.
  Payloads over 1 KB are not offered a QR action.
- **Open / Reveal path** — existence is checked first
  (`%VAR%` segments are expanded; unknown variables fail
  closed). Reveal uses `explorer.exe /select,<path>` as a
  single process argument — no shell string is ever built.

Failures (missing path, refused scheme, oversized QR) show a
small message in the card/page. Nothing crashes, and no
external action ever happens without a click.

## Privacy

- **Sensitive content gets nothing.** Tokens, bearer headers,
  labelled secrets (`password: …`, `api_key=…`), card numbers,
  private keys, and URLs with embedded passwords classify as
  Sensitive: masked preview, **zero actions** — no open, no
  search, no QR, no copy-as. In the notch it produces no card
  at all; on the Clipboard page it is masked.
- **No logging of content.** Selection/clipboard text is never
  written to the log; error messages never include payloads.
- **The raw selection is not retained.** The card keeps only
  the classified `normalized` value its actions need, only
  while visible (~8 s); `original` is cleared on creation.
- **Password fields and excluded apps are never read**
  (fail-closed: if UIA cannot confirm "not a password", or the
  source app cannot be identified while exclusions are set,
  the selection is dropped).
- **Disabled means stopped.** Turning off smart selection +
  smart clipboard, or pausing monitoring, drops the worker in
  the same frame: hooks unhooked, listener removed, threads
  stopped. There is no polling anywhere in the engine; the
  only sampling is the primary-button state while a card is
  visible (for click-elsewhere dismissal, bounded by the
  card's ~8 s life).
- Clipboard capture itself (history, retention, opt-outs) is
  the pre-existing system and is not changed by this feature.
  Pausing context monitoring does not pause history capture;
  that is the Clipboard page toggle + retention setting.

## Settings

Settings → **Context & Clipboard** (defaults in brackets):

| Setting | Config key | Default |
|---|---|---|
| Smart selection | `smart_selection_enabled` | on |
| Contextual notch card | `contextual_notch_enabled` | on |
| Smart clipboard | `smart_clipboard_enabled` | on |
| Show text preview | `context_show_preview` | on |
| Selection delay (debounce) | `selection_debounce_ms` | 350 ms |
| Minimum selection | `context_min_selection_len` | 3 chars |
| Preview length | `context_max_preview_len` | 80 chars |
| Excluded apps (comma-separated) | `context_excluded_apps` | empty |
| Disabled actions (comma-separated ids) | `context_disabled_actions` | empty |
| Pause context monitoring | `pause_context_monitoring` | off |
| Clear clipboard history | — (button) | — |

Notes:

- Selection is only watched when both smart selection **and**
  the contextual card are on — there is no other consumer, so
  the hooks are not installed otherwise. Clipboard-change
  notifications likewise require smart clipboard + the
  Clipboard page enabled.
- Excluded apps match process image names, case-insensitive,
  with or without `.exe` (e.g. `keepass.exe, 1password`).
- Disabled action ids: `open`, `open-maps`, `open-google-maps`,
  `compose`, `call`, `sms`, `copy`, `copy-markdown`,
  `copy-coords`, `copy-query`, `copy-file-uri`, `qr`, `reveal`,
  `search`. If every action for a selection is disabled, no
  card is shown.
- List fields commit on focus loss / Enter; debounce and
  excluded-apps changes restart the worker after a short
  settle, while on/off/pause apply immediately.
- Old configs load unchanged: every field has a serde default.

## Limitations

- **UIA coverage.** Apps without a UI Automation TextPattern
  (some canvas/terminal/game surfaces, elevated windows when
  Brim is not elevated) yield no selection event. There is no
  fallback copy trick by design — copy manually and use the
  Clipboard page instead.
- **Phone numbers are heuristic.** No libphonenumber data
  tables: international `+…` numbers classify confidently and
  get a country detail from the calling code; national numbers
  need visible formatting and stay lower-confidence. A bare
  digit string is treated as text, not a phone number.
- **Address/code detection is heuristic** (confidence < 1.0 by
  design); a street address without recognisable shape is
  plain text with Copy/Search/QR.
- **Clipboard actions use the capped preview** (600 chars) —
  see above. Long code copies are truncated; copy-back is not.
- **One card at a time**, and it yields to expansion: opening
  the pages dismisses it. A peek arriving while the card is up
  waits underneath (the card is interactive and wins).
- **QR payloads ≤ 1 KB**; denser codes would not scan reliably
  from a notch-sized render.

## Windows verification status

Phase C was implemented and compile-verified on Linux
(`cargo check`/`clippy --target x86_64-pc-windows-gnu`,
unit tests compile under `--all-targets` but only run on
Windows). The following still need a real-Windows pass before
release — none of it is claimed verified:

- Selection card appears for drag/double-click/Shift-select in
  browsers, editors, Explorer, Office; no card from password
  fields or excluded apps.
- Card buttons clickable without stealing focus from the
  source app; hover does not expand the notch; click-elsewhere
  and ~8 s auto-dismiss behave.
- `tel:`/`sms:`/`mailto:`/`geo:` handlers, Explorer reveal
  (including paths with spaces/commas), QR scan from screen.
- Worker start/stop/restart from Settings (toggles, pause,
  debounce slider, excluded apps) with no leftover hooks.
- Smart Clipboard chips/expand/QR/masking against real Win+V
  history, and legacy presentation with smart clipboard off.
- Smoke cycle (`BRIM_SMOKE=1`) still renders all pages,
  including Clipboard and the new Settings section.

Mock previews (PIL, not screenshots) live in `previews/`:
`preview-context-notch-url.png`,
`preview-context-notch-email-phone-code.png`,
`preview-smart-clipboard.png`, `preview-context-settings.png`.

## Notch presentation (2 Jan 2027 feedback)
Actions only: pill keeps collapsed height, widens sideways only, no header/preview/source. Link=Open+QR, Email=Compose, Phone=Call, Coordinates/Address=Maps+QR, FilePath=Open+Reveal. Ordinary text/code/sensitive: nothing shown. Smart Clipboard keeps full registry. Expanded pages: nav pinned 8px from bottom edge; default expanded height 268→256.
