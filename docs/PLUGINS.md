# Plugins — proposal (not implemented)

> **Status: proposal only. Brim has no plugin system today**
> and no plugin API. Nothing in this document is implemented,
> loadable, or promised. It records the design investigation
> so a future implementation starts from the trade-offs, not
> from scratch. Do not build plugins against this document.

## Why not yet

Brim's 12 pages are hard-coded, page enablement is spread
across config/app/settings, pages take mixed references to
app state, and theming is global. A plugin API built on that
would freeze today's coupling into a public contract. The
internal boundaries come first: pages returning effects
instead of reaching into app state, theme as a value, and a
clean domain/persistence split. Only then does a plugin
surface make sense.

## Approaches considered

| Approach | Security | Crash isolation | Size/perf | Compat |
| --- | --- | --- | --- | --- |
| Native Rust DLL (in-process) | None — full access to clipboard history, notes, camera, files, network; permissions unenforceable | A plugin panic/abort kills Brim | Fastest, zero copy | Worst — Rust has no stable ABI; every Brim/egui/rustc change breaks plugins |
| WASM (wasmtime/wasmer) | Strong sandbox, capability imports only | Trap isolated, host survives | Runtime adds ~5–15 MB — doubles Brim's ~5 MB identity | Stable if the host API is versioned |
| Process-isolated + IPC | OS process boundary; permissions enforced at an IPC broker | Plugin crash = restart plugin | Per-plugin process cost, only for enabled plugins; idle plugins need not run | Stable if the IPC schema is versioned |
| **Hybrid (recommended)** | IPC tier for full plugins; optional WASM tier for logic-only | Per tier | Pay process cost only for enabled plugins | Versioned schema/manifest |

**Recommendation: hybrid, IPC-first.** Tier 1:
process-isolated plugins talking to Brim over a per-plugin
named pipe with a versioned, length-prefixed JSON protocol.
Plugins render **declaratively** — they return widget trees
(text, icon, progress, buttons, toggles, sliders, lists,
gauges/sparklines as data) and Brim renders them with its
own theme components, accent, focus rings, and accessibility
names. That keeps plugins native-looking and layout-safe in
a 440×268 panel whose nav is already full. Tier 2, only if
demand and the size budget allow: WASM logic plugins for
pure data transforms with no UI and no host imports beyond
clock/log/config — evaluate a small interpreter against the
size identity before shipping any runtime.

**Native DLL plugins are explicitly rejected.** In a
`panic=abort` app holding clipboard history and camera
access, in-process third-party code is indefensible, and
Rust ABI instability guarantees breakage.

## What plugins would be for

First categories, in priority order:

1. **System monitors** (CPU/RAM/GPU/battery/disk/network) —
   read-only, perfect declarative fit. Permission:
   `system.read`.
2. **Developer** (GitHub notifications, repo status, local
   server/Docker/build status) — network permission explicit.
3. **Productivity** (calendar next-event, tasks, recent
   files) — calendar via ICS file/URL first, not OAuth.
4. **Media** extras beyond the built-in GSMTC controls.
5. **Communication** — only via supported APIs/webhooks; no
   scraping or injection.
6. **Custom widgets** — the declarative widget system itself.

Extension points: a collapsed/peek widget, an expanded panel
page, and a settings section — not arbitrary pixels. Custom
themes/icons would be an icon asset (size-capped) plus an
accent choice from Brim's palette, not arbitrary colours
(contrast).

**Never exposed to plugins:** clipboard history, camera or
microphone, keylogging/global hooks, arbitrary shell
commands, Brim's config/notes, or other plugins' data. At
most, someday, "current clipboard text on explicit user
click" with its own permission — and even that should wait.

## Sketch: manifest, lifecycle, permissions

```toml
# brim-plugin.toml (shipped in the plugin folder / .brimplugin zip)
id = "dev.example.sysmon"          # reverse-DNS, unique, immutable
name = "System Monitor"
version = "1.2.0"                  # semver
author = "Example Dev"
description = "CPU, RAM and network at a glance."
license = "MIT"
min_brim = "1.1.0"                 # minimum compatible Brim
api = 1                            # plugin API major version
entry = "sysmon.exe"               # Tier 1; or "plugin.wasm" Tier 2
icon = "icon.svg"

[permissions]
system_read = true
network = false
files_read = []                    # user picks folders at install
notifications_receive = false
background = true                  # may run while panel closed (rate-limited)

[ui]
widget = true                      # collapsed/peek widget
panel = true                       # full page in nav
settings = true

[config.schema]                    # declarative settings Brim renders + stores
refresh_seconds = { type = "int", min = 1, max = 60, default = 5 }
```

Lifecycle: discovered (folder scan) → validated (manifest,
api/min_brim, signature if present) → permissions approved
by the user → started on enable (lazy where possible) →
`hello` handshake (api version, capabilities) → events
(`tick` rate-limited by permission, `panel_opened`,
`config_changed`, `action(id)`) → plugin replies with a
declarative UI tree / badge / peek request (rate-limited,
mutable by the user) → stopped on disable/uninstall/Brim
exit (Job Object kill-on-close, graceful `shutdown` with a
short grace). Health: heartbeat; crash → restart with
backoff (max 3, then disable and show the error in the
manager). Resource limits via Job Object (memory/CPU) plus
IPC message size/rate caps and UI tree node/depth caps.

Permissions are deny-by-default, shown before install,
revocable in the manager, and re-prompted when an update
changes them: `system.read`, `network` (declare hosts where
possible), `files.read`/`files.write` (user-picked folders
only, brokered — never raw paths outside the grant),
`notifications.receive`, `background`, `peek`, `hotkey`
(one), `process.read` (named processes). Isolation is a
separate process plus brokered host calls — every IPC
request checked against granted permissions. Signing:
Authenticode + a signed index for marketplace plugins;
unsigned local installs only with an explicit warning
(developer mode). This is defence in depth, not a
guarantee — the docs must say so.

```jsonc
// host -> plugin
{"type":"hello","api":1,"brim":"1.1.0","locale":"en","theme":{"accent":"blue","style":"classic"}}
{"type":"event","name":"panel_opened"}
{"type":"action","id":"refresh"}
// plugin -> host
{"type":"ui","surface":"panel","tree":{"kind":"column","children":[
  {"kind":"gauge","label":"CPU","value":0.42},
  {"kind":"sparkline","label":"Network","points":[1,3,2,5]},
  {"kind":"button","id":"refresh","label":"Refresh"}]}}
{"type":"badge","text":"3"}        // nav badge, rate-limited
{"type":"peek","title":"Build passed","body":"main · 2m 14s"}  // needs permission
```

## Manager UI and SDK (future)

A Settings → Plugins section (not a new nav page): installed
list (icon, name, version, enabled toggle, health/error),
detail view (description, author, permissions in plain
language, config form rendered from the schema, logs,
update/uninstall), install from `.brimplugin` file/folder
with a permission-approval screen, and a developer-mode
toggle for unsigned plugins. A marketplace, if ever, is a
static signed index JSON hosted with releases — no server.

SDK: a `brim-plugin-sdk` Rust crate (types + pipe client +
declarative builder) first; the protocol documented as a
JSON schema so C#/Python/TypeScript SDKs stay thin. Example
plugins in-repo (system monitor, hello-widget, GitHub
notifications) and a `brim --plugin-dev <folder>` hot-reload
mode. Developers never need Brim internals.

Plugin docs would live in `docs/plugins/`: overview + trust
model, manifest reference, protocol schema, permission
catalogue, UI component catalogue, SDK quickstart,
publishing/signing guide, and a versioning policy (api
major = breaking; deprecation window of at least two Brim
minor releases).

## Roadmap, if approved

- **Foundation:** manifest + manager (local
  install/enable/disable/uninstall) + IPC host + declarative
  panel/widget + `system.read` broker + Rust SDK + example
  plugins. Depends on the internal boundary work above.
- **Expansion:** network/files/notifications brokers, peek/
  badge/hotkey, signed marketplace index, a second SDK,
  WASM tier evaluation against the size budget, permission-
  diff updates.

Until then: no plugin loading, no plugin API, and Brim's
no-network guarantee is unconditional.
