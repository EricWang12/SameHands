# Same Hands configuration and customization specification

> **Spec 1.0, schema `version = 1`, 2026-10-11.** Normative for the `samehands-config` crate, the built-in data under `data/`, the user's files, and the CLI commands that read them. This file is authoritative for the areas it owns (below); for anything else the owning document wins. Details this file adds beyond the contracts are listed in [§14](#14-additions-to-the-contracts-and-open-items).
>
> **Owns:** the one schema, chord grammar, merge and precedence, compile pipeline, action catalog format, app registry format, host-facts format, the cross-OS translator (M2), diagnostics.
> **Does not own** (link, don't duplicate): architecture, engine, safety mechanisms and process model → [design.md](design.md); what each default shortcut is and why → [profiles/mac-on-windows.md](profiles/mac-on-windows.md); install and first run → [guide.md](guide.md).
>
> Every fenced `toml` block in this file was parsed with Python 3.13 `tomllib` (TOML 1.0), and `cargo xtask docs-toml` loads each one through `samehands-config` as the file kind named by its `# kind:` comment (default `user`; [§11.4](#114-xtask-docs-toml)).

## Contents

0. [The control principle: everything is a default](#0-the-control-principle-everything-is-a-default)
1. [Vocabulary](#1-vocabulary)
2. [Files and locations](#2-files-and-locations)
3. [Schema reference](#3-schema-reference)
4. [Chord notation](#4-chord-notation)
5. [Merge, precedence and scopes](#5-merge-precedence-and-scopes)
6. [`only`, `on.<os>`, `unbind`, `block`, `passthrough`, `send`: exact semantics](#6-only-onos-unbind-block-passthrough-send-exact-semantics)
7. [Cross-OS app identity](#7-cross-os-app-identity)
8. [Cross-OS mapping (decision 4)](#8-cross-os-mapping-decision-4)
9. [Action-id registry](#9-action-id-registry)
10. [Diagnostics](#10-diagnostics)
11. [Compile pipeline, hot reload and last-good](#11-compile-pipeline-hot-reload-and-last-good)
12. [CLI commands that read the configuration](#12-cli-commands-that-read-the-configuration)
13. [Worked examples](#13-worked-examples)
14. [Additions to the contracts and open items](#14-additions-to-the-contracts-and-open-items)

---

## 0. The control principle: everything is a default

The user's requirement, verbatim: *"everything should be customizable, and users should have all the control over the shortcuts."* The configuration layer implements it with three rules:

1. **One schema.** Built-in data (`data/**/*.toml`, embedded in the binary) and the user's files use the same tables and keys. A shipped behaviour is a row of data, never code. `samehands data dump <dir>` writes every built-in file out so the user can read and copy any row.
2. **The user's layer wins.** A user binding beats every built-in binding for that chord in every scope ([§5.3](#53-rank)); the only built-in rows that survive a user's *global* binding are the few `protect = true` safety rows, and a user group or app rule beats those too (with a warning).
3. **Only safety guardrails are fixed.** The complete list is in [§0.2](#02-what-is-not-a-setting). Everything else that could make the keyboard awkward is allowed after an explicit `unsafe_ok = true` acknowledgement on that entry.

### 0.1 What you can change, and where

| Behaviour | Default lives in | You change it with | Example |
|---|---|---|---|
| Keyboard roles (which physical key is Cmd, Option, Control, Shift, Fn) | `data/keyboards/apple.toml` `[keyboard.apple.roles.mac]` | `[keyboard.apple.roles.mac]` in your file, merged per key; `"none"` removes a role | [§13.6](#136-keyboard-roles-and-policies) |
| Which key is the real Windows key | `[keyboard.apple] windows_key = "MetaRight"` | same key: one key, several, or `"none"` | [§13.5](#135-the-windows-key) |
| Below-hook (Scancode Map) entries | generated from roles + `windows_key` + `[keyboard.<id>.remap]` + `cmd_scan` | edit those inputs; `below_hook = "off"` turns the map off | [§3.6.3](#363-the-generated-below-hook-map) |
| Single-key remaps and disabling keys | `[keyboard.apple.remap]` (empty) | `P = "T"`, `P = "none"`, or a table with `only`/`on.<os>`/`unsafe_ok` | [§13.7](#137-remapping-and-disabling-keys) |
| Every binding | `data/profiles/mac.toml` | rebind, `"unbind"`, `"block"`, `"passthrough"`, scope, `only`, `on.<os>`, `enabled = false`; `[rows] enable/disable` by id | [§13.2](#132-rebind-unbind-block-revert-disable-on-one-os) |
| Lone modifier taps | `[engine.windows] option_tap`; Windows-key tap opens Start | `"tap:<role>"` bindings | [§13.16](#1316-lone-modifier-taps) |
| Chords nothing binds | `[profile.unbound]` | per slot, globally or per group/app | [§13.15](#1315-unbound-chord-policies) |
| Per-app groups and their process lists | `data/catalog/apps/core.toml` | `[group.<id>] add/exclude`, `[group.<id>.match]`, `[app.<id>.match]`, new `[app.<id>]` | [§13.8](#138-per-app-and-per-group-rules) |
| Terminal swallow rule and terminal-safe impls | `[group.terminals.unbound] cmd = "block"`; `group:terminals` scoped impls | slot policy, single-chord `passthrough`, scoped impls | [§13.9](#139-terminals) |
| File Explorer and desktop safety swallows | `protect = true` rows | group or app rule (warns SH4005) | [§13.10](#1310-file-explorer-and-desktop-safety-rows) |
| Game and remote passthrough lists | `[group.games]` (mode `off`), `[group.remote]` (mode `raw`) | `add`, `exclude`, `match`, `mode` | [§13.11](#1311-games-and-remote-sessions) |
| Panic chord | `data/defaults.toml` `[safety]` | `[safety] panic_chords` (1–4 keys, several chords) | [§13.19](#1319-panic-chord) |
| Masking behaviour (all six mask cases) | `[engine.windows]` | `mask_vk`, `option_tap`, `mask_engine_releases`, `mask_bare_modifier_release` | [§13.18](#1318-engine-and-masking-knobs) |
| Held sessions (Cmd+Tab, Cmd+Space) | `data/catalog/sessions.toml` | any `[session.<name>]` field; keys merge per key; new sessions | [§13.17](#1317-held-sessions) |
| Macro limits | `data/defaults.toml` `[settings]` | `macro_max_*` | [§3.3](#33-settings) |
| How an action runs (per OS, per app) | catalog `impl.<os>` and `scoped` | `[action."<id>".impl.<os>]`, `[[action."<id>".scoped]]`, field overrides | [§13.13](#1313-per-os-and-per-app-implementation-overrides) |
| New actions | — | `[action."user.<name>"]`, `[action."<app id>:<command>"]`; keystrokes, `seq`, `text`, built-ins, sessions (launch/open/run from M2) | [§13.12](#1312-outputs-text-macros-your-own-actions-built-ins) |

### 0.2 What is not a setting

**Guardrails** (diagnostics SH9xxx; the complete list):

1. The panic chord can be changed (1–4 physical keys, several chords) but not removed unless `[safety] allow_no_panic_chord = true` is set; that opt-out is warned at every start. A configured chord must stay reachable (SH9002).
2. The generated below-hook map must leave some key producing Shift, keep every panic chord reachable, and never let a Cmd-role key produce the Windows key (SH9006: `scancode-map apply` is refused).
3. An invalid `[safety]` value never disables the panic chord: each key is validated alone and only the invalid key falls back to its default.

**Acknowledged, not refused** (`unsafe_ok = true` on that entry, then SH9004 warns at every load): blocking an unmodified essential key in global scope, a remap that leaves no key producing an essential key's function (including the last Escape), giving an essential key a modifier role before tap-hold exists (M3). *Essential keys* = letters, digits, Space, Enter, Backspace, Tab, Escape, the arrows, both Shift keys.

**Engine invariants** that no setting changes, because each exists so that no configuration can leave a stuck key, lose input or send a modifier the user did not hold (details in [design.md](design.md)): the panic chord is checked first on raw physical state; hard-release triggers; text and scripts are typed with every held modifier released; the echo barrier and replay buffer; watchdog and crash recovery; live roles until the Restart and runtime demotion; and the reserved-chord facts in `data/hosts/*.toml` ([§8.4](#84-reserved-chords-per-os)), which describe what an OS does before any hook runs and follow the host's state. None of these limits which shortcuts a user can have.

### 0.3 The edit loop

1. `samehands data dump %TEMP%\ku-defaults` and find the row (`data/profiles/mac.toml` has row ids such as `A02`, `W03a`).
2. Copy it into `%APPDATA%\samehands\samehands.toml` and change it (or write `"unbind"`, `"block"`, or `[rows] disable = ["W03a"]`).
3. Save. The running daemon recompiles within about a second; a broken edit keeps the last good configuration and shows the tray's Error badge.
4. `samehands check` lists every diagnostic; `samehands explain "opt+cmd+left" --app chrome` shows which row won and what Windows receives.

### 0.4 On Ubuntu and on a Mac

This page describes Windows. The same files work on the other two systems, with these differences ([why](platforms.md)):

| | Ubuntu | Mac |
|---|---|---|
| Your settings ([§2.2](#22-locations)) | `~/.config/samehands`, or in `$XDG_CONFIG_HOME` | `~/Library/Application Support/samehands` |
| `machine.toml` and the last good settings | `~/.local/state/samehands`, or in `$XDG_STATE_HOME` | the folder `local` in the one above |
| Who reads them ([§2.3](#23-how-the-elevated-worker-reads-your-files)) | the engine, with your own rights | the same |
| Keys that change places ([§3.6.3](#363-the-generated-below-hook-map)) | the engine moves them itself: no keyboard map, no restart, and the right Control key stays itself | the same |
| Shortcuts that are translated | `shortcuts = "mac"` | `shortcuts = "windows"`; triggers have `convention = "win"` |
| `impl`, `send` and the keys of a macro | those for `linux`, else those for `windows`, if they do without the Windows key ([one rule](platforms.md#one-rule-for-the-data)) | those for `macos` |
| `only`, `on` | `linux` | `macos` |
| `match` | `linux`: `exe`, `path` and `class` (the window class or app id), in any case | `macos`: `bundle_id`, spelled exactly |
| `[engine.windows]` ([§3.4](#34-enginewindows)) | counts, except `mask_vk`, `foreign_injected`, `powertoys_kbm` and `echo_timeout_min_ms`; `[engine.linux]` wins over it | does not count |
| Sessions ([§3.10](#310-sessions)) | `super_tab`, `super_grave`, `super_space` | `cmd_tab` |
| `{ text = "…" }`, in a macro too | not possible (SH5007) | as on Windows |
| `{ symbolic_hotkey = n }` | not possible (SH3012) | the keys a new Mac has for it |
| An action does nothing but say so | when Ubuntu has no such thing | that too, and for now when it needs `fn`, or the play, next or previous key ([what is missing](mac.md#what-is-missing)) |

---

## 1. Vocabulary

| Term | Meaning |
|---|---|
| **Physical key** | A key position named by its W3C UI Events `code` (`MetaLeft`, `AltRight`, `KeyK`, `F17`, `Fn`). The one generated key table maps code ↔ USB HID usage ↔ Windows scan ↔ macOS kVK. |
| **Role** | What a physical key means for shortcuts: Cmd, Option, Control, Shift, Fn, Win (the Windows-key role). Roles carry a side (`lcmd`, `ropt`). |
| **Convention** | Trigger notation: `mac` (cmd/opt/ctrl/shift/fn, plus `win` for the Windows-key role) or `win` (win/ctrl/alt/shift), for Windows shortcuts on a Mac. |
| **Logical chord** | Roles + one key, tagged with a convention. Triggers are logical chords. |
| **Native chord** | Modifiers + one key as one OS understands them, tagged with that OS (`windows:ctrl+shift+k`). Outputs are native chords. |
| **Action** | A stable semantic id (`edit.copy`) whose per-OS, per-app implementations live in the catalog. |
| **Binding** | trigger → value (action id, reserved word, `send`, `seq`, `text`, …) in a scope and a layer, with optional `only`, `on.<os>`, tags. |
| **Scope** | global `[bind]`, group `[group.<id>.bind]`, app `[app.<id>.bind]`. |
| **Layer** | builtin < native (M5) < imported (M2) < user < machine. |
| **Tier** | First precedence key: built-in (0) < native OS settings (1, M5) < authored by the user (2). `protect = true` lifts a built-in row to tier 2. |
| **Context** | The foreground window's app id → its groups by priority → global, plus a mode (`active`, `raw`, `off`). |
| **Host** | The OS a machine runs: `windows`, `linux` or `macos`. |
| **HostFacts** | The only host state the compiler reads: the active below-hook map, its state (`NotInstalled`, `PendingReboot`, `Active`, `RemovalPending`) and `lock_disabled` (`DisableLockWorkstation` set in HKCU or HKLM). |
| **Live role** | The role a key actually has right now: its configured role if the active map already realizes it, else the role implied by what it produces under the active map ([§3.6.4](#364-live-roles-until-the-restart)). |
| **Lowering** | Turning a winning binding into the engine's `Binding` vocabulary for one host and context, at compile time. Nothing is planned on the hook thread. |

---

## 2. Files and locations

### 2.1 File kinds

| File | Kind / layer | Written by | M1 |
|---|---|---|---|
| built-in `data/**/*.toml` | builtin (tier 0; `protect` rows tier 2) | developers; embedded with `include_str!` | yes |
| `<config root>/samehands.toml` | user | the user (M2: also Medium tools through toml_edit) | yes |
| `<config root>/machines/<name>.toml` | machine | the user | yes: only the overlay named in local `machine.toml` |
| `<config root>/profiles/*.toml` | imported | user, importers | ignored with SH2007 until M2 |
| `<config root>/machines/<name>.host.toml` | host snapshot | Same Hands on that machine (Medium) | ignored with SH2007 until M5 |
| `%LOCALAPPDATA%\samehands\machine.toml` | local state (never synced) | the CLI (Medium) | yes: `version`, `machine_id`, `overlay`, `config_root`; M2 adds `[shell]` UI preferences |

- Only these names are loaded. Editor temporaries (`*.tmp`, `~*`, `.#*`, `*.swp`) and sync-client conflict copies are never loaded (conflict-copy detection and merge: M5).
- Every file starts with `version = 1`.
- **The keyboard and shortcut-profile selection lives in the shared files** (`samehands.toml`, or a machine overlay for a per-machine choice), never in local state, so one machine can preview another.
- What each kind may contain:

  | Kind | Allowed | Not allowed (diagnostic) |
  |---|---|---|
  | builtin | everything, including `protect`, `source`, `terminal_safe`, `profile.id/title`, `data/hosts/*.toml` tables | — |
  | user | everything except built-in-only fields | `protect`/`source`/`terminal_safe` (SH3013, ignored); `[machine]` (SH2010 warns, the file still loads) |
  | machine | as user, plus `[machine]` | — |
  | local | `version`, `machine_id`, `overlay`, `config_root` | anything else (SH2002) |

### 2.2 Locations

| Path | Written by | Contents | Notes |
|---|---|---|---|
| `%APPDATA%\samehands\` (default config root) | the user; `samehands setup` writes a starter `samehands.toml` if absent | `samehands.toml`, `machines\<name>.toml` | user-owned; may live in OneDrive |
| `%LOCALAPPDATA%\samehands\machine.toml` | CLI (Medium) | `machine_id`, `overlay`, `config_root` | never synced |
| `%LOCALAPPDATA%\samehands\setup-journal.json` | CLI (Medium) | original values of HKCU settings `setup` changed (input-language hotkeys), for undo | not configuration; `restore-keyboard.ps1` reads it too |
| `%ProgramData%\samehands\<user>\last-good\` | worker (High) | copies of the last applied config files | that user can read, no other |
| `%ProgramData%\samehands\<user>\state.json`, `logs\` | worker | run state, map-state cache, redacted logs | that user can read, no other |
| `%ProgramData%\samehands\machine\journal.json` | elevated CLI (`scancode-map`, `install`) | Scancode Map original/applied bytes | user can read |
| `%ProgramData%\samehands\machine\scancode-map-original.reg` | elevated CLI (`scancode-map apply`, at the start of each apply cycle) | a regedit file that puts the Scancode Map back as it was before Same Hands (`"Scancode Map"=-` when there was none) | double-click it, then Restart, to undo the map without Same Hands; UTF-16 LE with BOM |
| `C:\Program Files\samehands\` | `samehands install` | `samehandsd.exe`, `samehands.exe`, `restore-keyboard.cmd`, `restore-keyboard.ps1` | `restore-keyboard.cmd` puts the keyboard back without Same Hands' binaries (design §8.1) |

**Config root lookup** (first match wins): `--config <dir>` > environment `SAMEHANDS_CONFIG_DIR` > `config_root` in local `machine.toml` > `%APPDATA%\samehands\`. The user's folders come from `%APPDATA%` and `%LOCALAPPDATA%`; `%ProgramData%` stands for the folder that the registry of the machine names, whatever the variable says. Ubuntu and the Mac have folders of their own ([§0.4](#04-on-ubuntu-and-on-a-mac)).

**Write rule.** The elevated worker never writes in user folders. Everything under the config root and `%LOCALAPPDATA%\samehands\` is written only by Medium processes (the CLI in M1; settings app and toml_edit writers from M2).

### 2.3 How the elevated worker reads your files

The M1 worker reads the config with its High token under these rules (refusal = SH2008, error, file rejected):

| Check | Refused | Accepted |
|---|---|---|
| Reparse tag (opened with `FILE_FLAG_OPEN_REPARSE_POINT`) | name-surrogate tags: symlinks, junctions, mount points, WSL symlinks | cloud-file tags `(tag & ~0xF000) == 0x9000001A` (OneDrive, also when stored locally), WOF/dedup compression |
| Hard links | more than one | one |
| Size | over 1 MiB | ≤ 1 MiB |
| Cloud placeholder | cannot be hydrated by the High process | hydrated through a second normal open |

SH2008 fix-its: for a symlinked dotfiles setup, point `config_root` (or `SAMEHANDS_CONFIG_DIR`) at the real directory; for an OneDrive online-only file, mark the folder "Always keep on this device". The worker's diagnostics (tray, logs) carry file name, line, column and our own message only, never file text. The Medium CLI may show source snippets.

### 2.4 Built-in data layout

```text
data/
  defaults.toml                      [settings], [engine.windows], [safety] defaults
  keyboards/{apple,pc}.toml          [keyboard.<id>] (roles, windows_key, policy, detect, labels)
  profiles/win.toml                  [profile] "win": Windows shortcuts on a Mac (rows P...)
  profiles/mac.toml                  [profile] "mac" + every default binding (rows A.., B.., D.., E.., S.., KY.., W.., X.., V.., terminals' Ctrl+C)
  catalog/actions/{core,text,window,system,screenshot,browser,vscode,terminal}.toml   the action-id registry (§9)
  catalog/apps/core.toml             groups and app ids with per-OS matchers (§7)
  catalog/sessions.toml              alt_tab, win_space; super_tab, super_grave, super_space (linux); cmd_tab (macos)
  hosts/{windows,macos}.toml         reserved-chord facts, mask-key allow-list (§8.4)
```

CI loads every file under `data/` through `samehands-config` as built-in data and fails on any SH1xxx/SH2xxx/SH3xxx diagnostic of error or warning severity (info such as SH3003 for macOS-only apps is allowed). Every built-in row carries `source` URLs on the allow-listed domains; titles and notes are our own wording (`cargo xtask provenance`). The excerpts in this file omit most `source` fields; do not copy them into `data/` verbatim.

### 2.5 Editor support and machine writes

- M1: hand editing. Keep `#:schema ./.samehands.schema.json` as the first line of `samehands.toml` (a comment to TOML; Taplo's association directive once the schema ships).
- M2: one JSON Schema per file kind (generated, Draft 4 keyword subset for Taplo, drift-checked in CI); Medium tools edit through `toml_edit`, preserving comments, writing TOML 1.0 syntax only, never writing dotted keys (they use table headers such as `[bind."cmd+space".on.windows]`; a hand-written dotted-key table is extended with a sibling dotted key).

---

## 3. Schema reference

Types: `string`, `integer`, `bool`, `array`, `table`; `code` = a W3C key code from the key table (case-insensitive); `chord` = [§4](#4-chord-notation). **M** = the milestone in which the key takes effect; keys marked M2–M5 are parsed and validated now and stay inert until then ([§3.13](#313-keys-accepted-now-active-later)).

### 3.1 Top level

| Key | Type | Default | M | Notes |
|---|---|---|---|---|
| `version` | integer | required | M1 | schema major; missing or newer than supported → file rejected (SH2005) |
| `requires` | string, semver requirement (e.g. `">=0.4"`) | none | M1 | minimum app version; unmet → file rejected, its last-good kept (SH2006) |
| `[machine]` | `name` (string), `os` (`"windows"` \| `"macos"` \| `"linux"`) | — | M1 | machine overlays only; elsewhere, or `name` ≠ file stem, or `os` ≠ host → SH2010 (warning, file still loads) |
| `[defaults.apps]` | role (`terminal`, `browser`, `file_manager`, `editor`, `mail`) → app id | `{}` | M2 | validated now (unknown role SH2002, unknown app SH3003); used by `@terminal`-style launch targets |
| `[rows]` | `enable` (array of row ids), `disable` (array of row ids) | `{}` | M1 | switch built-in rows on or off by stable `id` without restating them; a disabled row is not a candidate (the next candidate wins); for one id the highest layer's verdict wins, and within one layer `disable` wins; unknown id → SH3020 |

Tables: `[profile]`, `[profile.unbound]`, `[settings]`, `[engine.<os>]`, `[safety]`, `[keyboard.<id>]` (+ `.roles.<conv>`, `.policy`, `.remap`, `.invisible`, `.labels`, `.host_fixups`), `[device."<id>"]`, `[bind]`, `[group.<id>]` (+ `.match`, `.unbound`, `.bind`), `[app.<id>]` (+ `.match`, `.unbound`, `.bind`), `[action."<id>"]` (+ `.impl.<os>`, `[[…scoped]]`), `[session.<name>]` (+ `.keys`). Built-in only: the `data/hosts/*.toml` tables ([§8.4](#84-reserved-chords-per-os)). An unknown top-level key → SH2002 (warning, did-you-mean).

### 3.2 `[profile]` and `[profile.unbound]`

| Key | Type | Default | M | Notes |
|---|---|---|---|---|
| `shortcuts` | `"mac"` \| `"windows"` | `"mac"` | M1 | the shortcuts the user is used to. `"windows"` translates nothing: every binding is checked but none is active, and all that is left is the keyboard map of `[keyboard.<id>.roles.win]` ([§3.6.5](#365-built-in-keyboard-data)). Another value keeps `mac` (SH2001) |
| `convention` | `"mac"` \| `"win"` | `"mac"` | M1 | default notation of triggers in this file; invalid → every binding in this file is disabled, everything else kept (SH2001) |
| `output_os` | `"macos"` \| `"windows"` \| `"linux"` | from `convention` (`mac` → `macos`, `win` → `windows`) | M1 | OS of unprefixed chords in binding values (`send`, `seq` chord steps); never used inside `impl.<os>`, `on.<os>` or a session with `os`; invalid → the file's bindings are disabled (SH2001) |
| `keyboard` | string (keyboard id) | `"apple"` | M1 | built in: `apple` and `pc`, any keyboard with Windows keys; a machine overlay may override |
| `disable_tags` | array of string | `[]` | M1 | drops every built-in row carrying one of these tags (e.g. `emacs`: the Emacs-style Control rows C01–C14f) |
| `id`, `title` | string | — | M1 | meaningful in built-in and (M2) imported profiles only |
| `unbound.cmd`, `.opt`, `.ctrl`, `.fn` | `"translate"` \| `"passthrough"` \| `"block"` \| `{ materialize = "<os>:<mods>" }` | `"translate"` | M1 | policy for chords no binding claims ([§5.6](#56-unbound-chords-fallback-table)); `materialize` names the complete output modifier set for that OS, e.g. `{ materialize = "windows:ctrl+shift" }`; a `materialize` for another OS is inactive on this host (the slot then uses `translate`). A built-in profile speaks only for its own shortcuts: that of `mac.toml` does not count with Windows shortcuts, and the other way round |
| `unbound.win` | `"passthrough"` \| `"block"` | `"passthrough"` | M1 | the Windows-key role; other values → SH2001 |
| `unbound.ambiguous` | `"block"` \| `"notify"` \| `"passthrough"` | `"block"` | M1 | any chord holding both Control and Cmd |

| `unbound."shift+cmd"`, `."opt+cmd"` … | as `unbound.cmd` | — | M1 | for exactly these modifiers together, before any of the keys above; at least two, without a side or a key |

Groups and apps take the same keys in `[group.<id>.unbound]` / `[app.<id>.unbound]`.

### 3.3 `[settings]`

| Key | Type | Default | M | Notes |
|---|---|---|---|---|
| `keys` | `"layout"` \| `"position"` | `"layout"` | M1 | default key matching ([§4.3](#43-key-matching-layout-or-position)) |
| `degraded_notice` | `"once"` \| `"always"` \| `"never"` | `"once"` | M1 | balloon for `unsupported = "notify"` and unmapped-chord bursts |
| `macro_max_steps` | integer | 64 | M1 | steps after nested actions are spliced |
| `macro_max_text` | integer | 4096 | M1 | UTF-16 units |
| `macro_max_wait_ms` | integer | 1000 | M1 | longest single `wait_ms` step (typing is held back while a script runs) |
| `macro_max_duration_ms` | integer | 3000 | M1 | sum of a script's waits |
| `apply_min_confidence` | `"exact"` \| `"catalog"` \| `"rule"` \| `"guess"` | `"rule"` | M2 | translator apply threshold ([§8.3](#83-the-m2-translator)) |
| `hide_mode` | `"minimize"` \| `"hide"` | `"minimize"` | M2 | `app.hide` strategy |

A macro over any `macro_max_*` limit is disabled (SH3016).

### 3.4 `[engine.windows]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `mask_vk` | integer 1–255, not 0x07 | `0xE8` | the "mask" key tapped before a bare Alt/Win/Shift release; 0x07 (Game Bar) and 0x00 rejected (SH2001); outside the unassigned-VK allow-list in `data/hosts/windows.toml` → SH9011 |
| `option_tap` | `"none"` \| `"alt"` | `"none"` | a lone Option tap when no `tap:opt`/`tap:ropt` binding applies |
| `mask_engine_releases` | bool | `true` | mask cases 1–3: Alt/Win/Shift releases the engine makes (injected ups, restored keys, hard release); `false` → SH9010 |
| `mask_bare_modifier_release` | bool | `true` | mask cases 4–6: bare Shift+Alt/Shift+Ctrl chords on role keys, bare Shift while a lazy role is held, and "consumed chords" (a Windows-key or lone-Shift release after the engine swallowed or acted on the chord's keys); `false` → SH9009 while input-language hotkeys are on |
| `foreign_injected` | `"pass"` \| `"translate"` | `"pass"` | other tools' injected input |
| `powertoys_kbm` | `"shadow"` \| `"active"` | `"shadow"` | while PowerToys Keyboard Manager is enabled with rows, start in Shadow (log only) unless forced. With `shortcuts = "windows"` always `active`: there is nothing to translate |
| `echo_timeout_min_ms` | integer | 50 | lost-echo write-off floor |

`[engine.linux]` has the same keys, except `mask_vk`, `foreign_injected`, `powertoys_kbm` and `echo_timeout_min_ms`, which are about Windows. `[engine.macos]` is accepted and does nothing. The panic chord's own mask tap is not a mask case and is never disabled.

### 3.5 `[safety]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `panic_chords` | array of arrays of codes (1–4 keys each; the last key triggers) | `[["ShiftLeft", "ShiftRight", "Escape"]]` | **physical** keys (key caps), checked on raw state after the premap, so a below-hook remap of a key does not move it out of the chord; press 1 = hard release + rehook, press 2 within `window_ms` = toggle pause |
| `second_press_pause` | bool | `true` | |
| `window_ms` | integer | 3000 | |
| `allow_no_panic_chord` | bool | `false` | required for an empty `panic_chords`; warned at every start (SH9008) |

Validated **per key**: an invalid key falls back to the lower layer's value (ultimately the built-in default) with a SH9xxx/SH2001 error, the valid keys stay, and the file is never rejected for it; an invalid `panic_chords` keeps the lower layer's chords. Chord rules (SH9002 unless noted): every key must reach the hook (not invisible, not remapped to `"none"`) and be distinguishable to the premap (not merged by SH6004); no proper prefix of a chord may be bound; a single-key chord is allowed only on a non-essential, non-modifier key (SH9012 warns: every press resets the keyboard and bindings on it never fire); more than 4 keys is refused; empty without `allow_no_panic_chord` → SH9001 and the default is restored.

### 3.6 `[keyboard.<id>]`

#### 3.6.1 Keys

| Key | Type | Default (`apple`; for `pc` see [§3.6.5](#365-built-in-keyboard-data)) | M | Notes |
|---|---|---|---|---|
| `name` | string | — | M1 | |
| `physical_layout` | `"ansi"` \| `"iso"` \| `"jis"` | `"ansi"` | M1 field; ISO/JIS M3 | |
| `windows_key` | code \| array of codes \| `"none"` | `"MetaRight"` | M1 | Windows host with Mac shortcuts only (ignored on macOS and with `shortcuts = "windows"`). Each named key gets the `win` role: passed through natively, Start on tap, every Windows shortcut native. `"none"` = `[]`. Changing it needs `scancode-map apply` + Restart in M1; until then each affected key keeps its applied role ([§3.6.4](#364-live-roles-until-the-restart)) |
| `below_hook` | `"auto"` \| `"off"` | `"auto"` | M1 | generate the Scancode Map, or never touch it (M1 engine then Inactive; M3 hook-only path) |
| `detect` | array of `{ usb_vid?, usb_pid?, bt_vid?, bt_pid?, usage = "keyboard" }`, each with `usb_vid` or `bt_vid` | see [§3.6.5](#365-built-in-keyboard-data) | M1 | setup hint only; Bluetooth Classic vendor is 0x004C |
| `altgr` | `"auto"` \| `"off"` | `"auto"` | M3 | the only AltGr knob |
| `[keyboard.<id>.roles.mac]` | code → `lcmd` `rcmd` `lopt` `ropt` `lctrl` `rctrl` `lshift` `rshift` `fn` `none`, or `{ role = "<role>", unsafe_ok = true }` | see [§3.6.5](#365-built-in-keyboard-data) | M1 | merged **per key** over lower layers; `"win"` rejected (SH3011, fix-it adds the key to `windows_key`); an essential key given a role it does not already have needs `unsafe_ok` (SH9005, then SH9004) |
| `[keyboard.<id>.roles.win]` | code → `lwin` `rwin` `lalt` `ralt` `lctrl` `rctrl` `lshift` `rshift` `none` | see [§3.6.5](#365-built-in-keyboard-data) | M1 | the Windows key each key is with `shortcuts = "windows"`; merged per key. A key without a row, or with `none`, is what it says |
| `[keyboard.<id>.policy]` | `option = "lazy" \| "native"`; `tap_timeout_ms` (integer, 0 = no limit); `cmd_scan = "ControlRight" \| "ControlLeft"` | `"native"`; `500`; `"ControlRight"` | M1 | Windows host. `option = "native"` lets Option pressed alone and Option+click through (masking prevents menu flashes); `"lazy"` holds Option back until a chord needs it. `cmd_scan` = the scan Cmd-role keys get below the hook (Restart in M1). Other roles' policies are derived ([§3.6.6](#366-derived-role-policies)) |
| `[keyboard.<id>.invisible]` | `windows = [codes]`, `macos = [codes]` | `windows = ["Fn"]` | M1 | keys with no scan code on that host; triggers using them → SH6003 |
| `[keyboard.<id>.labels]` | code → label | `NumLock = "clear"` | M1 | display only |
| `[[keyboard.<id>.host_fixups.windows]]` | `{ swap = [code, code] }` | none | M3 | ISO/JIS hardware corrections, not user remaps |
| `[keyboard.<id>.remap]` | code → code \| `"none"`, or `{ to = "<code>" \| "none", unsafe_ok?, only?, on.<os>? = { to?, disabled? }, note? }` | `{}` | M1 | physical key P behaves exactly like key `to`, including its role and Windows-key status; `"none"` disables P; merged per source key; `P = "P"` removes a lower layer's entry. M1 realizes it below the hook (Restart); M3 at hook level. Targets are validated per host (unknown or invisible target → SH3001/SH6003) |

**Role `none`.** The key has no Same Hands role: no map entry is generated for it, it produces its own key, and chord matching ignores it (a modifier key with role `none` still acts as its host modifier at the OS, but bindings never see it held). To disable a key entirely, use `[keyboard.<id>.remap] <code> = "none"`.

#### 3.6.2 Remap guardrails

- Swaps are legal: CapsLock ↔ Escape needs no acknowledgement because a key still produces Escape.
- A remap whose source is an essential key and that leaves no key producing that function (including the last Escape) needs `unsafe_ok = true` (SH9003, then SH9004). Panic chords name physical keys, so they keep working.
- Refused outright (SH9006): no key producing Shift; an unreachable panic chord (SH9002); a Cmd-role key producing Win.
- A target of `MetaLeft`/`MetaRight` is allowed from any key; the source takes that key's role (a Windows key or Cmd), so it can never be a Cmd-role key producing Win.
- A target that another physical key already produces makes the two keys indistinguishable to the OS and to the premap (SH6004); if one of them is in a panic chord, that chord is refused (SH9002). Pick a target no key produces (e.g. F20–F24 on this keyboard) when the source must stay identifiable.

#### 3.6.3 The generated below-hook map

This section is about Windows; elsewhere the engine moves the keys itself ([§0.4](#04-on-ubuntu-and-on-a-mac)). The compiler computes the **desired** Scancode Map (`HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layout\Scancode Map`, REG_BINARY) from the keyboard settings; `samehands scancode-map apply` (self-elevating) writes it after a journal entry and, at the start of each apply cycle, the backup `scancode-map-original.reg`, and it takes effect after a real **Restart** (not Shut down). `samehands scancode-map remove` restores the journaled original; without a journal that records an applied value it touches only a map whose entries equal the generated one, unless `--force` is given. Nobody hand-writes map bytes.

**Generator rules** (applied in order; entries are emitted in rule order, then by source scan, and compared with the active map as an unordered set of (source → target) pairs):

1. **Remap first.** `[remap] P = "T"` makes P behave exactly like T: P takes T's role, T's Windows-key status and T's realization below. `P = "none"` → target `00 00`.
2. Every key whose effective role is `cmd`, except a Windows key, → the `cmd_scan` scan: `ControlRight` (E0 1D, default; Apple laptops and compact keyboards have no Right Control, so the premap can tell Cmd from Control; on Apple keyboards with a number pad the Right Control key acts as Cmd too) or `ControlLeft` (00 1D, for apps that treat Right Ctrl specially, e.g. VirtualBox's Host key). With `ControlLeft`, physical Control stays distinct only if it is given the `rctrl` role (rule 4); otherwise Cmd and Control share 00 1D (SH6004) and the shared scan reads as Control. Only a Ctrl scan is offered, because only a Ctrl scan keeps "Cmd degrades to Ctrl when the engine is off". `ControlRight = "none"` in the roles table asks for a plain Right Control key: while a Cmd key uses E0 1D, Right Control goes to 00 76 (F24) and the engine presses Right Ctrl for it, so it does nothing while the engine is not running.
3. Every Windows key that is not already `MetaLeft`/`MetaRight` → E0 5B (Left Win); `MetaLeft`/`MetaRight` keep their own scan.
4. Every key given a role whose host modifier it does not already produce → that modifier's scan by side (`lopt`/`ropt` → 00 38 / E0 38, `lctrl`/`rctrl` → 00 1D / E0 1D, `lshift`/`rshift` → 00 2A / 00 36). Such a key shares its scan with the real modifier key (or with the other Cmd key): SH6004 warns that sided triggers merge and that releasing either key releases the modifier while the other is held (fixed on the M3 hook-level path). With `shortcuts = "windows"` the table is `roles.win`, `lwin`/`rwin` → E0 5B / E0 5C, and rules 2 and 3 do not apply; the map does all the work, and no key has a role in the engine.
5. Remapped keys whose target has no role → the target's scan.
6. Foreign entries for keys we do not touch are preserved (merge); a conflicting foreign entry refuses the apply with an explanation.
7. Guardrails (SH9006, apply refused): no key produces Shift; a panic chord becomes unreachable; a Cmd-role key would produce E0 5B/E0 5C (only a merged foreign entry can cause this).

**Map bytes for common settings** (header 8 zero bytes, count = entries + 1, one little-endian DWORD per entry with the new scan in the low word and the original scan in the high word, zero terminator):

| Setting | Entries | Bytes |
|---|---|---|
| default (`windows_key = "MetaRight"`) | Left Cmd → Right Ctrl | `00000000 00000000 02000000 1DE05BE0 00000000` |
| `windows_key = "none"` (Right Cmd is a Cmd too) | + Right Cmd → Right Ctrl (both Cmd keys share E0 1D, SH6004) | `00000000 00000000 03000000 1DE05BE0 1DE05CE0 00000000` |
| `windows_key = "AltRight"` | both Cmd → Right Ctrl, Right Option → Left Win | `00000000 00000000 04000000 1DE05BE0 1DE05CE0 5BE038E0 00000000` |
| `windows_key = ["MetaRight", "CapsLock"]` | default + CapsLock → Left Win | `00000000 00000000 03000000 1DE05BE0 5BE03A00 00000000` |
| default + `ControlRight = "none"` | + Right Control → F24 | `00000000 00000000 03000000 1DE05BE0 76001DE0 00000000` |
| default + `CapsLock = "lctrl"` role | + CapsLock → Left Ctrl (SH6004) | `00000000 00000000 03000000 1DE05BE0 1D003A00 00000000` |
| default + remap swap CapsLock ↔ Escape | + Escape → CapsLock, CapsLock → Escape | `00000000 00000000 04000000 1DE05BE0 3A000100 01003A00 00000000` |
| `cmd_scan = "ControlLeft"` + `ControlLeft = "rctrl"` | Left Cmd → Left Ctrl, Control → Right Ctrl | `00000000 00000000 03000000 1D005BE0 1DE01D00 00000000` |
| `shortcuts = "windows"` | Option ↔ Cmd on both sides: Option is Win, Cmd is Alt | `00000000 00000000 05000000 5BE03800 5CE038E0 38005BE0 38E05CE0 00000000` |
| `shortcuts = "windows"`, every key as printed | none | no map: the value is removed |
| `keyboard = "pc"` | Left Alt → Right Ctrl, Left Win → Left Alt | `00000000 00000000 03000000 1DE03800 38005BE0 00000000` |
| `keyboard = "pc"`, every key as printed | Left Win → Right Ctrl | `00000000 00000000 02000000 1DE05BE0 00000000` |
| `keyboard = "pc"` + `shortcuts = "windows"` | none | no map: the value is removed |

**Engine gate.** If some key has the Cmd role and the active map realizes the Cmd role for none of them (before the first Restart after `apply`, after a Shut down, after a runtime demotion), the engine passes everything through (SH6013, tray "Restart required"). A configuration with no Cmd-role key at all runs Active without a map.

#### 3.6.4 Live roles until the Restart

While the desired map differs from the active one (SH6011 shows the bytes), the compiler gives each physical key its **live role**: the desired role if the key's desired realization already equals what it produces under the active map, otherwise its **applied role**, implied by what it actually produces:

| Produces under the active map | Applied role |
|---|---|
| the `cmd_scan` scan (E0 1D by default) via an entry | Cmd |
| E0 5B / E0 5C (entry or no entry) | Win |
| 00 38 / E0 38 via an entry, or a native Alt | Option |
| the other Ctrl scan via an entry, or a native Ctrl | Control |
| 00 2A / 00 36 | Shift |
| `00 00` | disabled |
| any other target | that target key's role (often none) |

Consequences, all named by SH6011 ("Right Cmd keeps acting as the Windows key until you Restart"): after `windows_key = "MetaRight"` → `"none"`, Right Cmd still arrives as Right Win and keeps the Win role (unbound Right Cmd+X = Win+X, Right Cmd+L locks, a tap opens Start); after adding `"CapsLock"` to `windows_key`, CapsLock stays CapsLock. Roles, policies, reachability and the premap are always computed from one consistent picture, so a Cmd-role key can never produce Win.

#### 3.6.5 Built-in keyboard data

```toml
# kind: builtin
# data/keyboards/apple.toml  (built-in; same schema as [keyboard.<id>] in samehands.toml)
version = 1

[keyboard.apple]
name            = "Apple keyboard (Magic Keyboard, MacBook)"
physical_layout = "ansi"                  # ansi (M1) | iso | jis (M3)
windows_key     = "MetaRight"             # key(s) that stay real Windows keys, or "none"
below_hook      = "auto"                  # generate the Scancode Map from roles + windows_key + remap
detect = [
  { usb_vid = 0x05AC, usb_pid = 0x026C, usage = "keyboard" },
  { bt_vid = 0x004C, bt_pid = 0x026C, usage = "keyboard" },
]

[keyboard.apple.roles.mac]                # physical key -> logical role (Mac conventions)
MetaLeft   = "lcmd"
MetaRight  = "rcmd"                       # replaced by the Windows-key role while windows_key names it
AltLeft    = "lopt"
AltRight   = "ropt"
ControlLeft = "lctrl"                     # no ControlRight row: Apple keyboards have none, and under the
                                          # default map hardware Right Ctrl IS Left Cmd
ShiftLeft  = "lshift"
ShiftRight = "rshift"
Fn         = "fn"

[keyboard.apple.roles.win]                # physical key -> Windows key (Windows shortcuts): Ctrl, Win and Alt
AltLeft    = "lwin"                       # where a Windows keyboard has them. A key without a row, or with
MetaLeft   = "lalt"                       # "none", is what it says.
MetaRight  = "ralt"
AltRight   = "rwin"

[keyboard.apple.policy]
option         = "native"
tap_timeout_ms = 500
cmd_scan       = "ControlRight"          # the Ctrl key that ⌘ becomes; not on a Mac

[keyboard.apple.remap]                    # empty by default

[keyboard.apple.invisible]
windows = ["Fn"]                          # no Windows scan code without a vendor driver

[keyboard.apple.labels]
NumLock = "clear"
```

Any keyboard with Windows keys is `pc`. It needs no `detect`: the user picks it.

```toml
# kind: builtin
# data/keyboards/pc.toml  (built-in; same schema as [keyboard.<id>] in samehands.toml)
version = 1

[keyboard.pc]
name            = "Windows keyboard"
physical_layout = "ansi"
windows_key     = "MetaRight"             # stays what it is, and so does every other key on the right

[keyboard.pc.roles.mac]                   # Mac shortcuts: ⌃ ⌥ ⌘ in the places of a Mac keyboard
MetaLeft    = "lopt"                      # The keyboard's own layout, with ⌘ on the Windows key:
AltLeft     = "lcmd"                      # MetaLeft = "lcmd", AltLeft = "lopt"
AltRight    = "ropt"                      # types characters in many languages (AltGr)
ControlLeft = "lctrl"
ShiftLeft   = "lshift"
ShiftRight  = "rshift"

[keyboard.pc.roles.win]                   # Windows shortcuts: every key is what it says

[keyboard.pc.policy]                      # as for the Apple keyboard
option         = "native"
tap_timeout_ms = 500
cmd_scan       = "ControlRight"          # the Ctrl key that ⌘ becomes; not on a Mac
```

**Two layouts.** On a keyboard made for the other system, ⌘ and ⌥ (or the Windows key and Alt) can be in two places. The built-in rows copy the layout the shortcuts come from. The other choice on the Setup page keeps the keyboard's own, where every key is what is printed on it. It writes these rows, and choosing the first one again removes them:

| Keyboard, shortcuts | Table | Rows |
|---|---|---|
| `pc`, `mac` | `[keyboard.pc.roles.mac]` | `MetaLeft = "lcmd"`, `AltLeft = "lopt"` |
| `apple`, `windows` | `[keyboard.apple.roles.win]` | `MetaLeft = "lwin"`, `AltLeft = "lalt"`, `MetaRight = "rwin"`, `AltRight = "ralt"` |

A key that becomes ⌘ this way is taken out of `windows_key`; if that leaves none, `MetaRight` is the Windows key. The Setup page does not offer the last ⌘ key as the Windows key.

#### 3.6.6 Derived role policies

Policies are not settings (except `option`); stage 11 derives them per host from live roles and HostFacts. M1 values on Windows with the default map:

| Role | Default key(s) | Arrives at the hook as | Policy |
|---|---|---|---|
| Cmd | Left Cmd (+ Right Cmd if it is not a Windows key and the active map realizes it) | E0 1D Right Ctrl | Native: unbound Cmd+X, Cmd+click, Cmd+drag pass natively as Ctrl; bound chords use suppress/restore |
| Option | Left/Right Option | Left/Right Alt | Native (default) or Lazy (`option = "lazy"`) |
| Control | Control | Left Ctrl | Native |
| Shift | Shift keys | Shift | Native |
| Win | `windows_key` keys | E0 5C Right Win | Native passthrough; with a lazy Option held, passthrough materializes Alt (Right Cmd+Option+D = Win+Alt+D) |
| Fn | Fn | nothing | invisible (SH6003) |

#### 3.6.7 One keyboard: `[device."<id>"]`

`[keyboard.<id>]` is a kind of keyboard; `[device."…"]` is one that you own. Where a system says which keyboard a key comes from, Same Hands can leave a keyboard alone:

```toml
version = 1

[device."1a2b:3c4d"]
name    = "Built-in keyboard"
enabled = false
```

| Key | Type | Default | M | Notes |
|---|---|---|---|---|
| the id | string | — | M1 | maker and product, as `lsusb` prints them, in any case; for a keyboard without these numbers, the name the system has for it. It is the same in another port and after a restart. Two keyboards of one model have one id: they are on or off together. A keyboard with another id over Bluetooth than by cable counts as two |
| `name` | string | — | M1 | for whoever reads the file |
| `enabled` | bool | `true` | M1 | `false`: every key of it goes where it would go without Same Hands. About one keyboard the highest layer that says something counts |

Only Ubuntu can do this. On Windows and on a Mac the entry is kept and does nothing (SH6015): Windows says which keyboard a key came from only after Same Hands had to decide about it ([why](design.md#12-non-goals)). The settings app shows the choice only where it works, and only with several keyboards connected, or if the only one is left out.

### 3.7 Bindings

**Scopes:** `[bind]` (global), `[group.<id>.bind]` (group), `[app.<id>.bind]` (app). The key is a trigger string ([§4](#4-chord-notation)), quoted. A long entry may use the table form `[bind."cmd+space"]`.

**Value forms** (exactly one per entry; zero or several → SH2009, entry dropped):

| Form | Meaning | M1 behaviour |
|---|---|---|
| `"<action id>"` | semantic action | lowered per host from the catalog |
| `"unbind"` | no binding here | the chord falls to the unbound policy ([§6](#6-only-onos-unbind-block-passthrough-send-exact-semantics)) |
| `"block"` | swallow | nothing reaches the OS |
| `"passthrough"` | the OS sees exactly the physical chord | `Native`, or `Materialize` while a lazy role (Option) is held |
| `{ action = "<id>", args = { … } }` | action with arguments | as the string form |
| `{ action = "unbind" \| "block" \| "passthrough" }` | reserved word in table form | lets the row carry `id`, `note`, `protect`, `only`, `on.<os>` |
| `{ send = "<os>:<chord>", translate = "auto" \| "rule" \| "same" \| "none", from = "<machine>" }` | a native chord of one OS | active when `<os>` is the host; otherwise inactive (SH5007) until M2 translates it |
| `{ seq = [ "<os>:<chord>" \| { action = "<id>" } \| { text = "…" } \| { wait_ms = n } ] }` | macro | chord steps are native chords like `send` (unprefixed = `profile.output_os`, i.e. macOS in a mac file: write `windows:` for Windows steps); action, text and wait steps are portable; waits capped |
| `{ text = "…" }` | text snippet | typed as Unicode with every OS-visible modifier released first; `\n` = Enter tap, `\t` = Tab tap; inactive on Ubuntu (SH5007) |
| `{ launch = … }`, `{ open = … }`, `{ run = …, run_on = { … } }` | launch app / open URI / run command | entry disabled (SH3015) until M2 (per-machine trust) |
| `{ menu = "…" }` | macOS menu item | stored and validated; inactive everywhere (SH5007) |

**Common fields:**

| Field | Type | Default | Notes |
|---|---|---|---|
| `only` | array of OS | all | the binding exists only on these hosts |
| `on.<os>` | table: `trigger?`, one value form?, `disabled?` | — | per-OS override applied before ranking ([§6](#6-only-onos-unbind-block-passthrough-send-exact-semantics)); naming an OS excluded by `only` → SH2004 (override ignored) |
| `enabled` | bool | `true` | `false` = not a candidate anywhere |
| `tags` | array of string | `[]` | filtered by `profile.disable_tags` |
| `id` | string | — | stable row id (built-in rows; starter rows such as `U05a`); used by `[rows]`, `explain`, goldens |
| `note` | string | — | |
| `repeat` | `"repeat"` \| `"once"` | from the action's `kind` | `repeat` → native typematic repeat; `once` → fires once per press |
| `keys` | `"layout"` \| `"position"` | `settings.keys` | per-binding matching override |
| `unsafe_ok` | bool | `false` | acknowledges SH9003 for this entry (SH9004 then warns at every load) |
| `protect` | bool | `false` | built-in only (SH3013 elsewhere): the row competes in tier 2 |
| `source` | array of URL | — | built-in only |
| `when` | — | — | **reserved** for focus conditions (M3): present → entry disabled (SH2003) |

An unknown key inside a binding or `on.<os>` table disables the entry (fail-closed, SH2003): an older build must never ignore a newer restricting key and thereby widen a binding.

### 3.8 Groups and apps

`[group.<id>]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `title` | string | — | |
| `priority` | integer | 0 | higher first in the context chain; ties by declaration order |
| `mode` | `"active"` \| `"raw"` \| `"off"` | `"active"` | `raw`: every event passes untranslated (remote desktops, VMs); `off`: the engine hard-releases and unhooks while a member is in front (games) |
| `traits` | array: `"terminal"`, `"literal_ctrl"` | `[]` | `terminal`: `applies_in = "gui"` actions have no impl here ([§5.8](#58-terminals-and-applies_in)); `literal_ctrl`: translator rule (M2). Unknown trait → SH2002, ignored |
| `add` | array of app ids | `[]` | union across layers |
| `exclude` | array of app ids | `[]` | removes members after all unions |
| `[group.<id>.match]` | matcher table per OS | none | any matching window joins the group |
| `[group.<id>.unbound]` | slot policies | inherit | as `[profile.unbound]` |
| `[group.<id>.bind]` | bindings | — | |

`[app.<id>]`

| Key | Type | Default | Notes |
|---|---|---|---|
| `name` | string | — | |
| `enabled` | boolean | `true` | `false`: as if nobody had described the app. Its matcher, groups and bindings wait in the file; the last layer that says something wins. The switch on the settings app's Terminals page |
| `groups` | array of group ids | `[]` | union across layers |
| `mode` | as groups | inherit | an app mode beats its groups' |
| `[app.<id>.match]` | matcher table per OS | none | app identity ([§7](#7-cross-os-app-identity)) |
| `[app.<id>.unbound]` | slot policies | inherit | |
| `[app.<id>.bind]` | bindings | — | |
| `[app.<id>.launch]`, `shell_family`, `quit_strategy`, `group_with_parent`, `office_build` | — | — | M2 attributes (accepted now) |

### 3.9 Actions

`[action."<id>"]`

| Field | Type | Default | Overridable by user/machine | Notes |
|---|---|---|---|---|
| `title`, `category` | string | — | yes | |
| `kind` | `"oneshot"` \| `"repeat"` \| `"modal"` | `"oneshot"` | yes | `repeat` → native key repeat; `modal` = held session |
| `fire_on` | `"press"` \| `"release_all"` | `"press"` | yes | `release_all`: fire when every key of the chord is up (lock, sleep) |
| `applies_in` | `"all"` \| `"gui"` | `"all"` | yes | `gui`: no implementation in `terminal` contexts unless a scoped impl exists |
| `with_shift` | action id | — | yes | auto-bound to the shifted trigger unless that chord is bound (a synthesized candidate ranking just below explicit ones of the same tier, scope and layer) |
| `impl.<os>` | impl table | — | yes (per OS) | how it runs on that host |
| `[[action."<id>".scoped]]` | `scope = "group:<id>" \| "app:<id>"`, or a list of them; `impl.<os>` | — | added (user entries rank first) | per-app/per-group impl |
| `app` | app id | — | **no** (SH3013) | app-scoped actions |
| `aliases` | array of ids | — | **no** | old spellings (SH3005 when used) |
| `source` | array of URL | — | **no** | built-in provenance |
| `terminal_safe` | bool | `false` | **no** | built-in acknowledgement of the terminal lint |

**Impl forms:**

| Form | Meaning | Hosts |
|---|---|---|
| `{ chord = "<chord>" }` | host-native chord (impl tables use `chord`; `send` in an impl → SH2002) | all |
| `{ seq = [ … ] }` | steps as in bindings; chord steps are native to `<os>` (a prefix naming another OS → SH3012) | all |
| `{ builtin = "<name>", args = { … } }` | a runtime `Call` ([§9.2](#92-built-in-functions)) | per host |
| `{ session = "<name>" }` | held session ([§3.10](#310-sessions)) | the session's `os` |
| `{ symbolic_hotkey = n }` | the Mac's shortcut with this number in its settings, as a new Mac has it | macOS |
| `{ os_setting = "…" }` | whatever the OS or a tool is configured to | M2 |
| `{ launch = … }` / `{ uri = … }` | — | M2 |
| `{ unsupported = "notify" \| "block" \| "passthrough" \| "<action id>", hint = "<id>" }` | no implementation on this host | all |

**Per-impl fields:** `fidelity` (`"exact"` default, `"close"`, `"approximate"`; `samehands explain` prints the fidelity of the impl that realizes the winning action at the end of its `impl` line, [§12](#12-cli-commands-that-read-the-configuration)), `min_os` (`"windows>=22000"`, `"macos>=26"`), `context_dependent` (bool; lifts through it are guesses, M2), `verified` (bool, default `false`: checked on a real host of that OS; parsed and kept in M1, shown by later tools).

**New actions in user and machine layers:** `user.<name>` (any action of your own) and `<app id>:<command>` (an app command the catalog lacks, e.g. `vscode:workbench.action.toggleZenMode`; the app is implied by the prefix, an explicit `app` must match it). Both take `title`, `kind`, `fire_on`, `applies_in`, `impl.<os>`, `scoped`. A binding to an app-scoped id that no layer defines is **not** a typo: SH3021 (info), the binding stays inert and is activated later by a definition or the M2 app-side binding, without migration. Unknown global or `user.*` ids → SH3002 (entry skipped).

Catalog excerpt (the full M1 registry is [§9](#9-action-id-registry)):

```toml
# kind: builtin
# data/catalog/actions/core.toml  (excerpt)
version = 1

[action."edit.copy"]
title    = "Copy"
category = "edit"
kind     = "repeat"
impl.macos   = { chord = "cmd+c" }
impl.windows = { chord = "ctrl+c", verified = true }

[[action."edit.copy".scoped]]
scope        = "group:terminals"
impl.windows = { chord = "ctrl+insert", fidelity = "close" }   # T01g: never Ctrl+C (SIGINT) in any terminal

[[action."edit.copy".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+insert" }                         # T01

[action."format.bold"]
title      = "Bold"
category   = "format"
applies_in = "gui"
impl.macos   = { chord = "cmd+b" }
impl.windows = { chord = "ctrl+b" }

[action."system.lock_screen"]
title    = "Lock screen"
category = "system"
fire_on  = "release_all"
aliases  = ["system.lock"]
impl.macos   = { chord = "ctrl+cmd+q" }
impl.windows = { builtin = "lock" }                              # an injected Win+L never locks

[action."window.minimize"]
title    = "Minimize window"
category = "window"
impl.macos   = { chord = "cmd+m" }
impl.windows = { builtin = "syscommand", args = { command = "minimize" } }

[action."input.switch_language"]
title    = "Switch input language"
category = "input"
kind     = "modal"
aliases  = ["input.next_source"]
impl.macos   = { symbolic_hotkey = 61 }
impl.windows = { session = "win_space" }

[action."desktop.new_space"]
title    = "New desktop"
category = "desktop"
impl.macos   = { unsupported = "notify" }
impl.windows = { chord = "win+ctrl+d" }
```

### 3.10 Sessions

`[session.<name>]`: `os`, `hold` (any output modifier set for that OS: `"alt"`, `"win"`, `"ctrl"`, `"win+ctrl"`, `"ctrl+shift"`), `start` (output key or chord; Shift physically held makes it the reversed form), `release_owner` (release the trigger's OS-visible modifier first: Cmd = Right Ctrl, so Cmd+Tab never becomes Ctrl+Alt+Tab), `mask_bare_shift`, `max_duration_ms` (default 30000), `other_key` (M1: `"end_then_dispatch"` only; an unlisted Escape ends the session and goes no further), `[session.<name>.keys]` (key name → effect). All chords in a session with `os` are native to that OS.

Key effects: `"tap:<chord>"` (autorepeat taps again, so holding Tab keeps cycling), `"tap_once:<chord>"` (taps once per press; autorepeat taps nothing, for keys that act on the highlighted item such as Delete), `"tap_end:<chord>"`, `"end"`, `"pass"`, `"swallow"` (the key does nothing, its repeats and release included, and the session stays open), `"remove"` (deletes an inherited key; it then behaves as `other_key`). A user table merges per field over the built-in one, and `.keys` merges per key. At most 12 keys after merging (SH3019; the session keeps the lower layer's keys). New sessions in user/machine layers need `os`, `hold` and `start`, and are used with `impl.<os> = { session = "<name>" }`.

```toml
# kind: builtin
# data/catalog/sessions.toml -- held-modifier sessions used by D01/D02/D03 (Cmd+Tab) and E10/E10b/E12 (Cmd+Space).
# Users override any field, add or "remove" keys, or define sessions of their own in samehands.toml.
version = 1

[session.alt_tab]
os              = "windows"
hold            = "alt"                   # held while the trigger's roles stay down
start           = "tab"                   # first tap; with native Shift held it is Shift+Tab (reverse)
release_owner   = true                    # release Cmd's Right Ctrl first, so Windows never sees Ctrl+Alt+Tab
mask_bare_shift = true                    # a bare Shift tap inside the session is masked (Left Alt+Shift hotkey)
max_duration_ms = 30000
other_key       = "end_then_dispatch"     # any unlisted key ends the session, then is processed normally

[session.alt_tab.keys]                    # D03
tab    = "tap:tab"
grave  = "tap:shift+tab"
left   = "pass"
right  = "pass"
up     = "pass"
down   = "pass"
escape = "tap_end:escape"
enter  = "end"
# Cmd+Tab, then Q or H (on the Mac: quit or hide the highlighted app). Unlisted, they would end the session and run
# quit_app or hide_app at once, on whatever window Windows has in front before the switch completes.
q      = "swallow"                        # Q does nothing and the switcher stays open. Delete would make Windows'
                                          # switcher close the highlighted window itself, past the guards Cmd+Q has
                                          # (it would end a console's programs without a prompt, or cancel a copy).
                                          # A guarded quit of the highlighted app needs the engine to hold the call
                                          # until the switch completes (open item); tap_once:delete is the opt-in.
h      = "swallow"                        # Windows has no hide: H does nothing and the switcher stays open

[session.win_space]
os              = "windows"
hold            = "win"
start           = "space"                 # with native Shift held: Win+Shift+Space (backward)
release_owner   = true
mask_bare_shift = true
max_duration_ms = 30000
other_key       = "end_then_dispatch"     # Cmd+Space then C must never become Win+C

[session.win_space.keys]
space = "tap:space"
```

### 3.11 Local state: `machine.toml`

| Key | Type | Notes |
|---|---|---|
| `version` | integer | 1 |
| `machine_id` | string (UUID) | generated by `setup` |
| `overlay` | string | selects `<config root>/machines/<overlay>.toml`; absent → no machine layer; named but missing → a note in `check`, not an error |
| `config_root` | string (path) | the config-root pointer (lookup step 3) |
| `[shell]` | table | M2 UI preferences |

### 3.12 Built-in-only host facts

`data/hosts/<os>.toml` holds OS facts, not preferences; a wrong row is a data bug fixed in `data/` (every row carries `verified`). Format in [§8.4](#84-reserved-chords-per-os).

### 3.13 Keys accepted now, active later

M1 parses and validates every key already specified for the M2–M5 features, so "nothing migrates" when they arrive. None of them raises SH2002. Keys that a later milestone still has to specify (listed in [§14](#14-additions-to-the-contracts-and-open-items)) arrive as new optional keys, which is an additive change.

| Key | Accepted in M1 as | Active from |
|---|---|---|
| `send = "macos:…"`, `from`, `translate` | validated; inactive on Windows (SH5007) unless `on.windows` supplies an output | M2 (translator) |
| `{ menu }` | validated; inactive | M5 |
| `[defaults.apps]` | validated | M2 |
| `launch`, `open`, `run`, `run_on` | validated; entry disabled (SH3015) | M2 |
| `[machine]` | validated | M1 (overlay sanity) / M5 (sync) |
| `settings.apply_min_confidence`, `settings.hide_mode` | validated | M2 |
| `altgr`, `host_fixups` | validated | M3 |
| `when` | reserved: entry disabled (SH2003) | M3 |
| app attributes `shell_family`, `quit_strategy`, `group_with_parent`, `office_build`, `[app.*.launch]` | validated | M2 |

---

## 4. Chord notation

### 4.1 Grammar

```ebnf
trigger_str = [ conv ":" ] ( chord | tap ) ;       (* "mac:shift+cmd+k"; "tap:ropt" *)
output_str  = [ os ":" ] chord ;                   (* "windows:win+shift+s"; "macos:shift+opt+down" *)
conv        = "mac" | "win" ;
os          = "macos" | "windows" | "linux" | "mac" | "win" ;   (* mac:/win: on outputs are aliases, SH3007 *)
chord       = { modifier "+" } key ;               (* v1: exactly one non-modifier key *)
tap         = "tap:" modifier ;                    (* lone tap of a role key: "tap:opt", "tap:ropt", "tap:win" *)
modifier    = [ "l" | "r" ] base_mod ;
base_mod    = "cmd" | "opt" | "alt" | "ctrl" | "shift" | "fn" | "win" | "super" | "meta" | "⌘" | "⌥" | "⌃" | "⇧" ;
key         = w3c_code | alias | letter | digit | punct ;
w3c_code    = (* any W3C `code` in the generated key table, case-insensitive: "KeyK", "NumpadEqual", "F13" ... *) ;
alias       = "f1".."f24" | "space" | "tab" | "enter" | "return" | "numpadenter" | "backspace" | "delete"
            | "forwarddelete" | "escape" | "esc" | "home" | "end" | "pageup" | "pagedown" | "left" | "right"
            | "up" | "down" | "insert" | "printscreen" | "capslock" | "contextmenu" | "numlock"
            | "numpad0".."numpad9" | "numpadadd" | "numpadsubtract" | "numpadmultiply" | "numpaddivide"
            | "numpaddecimal" | "numpadequal" | "pause" | "scrolllock" | "intlbackslash" | "lang1" | "lang2"
            | "volumeup" | "volumedown" | "mute" | "playpause" | "nexttrack" | "prevtrack" | "stop" | "sleep"
            | "backslash" | "quote" | "grave" | "period" | "comma" | "semicolon" | "slash" | "minus" | "equal" ;
punct       = "`" | "-" | "=" | "[" | "]" | ";" | "," | "." | "/" ;
```

### 4.2 Rules

- **Conventions.** In `mac`, `win` (unsided only) is the Windows-key role (Windows host only; SH6005 elsewhere), `alt` reads as `opt`, and `super`/`meta` are rejected (SH3001: "did you mean `cmd` or `win`?"). In `win`, `win`/`super`/`meta` (sided forms allowed) is the Win key, `opt` reads as `alt`, and `cmd` or `fn` is an error. The prefix defaults to the file's `profile.convention`.
- **Output prefixes.** An unprefixed output belongs to `profile.output_os`, except inside `impl.<os>`, `on.<os>` and a session with `os`, where every chord is native to that OS (a prefix is optional there and must name that OS; another OS → SH3012). Remap targets are W3C codes and OS-neutral.
- **Keys.** Any W3C code from the key table is accepted; short names are aliases of codes. Unknown name → SH3001 with a did-you-mean. `delete` is forward delete everywhere; a bare `delete` in a `mac` chord raises SH3006 ("did you mean `backspace`?"). `return` = `enter`. `+` cannot be a key: write `shift+equal` or `numpadadd`.
- **Case and order.** Case-insensitive; any modifier order; a duplicated modifier is an error (SH3001). Canonical write order: mac `fn+ctrl+opt+shift+cmd+key`, win `win+ctrl+alt+shift+key`. Two spellings of the same chord in the same scope, layer and OS → SH4001.
- **Sides.** `lcmd+k` requires the left Cmd; `cmd+k` accepts either. Sided and unsided rows for one chord are separate winners and the sided one is tried first (SH4004 info).
- **Taps.** `tap:<modifier>` binds a lone tap of a role key (down and up with no other key between, within `tap_timeout_ms`). Any value form and any scope. Honoured in M1 for Option (nothing else reaches the OS), the Windows key (its release is masked, so Start does not open) and Cmd/Control/Shift (native: the tap itself still reaches the OS and the binding runs after it). An unsided `tap:opt` fills both Option sides; a sided `tap:ropt` is tried first on its side. `tap:fn` is unreachable on this keyboard (SH6003). A held-session action on a tap runs one cycle (`"tap:ropt" = "input.switch_language"` = one Win+Space).

### 4.3 Key matching: layout or position

Today every key matches by its position on a US keyboard, and `keys` is read but changes nothing. What is planned: letters and digits match by layout (Windows: the layout-resolved virtual key; macOS: the Command-layer character). Punctuation matches by layout when the character is on the base or Shift level of the active layout, otherwise by position with a diagnostic (non-US layouts: M3). Named keys (arrows, F-keys, Backspace, …) are positional. Per binding, `keys = "layout" | "position"` overrides. With a US layout (Microsoft Pinyin uses it as well) both agree.

---

## 5. Merge, precedence and scopes

### 5.1 Merging layers

Layers merge in order builtin < imported (M2) < user < machine. What "merge" means depends on the table:

| Table | Rule |
|---|---|
| `[profile]`, `[profile.unbound]`, `[settings]`, `[engine.<os>]`, `[safety]`, `[keyboard.<id>]` scalars, `[keyboard.<id>.policy]`, group/app `unbound` | per key; higher layer wins; an invalid value falls back to the lower layer's value (SH2001 / SH9xxx), never rejecting the file |
| `[keyboard.<id>.roles.<conv>]` | per key; `"none"` removes a role |
| `[keyboard.<id>.remap]` | per source key; `P = "P"` removes a lower layer's entry |
| `windows_key`, `detect`, `invisible.<os>` | the whole value is replaced |
| bindings (`[bind]`, `[group.*.bind]`, `[app.*.bind]`) | **not merged**: every entry of every layer is a candidate, ranked ([§5.3](#53-rank)) |
| `[group.<id>]`, `[app.<id>]` scalars (`title`, `priority`, `mode`, `name`, `traits`) | per field |
| group `add`, app `groups` | union; then `exclude` removes |
| `[app.<id>.match].<os>` | **replaced** per OS key (an app has one identity) |
| `[group.<id>.match].<os>` | **unioned** across layers (built-in groups ship no matchers) |
| `[action."<id>"]` | per field; `impl.<os>` replaced per OS; `scoped` entries appended (user/machine ones rank first); `app`, `aliases`, `source`, `terminal_safe` fixed (SH3013) |
| `[session.<name>]` | per field; `.keys` per key; `"remove"` deletes; more than 12 keys → SH3019 |
| `[rows]` | per id; highest layer wins; within a layer `disable` wins |
| `[defaults.apps]` | per role |

### 5.2 Materialize per host

Before ranking, every binding is turned into its effective form for the host H (stage 6 of [§11.1](#111-stages)). An entry that is skipped or inactive here is **not a candidate**: the next candidate for that chord wins.

1. skip if `only` excludes H;
2. skip if a tag is in `disable_tags`, if `enabled = false`, or if its `id` is disabled by `[rows]`;
3. skip if `on.H.disabled = true`;
4. apply `on.H.trigger` and/or the action form in `on.H`;
5. inactive if `when` is present (SH2003), or it is a `launch`/`open`/`run` form (SH3015, until M2);
6. inactive if the trigger is written for the other shortcuts than `profile.shortcuts` (SH5008);
7. inactive if the output is authored for another OS (`send`, a `seq` with a foreign chord step, `menu`) and `on.H` supplies none (SH5007, until M2).

Entries dropped for errors (SH3001, SH2009, …) are never candidates either, so a broken edit to ⌘C leaves the built-in ⌘C working.

### 5.3 Rank

Candidates for the same normalized trigger whose scope lies in the context chain are compared lexicographically by `(tier, scope_specificity, layer, os_specific, ordinal)`; the highest wins:

| Key | Values |
|---|---|
| `tier` | 2 = authored (user, machine, imported) and built-in `protect = true` rows; 1 = native OS settings (M5, host only); 0 = built-in |
| `scope_specificity` | app 2 > group 1 > global 0; between groups: group `priority`, then declaration order |
| `layer` | machine 4 > user 3 > imported 2 > native 1 > builtin 0 |
| `os_specific` | 1 if `only` names H, else 0 |
| `ordinal` | later in the file / later file wins (same scope + layer + trigger → SH4001) |

What this means:

- A user's **global** binding beats every built-in binding for that chord in every scope, including built-in group and app rows (SH4002 info names what was replaced and offers "keep the built-in in <scope>").
- Built-in `protect = true` rows beat a user's global binding in their scope, and lose to a user group or app rule there (SH4005 warns what protection is lost).
- A user app rule beats the user's global rule; a per-OS override is part of its own binding, applied before ranking.
- One winner per (held role set, key, side requirement) and one per `tap:` role side; the compiler flattens each context chain, so nothing is ranked per keystroke.

| Case (Windows) | Candidates | Winner |
|---|---|---|
| ⌥⌘← in Chrome | user global U05a `window.snap_left` (2, 0, 3); built-in browsers W03a `tab.prev` (0, 1, 0) | U05a (tier) |
| ⌥⌘← in Obsidian with a user `[app.obsidian.bind]` row | user app `nav.back` (2, 2, 3); user global U05a (2, 0, 3) | app row (scope) |
| ⌘D in File Explorer, user global `"cmd+d" = "user.x"` | built-in X08 `block`, protect (2, 1, 0); user global (2, 0, 3) | X08 (scope) |
| same, plus user `[group.file-managers.bind] "cmd+d" = "unbind"` | user group (2, 1, 3); X08 (2, 1, 0) | user group row (layer), SH4005 |
| ⌃C in Windows Terminal, user global `"ctrl+c" = "user.x"` | built-in terminals `passthrough`, protect (2, 1, 0) | built-in (scope) |

### 5.4 Contexts and modes

- The context chain for a window is: its app (most specific matching app id) → that app's groups, plus groups whose own matchers match, sorted by priority → global. A window that matches no app but a group matcher gets that group chain. No match → global only (context 0).
- **Mode** is applied before any binding: app `mode` > the highest-priority group that sets one > `active`. No binding can override a mode; only another `mode` setting can. `raw` passes every event untranslated (modifiers included); `off` unhooks (games). Leaving a `raw`/`off` context triggers a rehook.
- **Traits** are the union of the chain's group traits.

### 5.5 Implementation lookup

For (action, host, context), the first match wins:

1. user/machine `[[action."<id>".scoped]]` for the exact app, then for the context's groups by priority;
2. catalog `scoped` for the exact app, then groups by priority;
3. user/machine `[action."<id>".impl.<os>]` (the user's global override);
4. catalog `impl.<os>` whose `min_os` the host satisfies;
5. none: the action's `unsupported` policy (default `notify`).

Scope beats layer here (unlike binding precedence), because scoped catalog impls exist for safety in one app or group (terminals' Ctrl+Insert, Explorer's F11). A user's global impl override therefore applies everywhere except where a more specific impl exists; SH4006 (info) lists those contexts with the fix: add a `[[action."<id>".scoped]]` for that scope, which then wins.

### 5.6 Unbound chords: fallback table

Each context has a 64-entry fallback table indexed by the unsided held role set, compiled from `[profile.unbound]` and group/app `unbound` overrides (app > group by priority > global, per slot key).

**Slot selection**, in this order: (0) a policy for exactly this combination (`"shift+cmd" = "translate"`), from the most specific scope that has one; (1) a set holding both Control and Cmd → `ambiguous` (default `block`); (2) a set holding Win → `win` (`passthrough` or `block`); (3) a set whose only non-Shift role is R → R's slot policy, including `{ materialize = … }`; (4) several non-Shift roles → the most restrictive of their policies (block > passthrough > translate; `materialize` counts as `translate` here). The empty set and Shift alone are always native typing.

| Selected policy | Every held role Native | Some held role Lazy (M1: Option) |
|---|---|---|
| `translate` | Native | Materialize the lazy roles' host modifiers (Option → Alt), re-inject the key |
| `passthrough` | Native | same as translate |
| `{ materialize = "windows:<mods>" }` | press `<mods>` not already visible, suppress native role keys whose modifier is not in `<mods>` | same; lazy roles' own modifiers are not pressed unless in `<mods>` |
| `block` | Swallow | Swallow |
| `notify` (`ambiguous` only) | Swallow + balloon | Swallow + balloon |

On Windows in M1 `translate` and `passthrough` coincide (Cmd already arrives as Ctrl, Option → Alt); they differ on the M3 hook-only path and other hosts, which is why the default stays `translate`.

### 5.7 Lowering

| Winning value | Condition | Engine binding |
|---|---|---|
| `"unbind"` | — | Empty: the fallback table applies |
| `"block"` | — | Swallow |
| `"passthrough"` | every held role Native | Native |
| `"passthrough"` | some held role Lazy | Materialize (held lazy roles' host modifiers) |
| any action with `fire_on = "release_all"` | `builtin` impl | Action (fires when all keys are up) |
| same | `chord`/`seq`/`text` impl | Script with `fire_on = release_all`, never Keys/Text (which fire on press) |
| `chord` impl or `send` for the host | **Identity rule** holds: the host-visible physical chord after the map equals the output (modifiers side-agnostic unless the output names a side) **and** every trigger role is Native | Native (pass the physical events) |
| same | trigger has no roles, output is one key | Remap (released with the trigger's own key-up, e.g. F17 → VolumeDown) |
| same | otherwise | Keys (one stroke, exact modifiers) |
| `seq` | after splicing nested actions: ≤ 4 chord steps, no text, no wait | Keys |
| `seq` | otherwise | Script (runs on the action thread, steps injected by the hook thread) |
| `{ text }` | ≤ 16 UTF-16 units (`\n`, `\t` count two) | Text |
| `{ text }` | longer | Script |
| `builtin` impl | name available on the host | Action |
| `session` impl | session exists for the host | Held(session) |
| `unsupported = "notify"` / `"block"` / `"passthrough"` / `"<id>"` | — | Unsupported (notice + swallow) / Swallow / as `passthrough` / lower that action (one level; cycles SH3014) |
| nested `{ action = … }` seq step | lowered per context: chord → tap step, seq → spliced (≤ 2 levels; cycles SH3014), text → text step | joins the enclosing seq |
| same | the nested action is unsupported here, or gui-only in a terminal | the whole binding is Unsupported/Swallow there: a macro never runs halfway |
| same | nested impl is `builtin`/`session`/launch, a reserved word, or `release_all` | SH3012; Unsupported there (M1 has no call step in scripts) |
| `menu` | not macOS | inactive (SH5007) |
| `symbolic_hotkey`, `os_setting` | not macOS | SH3012 (entry disabled) |
| gui-only action | `terminal` context, no scoped impl | Empty (terminals fallback: `block`) |
| `tap:<role>` trigger | any of the above | stored in the context's tap table; fires on the lone tap's release |

Text and scripts never inherit held modifiers: every OS-visible modifier (Right Ctrl for Cmd, Control, Shift, Win) is released first, text is typed with no modifier visible, and each key still physically held is restored afterwards. Cmd+Space can never be Identity on Windows (physically it is Right Ctrl+Space), so it is always the held Win+Space session.

### 5.8 Terminals and `applies_in`

- In a context whose group has the `terminal` trait, a `gui` action has no implementation unless a scoped impl exists, so its binding lowers to Empty and the terminals fallback applies (`[group.terminals.unbound] cmd = "block"`: unlisted Cmd chords are swallowed and logged by chord shape only).
- Every `all` action whose Windows impl would type a control character in a shell carries a catalog `group:terminals` scoped impl (⌘C → Ctrl+Insert, ⌘V → Shift+Insert, cut/select-all/find/undo/redo/new/tab/close → block). Terminals that copy with Ctrl+Shift+C are members of `ctrl-shift-c-terminals` as well. Any app a user adds to `terminals` is therefore safe without more rows. `xtask catalog-lint` fails an `all` action whose Windows impl is Ctrl+letter, Ctrl+Shift+letter or Ctrl+[ \ ] without such a scoped impl or `terminal_safe = true`.
- No Ctrl+Shift fallback ships; `[group.terminals.unbound] cmd = { materialize = "windows:ctrl+shift" }` opts in.
- Physical Control is native in terminals: ⌃C (protected passthrough row), ⌃D, ⌃R work as in any shell.
- A terminal that is only a part of an app's window (VS Code, Cursor, Orca, Claude, ChatGPT) is an app of its own, found by `focus_class` ([§7](#7-cross-os-app-identity)) and a member of `app-terminals` too. There the ⌘ chords the app takes before its terminal sees them pass (`passthrough` rows), and with Shift or Option every ⌘ chord does (`[group.app-terminals.unbound]`), because such a terminal types nothing for them.

---

## 6. `only`, `on.<os>`, `unbind`, `block`, `passthrough`, `send`: exact semantics

| You write | On host H | Still a candidate on H? | What happens to the chord |
|---|---|---|---|
| `only = [...]` without H | the binding does not exist | no | the next candidate wins (often a built-in row) |
| `on.H.disabled = true` | the binding does not exist on H | no | next candidate |
| `enabled = false` | does not exist anywhere | no | next candidate |
| `[rows] disable = ["<id>"]` | that built-in row does not exist | no | next candidate |
| entry deleted from your file ("Revert my change") | — | — | the built-in row returns |
| `"unbind"` | wins and means "no binding here" | yes (it wins) | falls to the unbound policy: on Windows `cmd = "translate"` → native Ctrl+key; on macOS the native Mac meaning |
| `"block"` | wins, swallowed | yes | nothing reaches the OS |
| `"passthrough"` | wins | yes | the OS sees exactly the physical chord (Native, or Materialize with a lazy Option held: Option+X → Alt+X, never a bare X) |
| `on.H.trigger = "<chord>"` | the binding uses that trigger on H (ranked under it) | yes | — |
| `on.H.<value form>` | the binding uses that output on H | yes | — |
| `send = "<os>:<chord>"`, `<os>` = H | sent as written (Identity if it equals the physical chord) | yes | — |
| `send = "<os>:<chord>"`, `<os>` ≠ H, no `on.H` | M1: inactive (SH5007); M2: translated ([§8.3](#83-the-m2-translator)) | M1: no | M1: next candidate |
| `only` excludes H **and** `on.H` present | override ignored (SH2004) | no | next candidate |

- `unbind` versus `on.H.disabled`: `unbind` *wins* and opens the chord to the unbound policy; `disabled` *withdraws* the entry, so a lower-ranked binding (the built-in row) applies.
- `block` versus `unbind`: `block` swallows on every host where the binding applies; `unbind` lets the OS see the translated or native chord.
- The three edit verbs (CLI and UI, each with a per-host preview from M2): "Stop translating" = `"unbind"`, "Make it do nothing" = `"block"`, "Revert my change" = delete the entry. Example preview for unbinding ⌘H: "macOS: unchanged (native Hide) · Windows: Ctrl+H".
- `translate` (M2): `auto` (default: lift through the catalog, then rules), `rule` (skip lift), `same` (keep slot names: ctrl→ctrl, alt↔opt, win↔cmd, for hotkeys set identically in a cross-platform app), `none` (this OS only; others need `on.<os>`). `from` names the machine whose app overlays `lift` uses. In M1 these are stored and validated only.

---

## 7. Cross-OS app identity

- **App ids** are lowercase kebab-case and identical on every OS where the product exists (`vscode`, `chrome`, `windows-terminal`, `finder`). Forks (Cursor, VSCodium, Windsurf) and Mac terminals (Terminal, iTerm2, Ghostty) are separate ids that share groups, so a rule can target one app or the whole group.
- **Group ids** are plural: `terminals`, `browsers`, `editors`, `file-managers`, `shell-surfaces`, `remote`, `games`.
- **Matchers** (`[app.<id>.match]`, `[group.<id>.match]`), one key per OS:

  | Field | OS | M | Semantics |
  |---|---|---|---|
  | `exe` | windows | M1 | basename, case-insensitive |
  | `class` | windows | M1 | top-level window class |
  | `path` | windows | M1 | glob, case-insensitive; absolute paths belong in machine overlays |
  | `aumid`, `package_family`, `title`, `product` | windows | M2 | |
  | `focus_class` | windows | M1 | class name of the control with the keyboard, as UI Automation reports it; an element with several names matches by any of them. Only together with another field: alone it matches nothing (SH3018) |
  | `bundle_id` | macos | M1 | spelled exactly as the app has it |
  | `exe`, `path`, `class` | linux | M1 | the program's file, its path, the window class (X11) or app id (Wayland); case-insensitive |

- Within one matcher table fields are AND and list values OR; an array of tables is OR (`windows = [{ exe = [...] }, { path = [...] }]`). An empty list matches nothing; a matcher whose fields are all empty, or that names a `focus_class` alone, is inert (SH3018), so an empty starter list can never put every window into a group, and no app is asked about its controls unless a matcher names it. With `shortcuts = "windows"` none is asked: the matchers with a `focus_class` are left out, because nothing depends on them.
- **Most specific match wins**: more satisfied fields, then user before built-in, then declaration order.
- **Portable vs local.** Portable matchers (exe basename, AUMID, package family, bundle id) go in the shared `samehands.toml`; absolute paths go in the machine overlay. `[app.*.match].<os>` is replaced per OS key by a higher layer; `[group.*.match].<os>` is unioned.
- **Inert apps.** An app with no matcher for the host is inert there (SH3003 info): its rules wait. What the built-in data says about an app counts only where the data has a matcher for it, because elsewhere a program of the same name can be another one. Your own `[app.kitty]` on Windows gets no groups from the `kitty` of Linux. M2's `samehands apps identify/link` adds the other OS's matcher (from the foreground window) into the same `[app.<id>.match]` table; name similarity never links automatically.
- **Facts matched in M1** (from the context thread's `AppFacts`): `exe_name`, `exe_path`, `window_class`, and `focus_class` for the apps a matcher asks it of; `elevated` and `fullscreen` are recorded but not matchable. ApplicationFrameHost/UWP and packaged identities arrive in M2 (K12).
- **M1 built-in ids:** the terminals `windows-terminal`, `conhost`, `mintty`, `putty`, `kitty-putty`, `wezterm`, `alacritty`, `tabby`, `hyper` and `warp`, those inside other apps `vscode-terminal`, `cursor-terminal`, `orca-terminal`, `claude-terminal` and `chatgpt-terminal`, the other members of `literal-control` (`emacs`, `gvim`, `nvim-qt`, `neovide`), `chrome`, `edge`, `firefox`, `brave` (each matched by exe **and** main window class), `vscode`, `explorer`, `desktop`, `taskbar`, `mstsc`, `msrdc`, `vmconnect`, `virtualbox`, `vmware`, `parsec`, `anydesk`, `rustdesk`, `moonlight`; macOS-only entries stored for M5: `finder`, `terminal-app`, `iterm2`, `safari`.

```toml
# kind: builtin
# data/catalog/apps/core.toml  (excerpt)
version = 1

[group.terminals]
title    = "Terminals"
priority = 50
traits   = ["terminal"]

[group.app-terminals]                     # members of `terminals` that are only a part of an app's window
title    = "Terminals inside other apps"
priority = 56

[group.literal-control]                   # physical Control stays literal here (T24 rows)
title    = "Apps that read Control literally"
priority = 30

[group.file-managers]
title    = "File managers"
priority = 40

[group.shell-surfaces]
title    = "Desktop"
priority = 60

[group.remote]
title    = "Remote desktops and VMs"
priority = 100
mode     = "raw"

[group.games]
title    = "Games"
priority = 100
mode     = "off"

[app.windows-terminal]
name   = "Windows Terminal"
groups = ["terminals", "literal-control"]
[app.windows-terminal.match]
windows = { exe = ["WindowsTerminal.exe"] }

[app.conhost]
name   = "Console window (cmd, PowerShell or WSL without Windows Terminal)"
groups = ["terminals", "literal-control"]
[app.conhost.match]
windows = { class = ["ConsoleWindowClass"] }   # by class: the window reports the shell's exe, not conhost.exe

[app.chrome]
name   = "Google Chrome"
groups = ["browsers"]
[app.chrome.match]
windows = { exe = ["chrome.exe"], class = ["Chrome_WidgetWin_1"] }   # browser windows and installed web apps
macos   = { bundle_id = ["com.google.Chrome"] }

[app.vscode]
name   = "Visual Studio Code"
groups = ["editors"]
[app.vscode.match]
windows = { exe = ["Code.exe"] }
macos   = { bundle_id = ["com.microsoft.VSCode"] }

[app.vscode-terminal]                          # outranks `vscode` while its terminal has the keyboard
name   = "Visual Studio Code: terminal"
groups = ["terminals", "app-terminals", "literal-control"]
[app.vscode-terminal.match]
windows = { exe = ["Code.exe"], focus_class = ["xterm-helper-textarea"] }

[app.explorer]
name   = "File Explorer"
groups = ["file-managers"]
[app.explorer.match]
windows = { exe = ["explorer.exe"], class = ["CabinetWClass"] }

[app.desktop]
name   = "Desktop"
groups = ["shell-surfaces"]
[app.desktop.match]
windows = { exe = ["explorer.exe"], class = ["Progman", "WorkerW"] }

[app.finder]
name   = "Finder"
groups = ["file-managers"]
[app.finder.match]
macos = { bundle_id = ["com.apple.finder"] }

[app.virtualbox]
name   = "VirtualBox VM window"
groups = ["remote"]
[app.virtualbox.match]
windows = { exe = ["VirtualBoxVM.exe"] }   # default Host key = Right Ctrl = Left Cmd under the map (SH6014)
```

---

## 8. Cross-OS mapping (decision 4)

> *"Any user can customize their own shortcut in one system, and it will automatically map to the other."*

### 8.1 Invariants

1. **Author once.** A binding is stored once, as written: triggers are logical-role chords tagged with a convention (`mac`/`win`), outputs carry the OS they were written for (`macos:`/`windows:`/`linux:`).
2. **Derived forms are never stored.** Only explicit user overrides (`on.<os>`) are stored, and only on explicit consent (hand editing, or accepting a held guess in M2).
3. **Translation never chains**: it always starts from the authored form, because Mac Control and the Win key have no 1:1 mapping.
4. **Triggers are re-derived only when the binding's convention differs from the machine's shortcut profile** (never for this user, who uses the Mac profile on both machines); guesses are held; a profile switch never rewrites the shared file.
5. **No semantic "Primary" modifier** exists. Captures stay raw (physical keys + roles); the configuration layer computes both conventions.

### 8.2 What M1 stores, and why nothing migrates

| Stored in M1 | Used by |
|---|---|
| Triggers as logical-role chords with a convention (`"cmd+d"` in a mac file) | every host; translated only if a machine uses another convention (M2) |
| Semantic action ids (`edit.copy`, `vscode:…`, `user.*`) | lowered per host from catalog `impl.<os>` |
| Catalog and user `impl.windows` / `impl.macos`, scoped impls | the host that runs them |
| `send = "<os>:<chord>"`, `from`, `translate` | the authoring OS now; the M2 translator for the others |
| `only`, `on.<os>` (trigger, value, `disabled`) | the named host |
| App identity with per-OS matchers | each host's resolver |
| Keyboard roles; `windows_key` (Windows only); `[keyboard.<id>.remap]` | each host's keyboard compiler (the Scancode Map on Windows, M3 hook level; the engine on Ubuntu and a Mac) |
| `tap:<role>` triggers, `[rows]`, `[defaults.apps]`, `[machine]` | every host |
| Sessions | the host in their `os` |

M2 (translator, trust, launch, recorder) and M5 (snapshots, native layer) only **read** these fields or add new optional keys. No stored form changes meaning, and every key they use is already accepted ([§3.13](#313-keys-accepted-now-active-later)).

**Practical rule for users:** prefer semantic action ids (`"vscode:editor.action.copyLinesDownAction"`) over raw chords. A semantic binding works on both hosts the day each host is supported; a raw `send` works on its own OS now and on the other once M2 translates it (or immediately with an `on.<os>` override).

### 8.3 The M2 translator

One function, owned by `samehands-config`, used by the compiler, `explain --host`, previews, the recorder and importers:

```rust
pub fn translate(src: AuthoredOutput /* os, chord, mode, from */, dst: Os, ctx: &CtxScopes) -> Translation;
pub struct Translation { pub result: Option<NativeChord>, pub confidence: Confidence, pub fidelity: Fidelity,
                         pub via: Vec<ActionId>, pub host_only: Option<&'static str>, pub notes: Vec<Note> }
pub enum Confidence { None, Guess, Rule, Catalog, Exact }   // Ord: Exact highest
```

**Algorithm:** same OS → exact. `translate = "same"` → slot rename, rule. `none` → none (needs `on.<dst>`, SH5003). `auto` → **lift** on the authoring side (catalog reverse index over every `impl.<os>.chord`, overlaid with the `from` machine's app overlay; hits only from the most specific scope level that has any; several hits or a `context_dependent` row → guess, SH5006) → **lower** through the catalog → otherwise **rules** (below) → **post-checks** on the target (collides with a catalog action → guess, SH5002; reserved on the target → guess, SH6001).

**Apply policy:** `exact`, `catalog` and `rule` results are applied and re-derived on every load (catalog improvements arrive automatically; changes reported as SH5005); `guess` results are **held** (binding inactive on that OS) until reviewed; accepting writes `on.<os>`. Threshold: `[settings] apply_min_confidence = "rule"`.

**mac → win**

| Mac slot | Default | In `literal_ctrl`/`terminal` contexts | Confidence |
|---|---|---|---|
| cmd | ctrl | ctrl | rule |
| opt | alt | alt | rule; **guess** for opt+printable with no cmd/ctrl (Mac Option types characters) |
| ctrl | ctrl | ctrl | **guess** outside literal contexts, except `same_on_both` keys (Tab) = rule; together with cmd → win (guess) |
| shift | shift | shift | rule |
| fn | fn+up/down → pageup/pagedown, fn+backspace → delete, fn+F*n* → F*n* (rule); fn+left/right → home/end (**guess**: Mac Home scrolls, Windows Home moves the caret); other fn chords → none | | |
| win (Windows-key role) | win | win | exact (same OS key; Windows only) |

**win → mac**

| Win slot | Default | literal | Confidence |
|---|---|---|---|
| ctrl | cmd | ctrl | rule |
| alt | opt | opt | rule (guess for alt+printable) |
| shift | shift | shift | rule |
| win | ctrl | ctrl | **guess**; real cases come from lift (Win+D → `desktop.show_desktop`, Win+V → `clipboard.history`, Win+L → `system.lock_screen`, Win+E → launch `@file_manager`) |

Mac Control ↔ Windows Ctrl only in literal contexts; in system chords it maps semantically (Mission Control, Spaces, ⌃⌘Q). Navigation and editing keys never translate by rule when a semantic action claims them (⌘← → `text.line_start` → Home, never Ctrl+Left).

**Normative round-trip property:** `translate(translate(c, Mac→Win), Win→Mac) == c` for the app-shortcut subset only (Cmd↔Ctrl, Option↔Alt, Shift over letters, digits, punctuation and F-keys, layout-aware, not claimed by a semantic action on either OS). Arrows, Backspace, Delete, Home/End, PgUp/PgDn are excluded; Mac Control+key, Win+key and Fn must return Guess or None with a reason, never silently Exact. Spike K10 calibrates thresholds.

### 8.4 Reserved chords per OS

Reachability is computed from the physical chord: logical trigger → live roles → active below-hook map → host-visible chord → the host file's patterns, each of which may name the HostFacts condition under which it holds.

| Level | Diagnostic | Windows | macOS (all verified in K25) |
|---|---|---|---|
| `unreachable` | SH6002 (error; the entry stays and becomes active when HostFacts change) / SH6003 (warning, invisible key) | Ctrl+Alt+Del in every spelling the map produces (⌃⌥⌦, and ⌥⌘⌦ because Left Cmd = Right Ctrl, either Option); Win+…+L through a Windows-key-role key while `DisableLockWorkstation` is unset (Windows locks before any hook); any Fn chord on this keyboard | Secure Input fields; power/Touch ID chords; ⌥⌘⎋ Force Quit (believed WindowServer-only); Globe-reserved chords |
| `reserved_unless_mitigated` | SH6001 (warning) | Win+…+L through a Windows-key-role key while `DisableLockWorkstation` is set; every ⌘…L chord on the M3 hook-only path unless PolicyToggle is active | — |
| `os_default` | SH4003 (info; offer to reassign) | Win+… shell shortcuts (only via the Windows-key role); Ctrl+Shift+Esc; Ctrl+Esc; Pinyin Ctrl+Space, Ctrl+., Ctrl+Shift+F; Left Alt+Shift / Ctrl+Shift input hotkeys (SH6012) | ⌘Space Spotlight (64), ⌃Space/⌃⌥Space input sources (60/61), ⌃↑/⌃↓ (32/33), ⌃←/⌃→ (79/81), ⇧⌘3/4/5 (28–31, 184), ⌘Tab, ⌃⌘Q, ⌃⌘F |
| `unsynthesizable` (outputs) | catalog uses builtins | Win+L, Ctrl+Alt+Del | — |

With the default map: ⌘L, ⇧⌘L, ⌥⌘L and ⌃⌘L are reachable (Left Cmd is Right Ctrl; no key produces Left Win); **Right Cmd+L locks the PC**, which is correct for a Windows key, so a `win+l` binding is SH6002 unless `DisableLockWorkstation` is set (then SH6001: it depends on that policy). ⌃⌘Q runs `system.lock_screen` (`LockWorkStation()` after all keys are up).

**Host-facts file format** (built-in only):

| Key | Type | Notes |
|---|---|---|
| `[host] os`, `convention` | string | |
| `[host] unassigned_vks` | array of integers | allow-list for `mask_vk` (SH9011) |
| `[[reserved]] id` | string | stable |
| `level` | `"unreachable"` \| `"reserved_unless_mitigated"` \| `"os_default"` \| `"unsynthesizable"` | |
| `physical` | host-native chord; the key may be `*` (any key) | modifiers compared side-agnostically unless sided |
| `extra_mods` | `"none"` \| `"any"` | default `"none"`; `any` = the pattern also matches with more modifiers held |
| `when_host` | `"lock_enabled"` \| `"lock_disabled"` \| `"hook_only"` (M3) | the row holds only under that HostFacts condition; absent = always |
| `reason`, `source`, `verified` | string, array, bool | `verified` is required |

```toml
# kind: builtin
# data/hosts/windows.toml  (excerpt; facts, not preferences)
version = 1

[host]
os             = "windows"
convention     = "win"
unassigned_vks = [0xE8, 0x97, 0x98, 0x99, 0x9A, 0x9B, 0x9C, 0x9D, 0x9E, 0x9F]

[[reserved]]
id         = "win-l-locks"
level      = "unreachable"
physical   = "win+l"
extra_mods = "any"
when_host  = "lock_enabled"
reason     = "Windows locks the session before any low-level hook sees the L key"
verified   = true

[[reserved]]
id         = "win-l-policy"
level      = "reserved_unless_mitigated"
physical   = "win+l"
extra_mods = "any"
when_host  = "lock_disabled"
reason     = "Reachable only while DisableLockWorkstation is set"
verified   = false

[[reserved]]
id         = "secure-attention"
level      = "unreachable"
physical   = "ctrl+alt+delete"
extra_mods = "any"
reason     = "Secure attention sequence; no hook can intercept it"
verified   = true

[[reserved]]
id       = "shell-win-chords"
level    = "os_default"
physical = "win+*"
extra_mods = "any"
reason   = "Windows shell shortcuts"
verified = true
```

### 8.5 OS-only actions

No implementation on a host → the action's `unsupported` policy: `notify` (default: block the chord, balloon once per session per `degraded_notice`), `block`, `passthrough`, or a fallback action id. `explain` prints the realizing impl's fidelity (`exact`, `close`, `approximate`) on its `impl` line; previews show it later (M2). Examples: `desktop.new_space` on macOS → notify; `desktop.app_expose` on Windows → Win+Tab (approximate); `system.start_menu` on macOS → notify. Users fill gaps with an `impl.<os>` of their own ([§13.13](#1313-per-os-and-per-app-implementation-overrides)).

### 8.6 Review, override and recording (M2)

- `samehands review` lists held guesses (SH5002/SH5006) and upgrade changes (SH5005), one column per known machine. **Accept** pins `on.<os>`; **Edit for <OS>** writes `on.<os>`; **Disable on <OS>** writes `on.<os>.disabled = true`; **Make semantic** replaces `send` with the lifted id; **Same keys** sets `translate = "same"`.
- Recording: `CaptureMode = Trigger | NativeOutput(Os)`. The engine returns a raw `CapturedChord` (physical keys, roles, layout key and character, native chord); the configuration layer computes both conventions and reachability. A trigger is stored in the active shortcut profile's convention, with its prefix (`win:ctrl+k`) in a file of the other one. A native output is stored by default in the profile's convention as an OS-tagged chord (a Mac-profile user pressing ⌘⇧D on Windows → `macos:shift+cmd+d`); "Record native keys" stores `windows:…`. If the output lifts to a catalog action, the UI offers the semantic form.
- Chords Windows consumes below any hook (Win+L while locking is enabled, Ctrl+Alt+Del) cannot be recorded; the user types them by name and sees the reachability diagnostic.

### 8.7 Keyboards across OSes (M5) and in-app shortcuts (M2)

- M5 host snapshots generalize the below-hook state to `{ windows_scancode_map, macos_user_key_mapping, macos_modifier_mapping[vid,pid] }`. What the user changed in the Mac's own settings, such as CapsLock → Control, happens before the engine sees a key. `windows_key` is ignored on macOS.
- M2 reads VS Code's `keybindings.json` into that machine's app overlay. When lowering an app command yields nothing on the target OS, a consent-gated app-side writer adds a private chord to that host's keybindings; the preview says "needs an app-side binding on Windows".

### 8.8 Scenario coverage

| # | Scenario | M1 | M2 / M5 | Example |
|---|---|---|---|---|
| 1 | ⇧⌘K in VS Code, defined on the Mac | `[app.vscode.bind] "shift+cmd+k" = "vscode:editor.action.deleteLines"` → Ctrl+Shift+K on Windows now | raw `send = "macos:…"` lifted through the VS Code catalog (M2) | [§13.14](#1314-authored-on-one-os-applied-on-the-other) |
| 2 | Ctrl+Alt+T → terminal, defined on Windows | written for Windows shortcuts, so inactive with Mac shortcuts (SH5008); launch disabled (SH3015) | win→mac ⌥⌘T collides → held; user accepts ⌃⌥⌘T (`on.macos.trigger`); `@terminal` via `[defaults.apps]`; trust per machine | — |
| 3 | OS-only actions | `unsupported` policy, default notify | same on macOS | [§13.13](#1313-per-os-and-per-app-implementation-overrides) |
| 4 | Reserved chords | SH6002/6003 from the active map; ⌘L reachable; Right Cmd+L locks by design | macOS `os_default` reassigned by the native layer | [§13.22](#1322-mistakes-and-the-diagnostics-they-produce) |
| 5 | Per-app rules | cross-OS app ids; inert where unlinked (SH3003) | `apps identify/link` | [§13.8](#138-per-app-and-per-group-rules) |
| 6 | Windows keyboard on the Mac | `keyboard = "pc"` | — | — |
| 7 | Two machines | one shared file + per-machine overlays; fail-closed versioning | snapshots, version gate, conflict merge (M5) | [§13.20](#1320-machine-overlay) |
| 8 | Unbinding a default | `"unbind"` / `"block"` / delete, `explain` per host | per-host preview | [§13.2](#132-rebind-unbind-block-revert-disable-on-one-os) |

---

## 9. Action-id registry

`data/catalog/actions/*.toml` is the only registry. Action ids are plain strings in the compiled data; no Rust list of them is generated.

### 9.1 Naming and stability

- Global ids: `<namespace>.<verb_object>`, lowercase snake_case. Closed namespace list: `edit`, `doc`, `tab`, `nav`, `view`, `format`, `text`, `window`, `app`, `desktop`, `input`, `clipboard`, `screenshot`, `launcher`, `system`, `media`, `keypad`, `file`, `browser`, `terminal`, `display` (M3), `help` (M3), `macos` (M5: opaque `macos.symbolic_hotkey_<n>` ids from the importer), `samehands`. Adding a namespace is a project decision.
- App-scoped ids: `<app id>:<app command>`; for VS Code the suffix is VS Code's own command id verbatim.
- User ids: `user.<name>`. Users may also define app-scoped ids ([§3.9](#39-actions)). Reserved values: `unbind`, `block`, `passthrough`.
- Direction words: `_next`/`_prev` (ordered items), `_left`/`_right`/`_up`/`_down` (spatial), `_back`/`_forward` (history, deletion direction), `_reverse` (a reversed cycle).
- **Ids are public API**: never renamed or reused; a rename adds the new id and keeps the old one in `aliases` (SH3005 info when used).

### 9.2 Built-in functions

`builtin = "<name>"` names come from one table, `Call::BUILTINS` in `samehands-core::binding`; `Call::from_builtin` lowers a name and its `args` to a runtime `Call` ([design §6.2](design.md#62-the-m1-call-set-d34)). The compiler checks the builtin of **every** impl in every file, bound or not: `impl.windows`, `impl.macos` and every scoped impl. An unknown name, a name reserved for the built-in data in a user or machine file, or a missing or wrong `args` value is SH3012 (error), reported by `samehands check`, at every daemon start and reload, and in CI ([§11.2](#112-built-in-data-checks-ci)). While unbound, a broken action changes nothing else; once a row binds it, the chord is inactive (the fallback applies).

| Name | `args` | Effect (Windows, M1) | User-callable |
|---|---|---|---|
| `lock` | — | `LockWorkStation()`; used with `fire_on = "release_all"` | yes |
| `syscommand` | `command = "minimize" \| "maximize_toggle" \| "fullscreen_toggle" \| "close"` | `WM_SYSCOMMAND` to the foreground root window; `fullscreen_toggle` works on Linux only | yes |
| `ensure_num_lock` | — | turn Num Lock back on if it is off | yes |
| `samehands` | `op = "pause_toggle" \| "reload" \| "reset_keyboard" \| "show_status"` | the daemon's own functions (also tray items) | yes, via the `samehands.*` actions |
| `quit_app` | — | `WM_SYSCOMMAND` `SC_CLOSE` to every window of the front app (⌘Q): apps keep their save prompts, and an app that lives on in the tray keeps running | yes |
| `close_app_windows` | — | the same calls as `quit_app` (⌥⌘W) | yes |
| `hide_app` | — | `SC_MINIMIZE` to every window of the front app (⌘H; Windows has no hide) | yes |
| `hide_others` | — | `SC_MINIMIZE` to every window of every other app, except always-on-top windows (⌥⌘H) | yes |
| `minimize_app_windows` | — | `SC_MINIMIZE` to every window of the front app (⌥⌘M) | yes |
| `cycle_app_windows` | `reverse` (bool) | brings the front app's next open window forward (⌘\`); with `reverse = true` the previous one (⇧⌘\`). Minimized and always-on-top windows are not in the cycle | yes |
| `task_manager` | — | opens the desktop's system monitor; Linux only (Windows has keys for its own) | yes |

On Linux the desktop does the same things to its own windows ([platforms](platforms.md)). A builtin that a system does not have lowers to a notice there.

Not builtins: `notify` (write `unsupported = "notify"`, which lowers to a notice), `run_script` (write `seq` or `text`) and `sleep` (it joins the table only if spike K7 fails; until then `chord = "sleep"` taps the Sleep key). Each is SH3012, and the message says what to write instead.

The front app is decided from the foreground window's root owner: its visible, titled, activatable top-level windows on the current virtual desktop with the same exe path **and** AppUserModelID, so an installed web app (PWA) or a browser profile with its own taskbar id is an app of its own. File Explorer's folder windows are one app, like Finder (`quit_app` does nothing there); the desktop, the taskbars, the shell's dialogs and surfaces are no app (only `hide_others` acts). A console window, a window of an exe that hosts unrelated windows (MMC, `rundll32`, `msiexec`, Java, Python, PowerShell …) and a window whose exe or AUMID cannot be read count as the front window alone, and `quit_app` and `close_app_windows` never close a console. Details: [design §6.2](design.md#62-the-m1-call-set-d34).

M2 adds `show_all`, `launch`, `open`, `run` (trusted), `capture`, `open_task_manager`, `select_input_source`, `sleep`, `display_off`; M3 adds `lock_via_policy`.

### 9.3 M1 registry (135 ids)

Legend: **N** = lowers to Native under the default map (the physical chord already is the output: zero injection). **(gui)** = `applies_in = "gui"`: no impl in terminals, which swallow it. Square brackets = scoped impls: `terminals` is the `group:terminals` default for every terminal, then app refinements. Notes give the default trigger and row id (rows are defined in [profiles/mac-on-windows.md](profiles/mac-on-windows.md); U rows are in the starter file) and aliases.

| Id | Tier | Windows lowering (M1, the reference PC) | macOS native | Notes |
|---|---|---|---|---|
| `edit.cut` | M1 | Ctrl+X N [terminals: block (T03)] | ⌘X | ⌘X (A01) |
| `edit.copy` | M1 | Ctrl+C N [terminals: Ctrl+Insert (T01g); ctrl-shift-c-terminals: Ctrl+Shift+C (T01s); windows-terminal: Ctrl+Insert (T01)] | ⌘C | ⌘C (A02) |
| `edit.paste` | M1 | Ctrl+V N [terminals: Shift+Insert (T02g); ctrl-shift-c-terminals (T02s) and windows-terminal (T02): Ctrl+Shift+V] | ⌘V | ⌘V (A03) |
| `edit.paste_plain` | M1 | Ctrl+Shift+V [terminals: Shift+Insert (T02g); ctrl-shift-c-terminals and windows-terminal: Ctrl+Shift+V] | ⌥⇧⌘V | ⌥⇧⌘V (A04) |
| `edit.undo` | M1 | Ctrl+Z N [terminals: block (T23)] | ⌘Z | ⌘Z (A05); PowerShell-only opt-in [§13.9](#139-terminals) |
| `edit.redo` | M1 | Ctrl+Y [terminals: block (T23); JetBrains Ctrl+Shift+Z, M3] | ⇧⌘Z | ⇧⌘Z (A06) |
| `edit.select_all` | M1 | Ctrl+A N [terminals: block (T04g); windows-terminal: Ctrl+Shift+A (T04)] | ⌘A | ⌘A (A07) |
| `edit.find` | M1 | Ctrl+F N [terminals: block (T05g); windows-terminal: Ctrl+Shift+F (T05)] | ⌘F | ⌘F (A08) |
| `edit.find_next` | M1 | F3 [browsers: Ctrl+G] | ⌘G | ⌘G (A09) |
| `edit.find_prev` | M1 | Shift+F3 [browsers: Ctrl+Shift+G] | ⇧⌘G | ⇧⌘G (A10); alias `edit.find_previous` |
| `edit.cancel` | M1 | Ctrl+. N (Windows has no system Cancel chord; apps define Ctrl+., e.g. VS Code Quick Fix) | ⌘. (Cancel) | ⌘. (A21); alias `edit.cancel_or_app` |
| `doc.save` | M1 | Ctrl+S N (gui) | ⌘S | ⌘S (A11); alias `file.save` |
| `doc.save_as` | M1 | Ctrl+Shift+S N (gui) | ⇧⌘S | ⇧⌘S (A12; decision 7); alias `file.save_as` |
| `doc.open` | M1 | Ctrl+O N (gui) | ⌘O | ⌘O (A13); alias `file.open` |
| `doc.new` | M1 | Ctrl+N N [terminals: block (T07g); windows-terminal: Ctrl+Shift+N (T07)] | ⌘N | ⌘N (A14); alias `file.new` |
| `doc.print` | M1 | Ctrl+P N (gui) | ⌘P | ⌘P (A15); alias `file.print` |
| `format.bold` | M1 | Ctrl+B N (gui) | ⌘B | ⌘B (A17) |
| `format.italic` | M1 | Ctrl+I N (gui) | ⌘I | ⌘I (A17) |
| `format.underline` | M1 | Ctrl+U N (gui) | ⌘U | ⌘U (A17) |
| `format.insert_link` | M1 | Ctrl+K N (gui) | ⌘K | ⌘K (A18) |
| `app.settings` | M1 | Ctrl+, N [chrome, edge, brave, firefox: seq Ctrl+T, wait 150 ms, Ctrl+L, type the settings URL, Delete, Enter (W14)] | ⌘, | ⌘, (A19) |
| `view.zoom_in` | M1 | Ctrl+= N (all contexts) | ⌘= (⇧⌘=) | (A20) |
| `view.zoom_out` | M1 | Ctrl+- N (all contexts) | ⌘- | (A20) |
| `view.zoom_reset` | M1 | Ctrl+0 N (all contexts) | ⌘0 | (A20) |
| `tab.new` | M1 | Ctrl+T N [terminals: block (T06g); windows-terminal: Ctrl+Shift+T (T06)] | ⌘T | ⌘T (A16) |
| `tab.prev` | M1 | Ctrl+Shift+Tab [terminals: block (T11g); windows-terminal: same chord (T11); vscode-terminal, cursor-terminal: Ctrl+PageUp (T11v)] | ⇧⌘[ | ⇧⌘[ (A29); browsers ⌥⌘← (W03a, replaced by U05a in the starter file) |
| `tab.next` | M1 | Ctrl+Tab [terminals: block (T11g); windows-terminal: same chord (T11); vscode-terminal, cursor-terminal: Ctrl+PageDown (T11v)] | ⇧⌘] | ⇧⌘] (A29); browsers ⌥⌘→ (W03b, replaced by U05b) |
| `tab.select_1` … `tab.select_8` | M1 | Ctrl+1…8 N [terminals: block (T09g); windows-terminal: Ctrl+Alt+1…8 (T09)] | ⌘1…⌘8 | (A30); 8 ids |
| `tab.select_last` | M1 | Ctrl+9 N [terminals: block (T10g); windows-terminal: Ctrl+Alt+9, WT's "switch to last tab" (T10)] | ⌘9 | ⌘9 (A31) |
| `nav.back` | M1 | Alt+Left | ⌘[ | browsers (W01a), file-managers (X04) |
| `nav.forward` | M1 | Alt+Right | ⌘] | browsers (W01b), file-managers (X04) |
| `nav.address_bar` | M1 | Ctrl+L N (gui) | ⌘L | ⌘L (W12, global); alias `nav.focus_address` |
| `nav.parent_folder` | M1 | Alt+Up | ⌘↑ (Finder) | file-managers ⌘↑ (X01); alias `go.parent_folder` |
| `nav.go_to_folder` | M1 | Alt+D | ⇧⌘G (Finder) | file-managers ⇧⌘G (X14) |
| `text.line_start` | M1 | Home | ⌘← | (B01); ⌃A (C01) |
| `text.line_end` | M1 | End | ⌘→ | (B02); ⌃E (C02) |
| `text.select_to_line_start` | M1 | Shift+Home | ⇧⌘← | (B03); ⌃⇧A (C14a) |
| `text.select_to_line_end` | M1 | Shift+End | ⇧⌘→ | (B04); ⌃⇧E (C14b) |
| `text.doc_start` | M1 | Ctrl+Home (gui) | ⌘↑ | (B05) |
| `text.doc_end` | M1 | Ctrl+End (gui) | ⌘↓ | (B06) |
| `text.select_to_doc_start` | M1 | Ctrl+Shift+Home (gui) | ⇧⌘↑ | (B07) |
| `text.select_to_doc_end` | M1 | Ctrl+Shift+End (gui) | ⇧⌘↓ | (B08) |
| `text.word_left` | M1 | Ctrl+Left | ⌥← | (B09) |
| `text.word_right` | M1 | Ctrl+Right | ⌥→ | (B10) |
| `text.select_word_left` | M1 | Ctrl+Shift+Left | ⇧⌥← | (B11) |
| `text.select_word_right` | M1 | Ctrl+Shift+Right | ⇧⌥→ | (B11) |
| `text.paragraph_start` | M1 | Ctrl+Up (gui) | ⌥↑ | (B12); in VS Code ⌥↑ = move line (V01a) |
| `text.paragraph_end` | M1 | Ctrl+Down (gui) | ⌥↓ | (B13); in VS Code ⌥↓ = move line (V01b) |
| `text.select_to_paragraph_start` | M1 | Ctrl+Shift+Up (gui) | ⇧⌥↑ | (B14); in VS Code = copy line (V02) |
| `text.select_to_paragraph_end` | M1 | Ctrl+Shift+Down (gui) | ⇧⌥↓ | (B14); in VS Code = copy line (V02) |
| `text.delete_word_back` | M1 | Ctrl+Backspace [windows-terminal: verified in K5 (T17)] | ⌥⌫ | ⌥⌫ (B15); alias `text.delete_word_left` |
| `text.delete_word_forward` | M1 | Ctrl+Delete (gui) | ⌥⌦ | ⌥⌦ (B17); alias `text.delete_word_right` |
| `text.delete_to_line_start` | M1 | Shift+Home, Backspace (approximate) [terminals: block (T18g); app-terminals: Ctrl+U (T18a); windows-terminal: Ctrl+Home (T18)] | ⌘⌫ | ⌘⌫ (B16) |
| `text.delete_to_line_end` | M1 | Shift+End, Delete (approximate) [windows-terminal: Ctrl+End (T20)] | ⌘⌦ | ⌘⌦ (B18, ships off) |
| `text.char_left` | M1 | Left | ⌃B | ⌃B (C04) |
| `text.char_right` | M1 | Right | ⌃F | ⌃F (C03) |
| `text.line_up` | M1 | Up | ⌃P | ⌃P (C06) |
| `text.line_down` | M1 | Down | ⌃N | ⌃N (C05) |
| `text.select_char_left` | M1 | Shift+Left | ⌃⇧B | ⌃⇧B (C14d) |
| `text.select_char_right` | M1 | Shift+Right | ⌃⇧F | ⌃⇧F (C14c) |
| `text.select_line_up` | M1 | Shift+Up | ⌃⇧P | ⌃⇧P (C14f) |
| `text.select_line_down` | M1 | Shift+Down | ⌃⇧N | ⌃⇧N (C14e) |
| `text.delete_char_left` | M1 | Backspace | ⌃H | ⌃H (C08, ships off) |
| `text.delete_char_right` | M1 | Delete | ⌃D | ⌃D (C07, ships off) |
| `text.kill_to_line_end` | M1 | Shift+End, Delete (approximate; no kill buffer yet) | ⌃K | ⌃K (C09, ships off); alias `text.kill_to_paragraph_end` |
| `text.open_line` | M1 | Shift+Enter, Left (approximate) | ⌃O | ⌃O (C11, ships off) |
| `window.close` | M1 | Ctrl+W N [terminals: block (T08g); windows-terminal: Ctrl+Shift+W (T08)] | ⌘W | ⌘W (D08); alias `doc.close` |
| `window.minimize` | M1 | builtin `syscommand` minimize | ⌘M | ⌘M (D09) |
| `window.toggle_fullscreen` | M1 | builtin `syscommand` maximize_toggle [browsers, explorer, vscode, windows-terminal: F11] | ⌃⌘F | ⌃⌘F (D13); alias `window.fullscreen` |
| `window.zoom` | M1 | builtin `syscommand` maximize_toggle | (green button) | — |
| `window.snap_left` | M1 | Win+Left | Fn⌃← (macOS 15+, approximate) | starter ⌥⌘← (U05a); alias `window.tile_left` |
| `window.snap_right` | M1 | Win+Right | Fn⌃→ (macOS 15+, approximate) | starter ⌥⌘→ (U05b); alias `window.tile_right` |
| `window.snap_maximize` | M1 | Win+Up | Fn⌃F (approximate) | —; alias `window.tile_fill` |
| `window.cycle_app_windows` | M1 | builtin `cycle_app_windows` (the front app's next open window) | ⌘\` | ⌘\` (D04); aliases `window.next_of_app`, `window.cycle_same_app` |
| `window.cycle_app_windows_reverse` | M1 | builtin `cycle_app_windows`, `args = { reverse = true }` | ⇧⌘\` | ⇧⌘\` (D05); alias `window.prev_of_app` |
| `window.close_all_of_app` | M1 | builtin `close_app_windows` | ⌥⌘W | ⌥⌘W (D07) |
| `app.quit` | M1 | builtin `quit_app` (close: every window of the front app); file-managers and shell-surfaces block ⌘Q (X19, D06s) | ⌘Q | ⌘Q (D06) |
| `app.hide` | M1 | builtin `hide_app` (close: minimizes every window of the front app) | ⌘H | ⌘H (D11) |
| `app.hide_others` | M1 | builtin `hide_others` (close: minimizes the other apps' windows) | ⌥⌘H | ⌥⌘H (D12) |
| `app.minimize_all_windows` | M1 | builtin `minimize_app_windows` | ⌥⌘M | ⌥⌘M (D10) |
| `app.switcher` | M1 | session `alt_tab` (approximate: Windows lists windows) | ⌘Tab | ⌘Tab, ⇧⌘Tab (D01/D02); aliases `app.switch_next`, `app.switch_prev` |
| `desktop.mission_control` | M1 | Win+Tab | ⌃↑ | ⌃↑ (E04); aliases `system.mission_control`, `desktop.task_view` |
| `desktop.app_expose` | M1 | Win+Tab (approximate) | ⌃↓ | ⌃↓ (E05); alias `system.app_windows` |
| `desktop.space_left` | M1 | Win+Ctrl+Left | ⌃← | (E06); aliases `system.space_left`, `desktop.prev` |
| `desktop.space_right` | M1 | Win+Ctrl+Right | ⌃→ | (E07); aliases `system.space_right`, `desktop.next` |
| `desktop.show_desktop` | M1 | Win+D | ⌘F3 (⌘ Mission Control) | ⌘F3 (E09); aliases `system.show_desktop`, `desktop.show` |
| `desktop.new_space` | M1 | Win+Ctrl+D | unsupported (notify) | — |
| `input.switch_language` | M1 | session `win_space` | symbolic 61 | ⌘Space (E10, via `on.windows`), ⇧⌘Space (E10b), ⌃⌥Space (E12); alias `input.next_source` |
| `input.switch_language_reverse` | M1 | Win+Shift+Space | unsupported (notify) | —; alias `input.switch_language_backward` |
| `input.switch_language_previous` | M1 | Win+Ctrl+Space | symbolic 60 (⌃Space) | ⌃Space (E11); alias `input.previous_source` |
| `input.emoji_picker` | M1 | Win+. | ⌃⌘Space | ⌃⌘Space (E15); suggested in the starter: ⌘;; alias `ui.emoji_picker` |
| `clipboard.history` | M1 | Win+V | macOS 26+: seq [symbolic 64, wait 150, ⌘4] (approximate) | starter ⌥⌘V (U04); alias `ui.clipboard_history` |
| `screenshot.screen_to_file` | M1 | Win+PrtScn | ⇧⌘3 | ⇧⌘3 (S01) |
| `screenshot.screen_to_clipboard` | M1 | Win+PrtScn (approximate) | ⌃⇧⌘3 | ⌃⇧⌘3 (S02) |
| `screenshot.region_to_file` | M1 | Win+Shift+S (approximate) | ⇧⌘4 | ⇧⌘4 (S03; decision 7) |
| `screenshot.region_to_clipboard` | M1 | Win+Shift+S | ⌃⇧⌘4 | ⌃⇧⌘4 (S04) |
| `screenshot.toolbar` | M1 | Win+Shift+R (approximate) | ⇧⌘5 | ⇧⌘5 (S07) |
| `launcher.open` | M1 | Win+S | symbolic 64 (⌘Space) | macOS ⌘Space (E10); Windows **unbound** by default (decision 3; the starter file shows `opt+space` commented) |
| `system.lock_screen` | M1 | builtin `lock` (release_all) | ⌃⌘Q | ⌃⌘Q (E01); alias `system.lock` |
| `system.force_quit` | M1 | Ctrl+Shift+Esc (approximate: Task Manager) | ⌥⌘⎋ | ⌥⌘⎋ (D14); aliases `app.force_quit_panel`, `app.force_quit` |
| `system.sleep` | M1 | key `sleep` (VK_SLEEP, release_all); builtin `sleep` if K7 fails | unsupported (M5 builtin) | suggested in the starter: F19 |
| `system.start_menu` | M1 | Ctrl+Esc N | unsupported (notify) | ⌃⎋ (E17) |
| `media.volume_down` | M1 | Remap VolumeDown | volume key | suggested in the starter: F17 |
| `media.volume_up` | M1 | Remap VolumeUp | volume key | suggested in the starter: F18 |
| `media.mute` | M1 | Remap Mute | media key | — |
| `media.play_pause` | M1 | Remap PlayPause | media key | — |
| `keypad.clear` | M1 | Swallow + builtin `ensure_num_lock` | native clear | keypad clear (KY13) |
| `file.move_to_trash` | M1 | Delete | ⌘⌫ (Finder) | file-managers ⌘⌫ (X05); alias `files.trash` |
| `file.duplicate` | M1 | unsupported = block (M2: clipboard-preserving copy/paste) | ⌘D (Finder) | — (X08 binds `block` directly) |
| `file.open_selected` | M1 | Enter | ⌘↓ (Finder) | file-managers ⌘↓ (X02) |
| `file.get_info` | M1 | Alt+Enter (Properties) | ⌘I (Finder) | file-managers ⌘I (X09) |
| `browser.history` | M1 | Ctrl+H (gui) | ⌘Y | browsers ⌘Y (W04); alias `history.show` |
| `browser.downloads` | M1 | Ctrl+J (gui) | ⇧⌘J (Chrome) | browsers (W06); alias `downloads.show` |
| `browser.devtools` | M1 | Ctrl+Shift+I (gui) | ⌥⌘I | browsers (W08); alias `devtools.toggle` |
| `browser.devtools_console` | M1 | Ctrl+Shift+J (gui) | ⌥⌘J | browsers (W09); alias `devtools.console` |
| `browser.view_source` | M1 | Ctrl+U (gui) | ⌥⌘U | browsers (W10); alias `devtools.view_source` |
| `browser.clear_data` | M1 | Ctrl+Shift+Delete | ⇧⌘⌫ | browsers (W15) |
| `browser.home_page` | M1 | Alt+Home | ⇧⌘H | browsers (W05) |
| `browser.bookmarks_manager` | M1 | Ctrl+Shift+O | ⌥⌘B | browsers (W07) |
| `browser.inspect` | M1 | Ctrl+Shift+C | ⌥⌘C | browsers (W11); alias `devtools.inspect` |
| `browser.search_web` | M1 | Ctrl+K | ⌥⌘F | browsers (W13) |
| `samehands.pause_toggle` | M1 | builtin `samehands` | builtin `samehands` | — |
| `samehands.reload` | M1 | builtin `samehands` | builtin `samehands` | — |
| `samehands.reset_keyboard` | M1 | builtin `samehands` (hard release + rehook) | builtin `samehands` | — |
| `samehands.show_status` | M1 | builtin `samehands` | builtin `samehands` | — |
| `vscode:editor.action.moveLinesUpAction` | M1 | Alt+Up | ⌥↑ | VS Code (V01a) |
| `vscode:editor.action.moveLinesDownAction` | M1 | Alt+Down | ⌥↓ | VS Code (V01b) |
| `vscode:editor.action.copyLinesUpAction` | M1 | Shift+Alt+Up | ⇧⌥↑ | VS Code (V02) |
| `vscode:editor.action.copyLinesDownAction` | M1 | Shift+Alt+Down | ⇧⌥↓ | VS Code (V02) |
| `vscode:editor.action.startFindReplaceAction` | M1 | Ctrl+H | ⌥⌘F | VS Code (V04) |
| `vscode:editor.action.outdentLines` | M1 | Ctrl+[ N | ⌘[ | VS Code (V08) |
| `vscode:editor.action.indentLines` | M1 | Ctrl+] N | ⌘] | VS Code (V08) |
| `vscode:editor.action.deleteLines` | M1 | Ctrl+Shift+K | ⇧⌘K | — (examples) |
| `vscode:editor.fold` / `vscode:editor.unfold` | M1 | Ctrl+Shift+[ / ] | ⌥⌘[ / ⌥⌘] | VS Code (V07) |

### 9.4 Later ids (reserved names)

| Milestone | Ids |
|---|---|
| M2 | `app.show_all`, `app.close_all_windows`, `screenshot.window_to_file`, `screenshot.window_to_clipboard`, `screenshot.record_region`, `input.select_source`, `system.display_off`, `terminal.clear`, `terminal.scroll_line_up`/`_down`, `browser.bookmarks_manager`, `browser.search_web`, `browser.home_page`, `launcher.file_search`, `samehands.cheatsheet`, `samehands.explain_last` |
| M3 | Emacs set `text.yank`, `text.transpose`, `text.center_view`; `text.find_misspelled`, `text.spelling_panel`, `text.lookup`, `edit.use_selection_for_find`, `format.copy_style`, `format.paste_style`, `format.align_left`/`_right`/`_center`, `file.rename`, `file.empty_trash`, `file.empty_trash_now`, `file.paste_move`, `file.quick_look`, `nav.go_to_folder`, `nav.home_folder`, `nav.desktop_folder`, `nav.downloads_folder`, `nav.documents_folder`, `nav.computer`, `view.toggle_preview_pane`, `view.icons`, `view.list`, `view.columns`, `view.gallery`, `view.toggle_hidden`, `window.center`, `desktop.space_n`, `system.log_out`, `system.log_out_now`, `system.toggle_dock`, `system.win_chord`, `media.volume_fine_down`/`_up`, `system.sound_settings`, `display.brightness_down`/`_up`, `help.search`, `jetbrains:*`, `excel:*` |
| M5 | `macos.symbolic_hotkey_<n>` (opaque, from the importer) |

### 9.5 Aliases (naming conflicts resolved)

| Concept | Id | Aliases (SH3005) |
|---|---|---|
| Lock | `system.lock_screen` | `system.lock` |
| App switcher | `app.switcher` | `app.switch_next`, `app.switch_prev` |
| ⌘` | `window.cycle_app_windows` / `_reverse` | `window.next_of_app`, `window.prev_of_app`, `window.cycle_same_app` |
| Emoji | `input.emoji_picker` | `ui.emoji_picker` |
| Clipboard history | `clipboard.history` | `ui.clipboard_history` |
| Save/open/new/print | `doc.save`, `doc.save_as`, `doc.open`, `doc.new`, `doc.print` | `file.save`, `file.save_as`, `file.open`, `file.new`, `file.print` (`file.*` is for file-manager items) |
| Close (⌘W) | `window.close` | `doc.close` |
| Input sources | `input.switch_language`, `input.switch_language_previous`, `input.switch_language_reverse` | `input.next_source`, `input.previous_source`, `input.switch_language_backward` |
| Find previous | `edit.find_prev` | `edit.find_previous` |
| ⌘. | `edit.cancel` | `edit.cancel_or_app` |
| Desktops | `desktop.mission_control`, `desktop.space_left/right`, `desktop.show_desktop`, `desktop.app_expose`, `desktop.new_space` | `system.mission_control`, `system.space_left/right`, `system.show_desktop`, `system.app_windows`, `desktop.task_view`, `desktop.next`, `desktop.prev`, `desktop.show` |
| Snap | `window.snap_left/right/maximize` | `window.tile_left/right/fill` |
| Fullscreen | `window.toggle_fullscreen` (maximize = `window.zoom`) | `window.fullscreen` |
| Address bar | `nav.address_bar` | `nav.focus_address` |
| Delete word | `text.delete_word_back`, `text.delete_word_forward` | `text.delete_word_left`, `text.delete_word_right` |
| Kill line | `text.kill_to_line_end` | `text.kill_to_paragraph_end` |
| Trash | `file.move_to_trash` | `files.trash` |
| Force quit | `system.force_quit` | `app.force_quit_panel`, `app.force_quit` |
| Terminal clear | `terminal.clear` | `terminal.clear_scrollback` |
| Parent folder | `nav.parent_folder` | `go.parent_folder` (and `go.*` → `nav.*`) |
| Browser | `browser.history`, `browser.downloads`, `browser.devtools`, `browser.devtools_console`, `browser.view_source` | `history.show`, `downloads.show`, `devtools.toggle`, `devtools.console`, `devtools.view_source` |

---

## 10. Diagnostics

### 10.1 Shape and failure granularity

Every diagnostic has a stable code, a severity (`error`, `warning`, `info`), a byte span (line:column for display), related spans, an optional `os`, and machine-applicable fixes. Failures are as small as possible:

| Granularity | Caused by | Effect |
|---|---|---|
| **File** | SH1001 (syntax), SH2005 (`version`), SH2006 (`requires`), SH2008 (hardened reader) | the file is rejected; its last-good copy is used ([§11.3](#113-hot-reload-and-last-good)) |
| **Bindings of one file** | an invalid `profile.convention` or `profile.output_os` | that file's bindings are disabled; its other tables are kept |
| **Entry** | type errors inside an entry, SH2003 (unknown key in a binding), SH2009, SH3001, SH3002, SH3011, SH3012, SH3014–SH3016, SH3019, SH6002, SH9003, SH9005 | that entry is dropped or disabled; the next candidate wins |
| **Key** | a wrong type or unknown enum value in a settings-like table (`[profile]`, `[profile.unbound]`, `[settings]`, `[engine.<os>]`, `[safety]`, `[keyboard.<id>]` scalars and `.policy`) | that key falls back to the lower layer's value (ultimately the built-in default), SH2001 |
| **Nothing** | warnings and info | applied as written |

Unknown keys outside binding tables warn (SH2002) and are preserved by M2 writers, so an older build never destroys settings a newer one wrote.

### 10.2 Ranges

| Range | Area | Active from |
|---|---|---|
| SH1xxx | TOML syntax (file rejected) | M1 |
| SH2xxx | structure: types, unknown keys, versions, file kinds, unsafe files | M1 |
| SH3xxx | semantics: chords, ids, impl forms, trust | M1 (SH3010 trust: M2) |
| SH4xxx | precedence and conflicts | M1 |
| SH5xxx | cross-OS translation | M1: SH5007, SH5008; rest M2 |
| SH6xxx | host reachability and host state | M1 |
| SH7xxx | importers | M2 (VS Code), M4 (PowerToys) |
| SH8xxx | multi-machine sync | M5 |
| SH9xxx | safety guardrails | M1 |

### 10.3 Codes

| Code | Severity | Meaning |
|---|---|---|
| SH1001 | error (file) | TOML syntax error (all syntax errors are reported at once) |
| SH2001 | error | wrong type or unknown enum value: inside an entry → entry dropped; in a settings-like table → that key falls back to the lower layer; invalid `profile.convention`/`output_os` → the file's bindings disabled |
| SH2002 | warning | unknown key outside binding tables (did-you-mean); also `send` inside an impl (fix: `chord`) and an unknown group trait |
| SH2003 | warning (entry disabled) | unknown or reserved key (`when`) inside a binding or `on.<os>` table |
| SH2004 | warning | `on.<os>` names an OS excluded by `only` (override ignored) |
| SH2005 | error (file) | `version` missing or newer than supported |
| SH2006 | error (file) | `requires` not satisfied by this build |
| SH2007 | info | file kind not loaded in this milestone (`profiles/*.toml`, `*.host.toml`) |
| SH2008 | error (file) | refused by the hardened reader (symlink/junction, several hard links, owner, size, unhydratable cloud placeholder); fix-its in [§2.3](#23-how-the-elevated-worker-reads-your-files) |
| SH2009 | error (entry) | binding has zero or several value forms |
| SH2010 | warning | `[machine]` outside a machine overlay, or `name`/`os` disagree with the file stem / running host |
| SH3001 | error (entry) | chord does not parse (unknown key names get a did-you-mean; duplicate modifier; `super`/`meta` in mac) |
| SH3002 | warning (entry skipped) | unknown action id (global or `user.*`) |
| SH3003 | info/warning (entry inert) | unknown app/group id, or the app has no matcher for this host |
| SH3005 | info | deprecated action-id alias used |
| SH3006 | warning | `delete` in a `mac` chord (did you mean `backspace`?) |
| SH3007 | info | `mac:`/`win:` prefix on an output (read as `macos:`/`windows:`) |
| SH3010 | warning (entry disabled) | not trusted on this machine (M2) |
| SH3011 | error (entry) | `"win"` in a roles table (fix-it: add the key to `windows_key`), or `windows_key` names an unknown key |
| SH3012 | error (entry) | impl form invalid for this host, unknown or non-callable builtin, a chord prefix naming another OS inside `impl.<os>`/`on.<os>`/a session with `os`, or a nested `{ action }` step that cannot lower to keystrokes or text in some context (that context gets Unsupported) |
| SH3013 | warning | `protect`/`source`/`terminal_safe` outside built-in data, or an override of a fixed catalog field (`app`, `aliases`); ignored |
| SH3014 | error (entry) | `unsupported` fallback chain cyclic or deeper than one level; nested-action cycle |
| SH3015 | warning (entry disabled) | `launch`/`open`/`run` before M2 |
| SH3016 | warning (entry disabled) | macro exceeds a `macro_max_*` limit |
| SH3018 | warning (matcher inert) | a matcher whose fields are all empty lists, or that names a `focus_class` and no app |
| SH3019 | error (entry) | a session has more than 12 keys after merging |
| SH3020 | warning | `[rows]` names an unknown row id |
| SH3021 | info (entry inert) | an app-scoped id (`<app id>:<command>`) no layer defines; not a typo |
| SH4001 | warning | duplicate trigger in the same scope, layer and OS |
| SH4002 | info | binding replaced by a higher-ranked one (offers "keep built-in in <scope>") |
| SH4003 | info | global binding shadows a known app or OS shortcut on this host |
| SH4004 | info | a sided row and an either-side row exist for the same chord (the sided row is tried first) |
| SH4005 | warning | a user rule overrides a `protect` safety row (shows what protection is lost) |
| SH4006 | info | a user global `impl.<os>` override is not used in some contexts because a built-in scoped impl is more specific (lists them, with the scoped-impl fix) |
| SH5001 | info (M2) | applied with `rule` confidence |
| SH5002 | warning (M2) | guess or collision on the target: held for review |
| SH5003 | warning (M2) | no mapping on the target (`none`): the unsupported policy applies |
| SH5004 | warning (M2) | two authored bindings translate to the same trigger on the target |
| SH5005 | info (M2) | an applied mapping changed after a catalog or app upgrade |
| SH5006 | warning (M2) | ambiguous lift (several actions at the most specific scope, or a `context_dependent` row): held |
| SH5007 | info | output authored for another OS is inactive on this host until M2; add `on.<host>` to activate now. Also a text on Ubuntu, where a shortcut cannot type one |
| SH5008 | info | the row is written for the other shortcuts than yours (`profile.shortcuts`), so it does nothing |
| SH6001 | warning | trigger reaches a reserved chord that only a mitigation makes usable (`win+…+l` while `DisableLockWorkstation` is set; every ⌘…L chord on the M3 hook-only path without PolicyToggle) |
| SH6002 | error (entry) | trigger can never be reached on this host now: Ctrl+Alt+Del in any spelling the map produces (⌃⌥⌦, ⌥⌘⌦, either Option); Win+…+L through a Windows-key-role key while `DisableLockWorkstation` is unset. The entry stays in the file and activates when HostFacts change |
| SH6003 | warning | trigger needs a key invisible on this host (Fn) |
| SH6004 | warning | the map makes two physical keys indistinguishable (CapsLock → 00 1D; both Cmd keys → E0 1D; `cmd_scan = "ControlLeft"` with Control keeping `lctrl`): sided triggers merge, releasing either key releases the modifier; fixed on the M3 hook-level path |
| SH6005 | warning | trigger uses a role no key realizes on this host (`rcmd` while Right Cmd is the Windows key; `rctrl` on an Apple keyboard; `win` on macOS) |
| SH6010 | warning | `DisableLockWorkstation` is set: `system.lock_screen` may fail |
| SH6011 | warning | keyboard settings need a different below-hook map: shows the bytes and names each key that keeps its applied role until `scancode-map apply` + Restart |
| SH6012 | warning | Windows input-language hotkeys (Left Alt+Shift / Ctrl+Shift) are enabled; masked; `setup` can turn them off |
| SH6013 | error (engine) | some key has the Cmd role but the active map realizes it for none: engine pass-through, tray "Restart required" |
| SH6014 | warning | VirtualBox's Host key is Right Ctrl (`GUI/Input/HostKeyCombination` = 163 or unset), which the Cmd key produces under the map: choose another Host key in VirtualBox (or `cmd_scan = "ControlLeft"`, with its trade-off) |
| SH6015 | info | `[device."…"] enabled = false` on a system that cannot tell keyboards apart: the entry does nothing |
| SH7001 | warning (M4) | importer: a source row is dead (never fires) and is not proposed |
| SH7003 | info (M4) | importer: near-miss output ("did you mean Win+Shift+S?") |
| SH8001 | warning (M5) | sync conflict-copy file detected |
| SH8002 | warning (M5) | file written by a newer schema than another machine can read |
| SH8003 | info (M5) | a machine snapshot is stale (offer `machine retire`) |
| SH9001 | error | empty `panic_chords` without `allow_no_panic_chord` (default restored) |
| SH9002 | error | panic chord unreachable or unsafe ([§3.5](#35-safety)) |
| SH9003 | error (entry) | global unmodified essential key blocked, or remapped with no other key producing its function (including the last Escape), without `unsafe_ok = true` |
| SH9004 | warning | `unsafe_ok = true` used (shown at every load) |
| SH9005 | error (entry) | an essential key given a role it does not already have, without `unsafe_ok = true` |
| SH9006 | error (apply refused) | the generated map leaves no key producing Shift, makes a panic chord unreachable, or lets a Cmd-role key produce Win |
| SH9007 | info | `windows_key = "none"`: no Windows key; consider binding `launcher.open` |
| SH9008 | warning | no panic chord (`allow_no_panic_chord = true` with an empty list); shown at every start |
| SH9009 | warning | `mask_bare_modifier_release = false` while input-language hotkeys are enabled |
| SH9010 | warning | `mask_engine_releases = false`: engine-made Alt/Win releases may open the menu bar or Start |
| SH9011 | warning | `mask_vk` is not in the unassigned-VK allow-list |
| SH9012 | warning | single-key panic chord: every press resets the keyboard, bindings on it never fire |

---

## 11. Compile pipeline, hot reload and last-good

### 11.1 Stages

The same pure, deterministic pipeline runs on the worker's config thread (T5) and in `samehands check`/`explain`. Nothing runs on the hook thread.

| # | Stage | Detail | Diagnostics |
|---|---|---|---|
| 1 | Discover and read | config root ([§2.2](#22-locations)); `samehands.toml`, `machines/<overlay>.toml`; hardened reads; built-in data via `include_str!` | SH2008 |
| 2 | Parse | `toml::de::DeTable::parse_recoverable`: every syntax error at once; a bad file keeps that file's last-good | SH1001 |
| 3 | Structure | each top-level entry converted alone from the spanned tree; `serde_ignored` collects unknown keys; string-or-table values via `serde_untagged::UntaggedEnumVisitor` (never derived `#[serde(untagged)]`, which loses spans) | SH2xxx |
| 4 | Semantics | chords, ids, args, `requires`, `version` | SH3xxx, SH2005/2006 |
| 5 | Merge layers | [§5.1](#51-merging-layers); `[rows]` applied | SH3018, SH3019 |
| 6 | Materialize per host | [§5.2](#52-materialize-per-host) | SH5007, SH5008, SH2004 |
| 7 | Rank and flatten | [§5.3](#53-rank); each context = app → groups by priority → global, one winner per (role set, key, side requirement) plus per `tap:` side | SH4001–SH4006 |
| 8 | Reachability | logical trigger → physical keys via **live roles** (from stage 11) and the **active** map; Fn invisible; reserved patterns per HostFacts | SH6001–SH6005 |
| 9 | Lower | impl lookup ([§5.5](#55-implementation-lookup)) and lowering ([§5.7](#57-lowering)) per context; nested actions spliced; Identity and passthrough rules; capacities and macro caps; `applies_in` | SH3012–SH3016, SH3021 |
| 10 | Fallbacks | `[profile.unbound]` + group/app overrides → 64-entry table per context ([§5.6](#56-unbound-chords-fallback-table)) | — |
| 11 | Keyboard | desired roles (built-in + overrides + `windows_key` + remap) and desired map ([§3.6.3](#363-the-generated-below-hook-map)); compared key by key with the active map → live roles, policies, premap, impossible scans, gate | SH6004, SH6011, SH6013 |
| 12 | Safety | guardrails ([§0.2](#02-what-is-not-a-setting)) | SH9xxx |
| 13 | Emit | `Arc<EngineConfig>` + diagnostics + explain index (each engine binding has an origin: file, line, column, layer, scope, row id) | — |

**Crate surface** (`samehands-config` is pure: no file IO, builds for wasm32):

```rust
pub struct SourceFile<'a> { pub name: &'a str, pub kind: FileKind, pub text: &'a str, pub from_last_good: bool }
pub enum FileKind { Builtin, User, Machine, Local /* M2: Imported; M5: HostSnapshot */ }
pub struct HostFacts { pub host: Os, pub below_hook: ActiveMap, pub map_state: MapState, pub lock_disabled: bool }
pub struct AdvisoryFacts {             // diagnostics only (SH6010, SH6012, SH6014, SH9009); never change compiled output
    pub input_hotkeys_enabled: bool, pub virtualbox_host_key_is_rctrl: Option<bool>, pub kbm_enabled_with_rows: bool,
}
pub fn compile(files: &[SourceFile], facts: &HostFacts, advisory: &AdvisoryFacts, generation: u32) -> CompileOutput;
pub struct CompileOutput {
    pub config: Arc<EngineConfig>,     // always produced: rejected files are absent or replaced by their last-good
    pub diagnostics: Vec<Diagnostic>,
    pub rejected: Vec<FileId>,         // files that failed at file granularity (caller substitutes last-good)
    pub desired_map: ScancodeMap,      // for `scancode-map apply|status` and SH6011
    pub explain: ExplainIndex,
}
```

`HostFacts` is read by the worker and by the CLI from the registry, `%ProgramData%\samehands\machine\journal.json` and `state.json` (or forced with `--assume-map`).

### 11.2 Built-in data checks (CI)

- Every file under `data/` loads with no SH1xxx/SH2xxx/SH3xxx error or warning (info allowed).
- Planned, `xtask catalog-lint`: terminal safety of `all` actions ([§5.8](#58-terminals-and-applies_in)).
- Planned, `xtask provenance`: `source` URLs on allow-listed domains.
- Unverified impl count reported per host.
- Builtin names: every `builtin` in every built-in file, bound or not, for every OS and scoped impl, is in `Call::BUILTINS` and lowers with its `args` (a walk over the raw TOML, plus the compiler's SH3012 check above); every table entry lowers to a call of its own and no other name lowers (unit tests in `samehands-core`).

### 11.3 Hot reload and last-good

1. **Watch.** The tray thread (T0) runs `notify` 8.2 with `notify-debouncer-full` 0.7 on the config root **directory** (editors and sync clients save by replace/rename), recursively for `machines\`. Only known names pass the filter; editor temporaries are ignored. A watcher error or overflow triggers a full re-read.
2. **Debounce** about 250 ms, then post a compile request to T5 (the M1 exit criterion is ≤ 1 s from save to applied).
3. **Read** with the hardened reader; retry sharing violations 5 times with 50 ms backoff; skip if the content hash is unchanged.
4. **Compile** ([§11.1](#111-stages)). For a file that failed at file granularity, the loader substitutes that file's last-good copy and recompiles; with no last-good copy, the file is absent (lower layers apply).
5. **Publish.** `Control::SetConfig(Arc<EngineConfig>)`, one atomic bundle (premap, live roles, policies, keymap, resolver, engine options, safety). The engine applies it immediately: bindings are latched at press time with their exact release ops, so a swap is safe at any moment; a change of the keyboard hash forces a hard release. The context thread re-resolves the foreground with the new resolver. The engine acks with `ConfigApplied { generation }`.
6. **Persist.** On publish, copy each file that compiled without file-level failure, to `%ProgramData%\samehands\<user>\last-good\`.
7. **Report.** Any error-severity diagnostic → tray Error badge with the first diagnostic in the tooltip (file:line:column and our own message, never file text); `samehands check` shows the full list. Warnings and info do not change the badge.
8. **What reload cannot do in M1.** Changes to `windows_key`, roles, `cmd_scan` or `[keyboard.<id>.remap]` change the *desired* map only: the engine keeps running with live roles and SH6011 until `samehands scancode-map apply` + Restart.
9. **Startup** runs the same compile. A rejected file with a last-good copy uses it; without one, the configuration runs from the remaining layers (built-in defaults) with the Error badge. The keyboard keeps working in every case: the panic chord, `windows_key` passthrough and the map's "Cmd = Ctrl" degradation do not depend on the user's file.

### 11.4 `xtask docs-toml`

Every fenced `toml` block under `docs/` is loaded on its own through `samehands-config`, as the file kind named by a `# kind: builtin | user | machine | local` line among its leading comments (default `user`). A block fails on any **error**-severity diagnostic; warnings and info pass (a block may reference an app or id defined elsewhere). A `# expect: SH<code>[, SH<code> …]` line inverts the check for documented mistakes: the block passes only if it produces every listed code. `# kind: foreign` marks a block that is not a Same Hands file (a Cargo or cargo-deny manifest); it is checked for TOML 1.0 syntax only.

---

## 12. CLI commands that read the configuration

M1 binary `samehands.exe` (console, Medium, offline; no IPC to the daemon). Admin commands self-elevate per command.

| Command | M | Reads | Behaviour |
|---|---|---|---|
| `samehands check [--config <dir>] [--assume-map active\|none] [--format human\|json] [--deny-warnings]` | M1 | config root, built-in data, HostFacts | full compile for this host; prints every diagnostic with file:line:column, fixes and a summary. Exit 0 = no errors, 1 = errors, 2 = warnings with `--deny-warnings`. Usable in a dotfiles CI |
| `samehands explain <chord> [--app <id> \| --exe <name> \| --context global\|group:<id>] [--assume-map …] [--all]` | M1 | same | physical keys → live roles → context chain → ranked candidates → winning row → impl lookup step → engine binding → what the OS receives, each with its origin; `--all` also lists losing candidates and the fallback slot |
| `samehands data dump <dir>` | M1 | built-in data | writes every embedded `data/` file to `<dir>` (refuses a non-empty directory) |
| `samehands config path` | M1 | lookup inputs | config root and which lookup step chose it, overlay name and file, local `machine.toml`, last-good folder |
| `samehands scancode-map status\|apply\|remove` | M1 | keyboard settings, journal, registry | `status`: desired vs active bytes, map state, keys waiting for the Restart (SH6011); `apply`: refuses on SH9006, journals, writes the backup `scancode-map-original.reg` (at the start of an apply cycle), writes the map, asks for a Restart and prints both ways back; `remove [--force]`: restores the journaled original (or deletes the value); without a journal that records an applied value it refuses a map whose entries differ from the generated one, unless `--force` |
| `samehands setup` | M1 | — | writes the starter `samehands.toml` if absent ([§13.1](#131-the-starter-file)), sets `overlay`/`machine_id`, offers the input-hotkey change (journaled) |

**`--assume-map`**: `active` = assume the map generated from the current configuration is active (as after `apply` + Restart); `none` = no map. Default: read the real state.

**`check --format json`** emits one object per diagnostic: `{ "code", "severity", "message", "file", "line", "col", "end_line", "end_col", "os", "related": [{ "file", "line", "col", "message" }], "fixes": [{ "title", "edits": [...] }] }`, then `{ "summary": { "errors", "warnings", "info" } }`.

Example outputs (shape is normative; exact wording is not):

```text
$ samehands explain "cmd+c" --app windows-terminal
chord      cmd+c (mac)   host windows · keyboard apple · map active
physical   MetaLeft + KeyC  ->  hook sees ControlRight (cmd Native) + KeyC
context    app:windows-terminal -> group:terminals -> group:literal-control -> global          mode active · traits terminal
winner     edit.copy   builtin global   tier 0   data/profiles/mac.toml:24:1   row A02
impl       edit.copy -> catalog scoped app:windows-terminal   fidelity exact
binding    Keys [Ctrl+Insert] with exact modifiers (repeats)
edit       copy the row into samehands.toml and change it, or write "unbind" / "block"

$ samehands explain "opt+cmd+left" --app chrome --all
winner     window.snap_left   user global   tier 2   samehands.toml:37:7   row U05a
lost       tab.prev   builtin group:browsers   tier 0   data/profiles/mac.toml:204:1   row W03a
impl       window.snap_left -> catalog impl.windows   fidelity exact
binding    Keys [Win+Left] with exact modifiers (once)

$ samehands check
config root  C:\Users\you\AppData\Roaming\samehands (default)   overlay desktop
host facts   map Active   lock_disabled no   input hotkeys on (SH6012)
samehands.toml:41:1  warning SH4005  "cmd+d" in group file-managers overrides protected row X08: Cmd+D in File Explorer becomes Ctrl+D (delete)
summary      0 errors, 2 warnings, 4 info        exit 0
```

**M2 additions** (canonical CLI surface): `config validate` (alias of `check`), `check --host macos|all`, `explain --host macos`, `map --preview [--machine <name>]`, `bind`/`unbind <chord> … [--app] [--os]` (toml_edit writes), `record [--native]`, `review`, `trust list|approve|revoke`, `apps list|identify|link`, `actions list|show`, `config migrate`, `import vscode`. M4: `import powertoys`, `doctor`. M5: `machine list|retire`, `config resolve-conflicts`.

---

## 13. Worked examples

Each block is one file. User files are `%APPDATA%\samehands\samehands.toml` unless the `# kind:` comment says otherwise. Blocks that document mistakes carry `# expect:`.

| Scenario | Example |
|---|---|
| Your starting point | [§13.1](#131-the-starter-file) |
| Rebind, unbind, block, revert, disable on one OS | [§13.2](#132-rebind-unbind-block-revert-disable-on-one-os) |
| Built-in rows by id; tags | [§13.3](#133-built-in-rows-by-id-and-tags) |
| Cmd+Space / launcher (decision 3) | [§13.4](#134-cmdspace-and-the-launcher) |
| The Windows key (decision 5) | [§13.5](#135-the-windows-key) |
| Keyboard roles and policies | [§13.6](#136-keyboard-roles-and-policies) |
| Remapping and disabling keys | [§13.7](#137-remapping-and-disabling-keys) |
| Per-app and per-group rules, new apps | [§13.8](#138-per-app-and-per-group-rules) |
| Terminals | [§13.9](#139-terminals) |
| Explorer/desktop safety rows | [§13.10](#1310-file-explorer-and-desktop-safety-rows) |
| Games and remote sessions | [§13.11](#1311-games-and-remote-sessions) |
| Text, macros, your own actions, built-ins | [§13.12](#1312-outputs-text-macros-your-own-actions-built-ins) |
| Per-OS and per-app implementation overrides | [§13.13](#1313-per-os-and-per-app-implementation-overrides) |
| Authored on one OS, applied on the other | [§13.14](#1314-authored-on-one-os-applied-on-the-other) |
| Unbound policies | [§13.15](#1315-unbound-chord-policies) |
| Lone taps | [§13.16](#1316-lone-modifier-taps) |
| Held sessions | [§13.17](#1317-held-sessions) |
| Engine and masking knobs | [§13.18](#1318-engine-and-masking-knobs) |
| Panic chord | [§13.19](#1319-panic-chord) |
| Machine overlay; local state | [§13.20](#1320-machine-overlay), [§13.21](#1321-local-state) |
| Mistakes → diagnostics | [§13.22](#1322-mistakes-and-the-diagnostics-they-produce) |

### 13.1 The starter file

Written by `samehands setup` and by the settings app with the first change. The same text appears in [profiles/mac-on-windows.md §20](profiles/mac-on-windows.md#20-starter-samehandstoml).

```toml
# kind: user
# Same Hands settings: %APPDATA%\samehands\samehands.toml
# The settings app edits this file and keeps your comments; a saved change works within a second.
# Every built-in shortcut has this same form: `samehands data dump <folder>` writes them all out.
# To change one, copy its row here. "unbind" gives the keys back to Windows, "block" makes them do nothing,
# and [rows] switches built-in rows by id: disable = ["W03a"], enable = [...].
version = 1

[profile]
shortcuts  = "mac"
convention = "mac"
keyboard   = "apple"

# The key that stays the real Windows key (Start, Win+E, Win+L ...): Right Cmd. "none" makes both Cmd keys Cmd;
# another key works too ("AltRight"), or several (["MetaRight", "CapsLock"]). After a change run
# `samehands scancode-map apply` and Restart.
[keyboard.apple]
windows_key = "MetaRight"

# Four extras that go further than a Mac does. Delete any you do not want.
[bind]
"shift+cmd+v"   = { action = "edit.paste_plain", id = "U01", only = ["windows"] }   # the Mac's Opt+Shift+Cmd+V works too
"opt+cmd+v"     = { action = "clipboard.history", id = "U04", only = ["windows"] }  # Win+V
"opt+cmd+left"  = { action = "window.snap_left", id = "U05a", only = ["windows"] }  # browser tabs: Shift+Cmd+[ and ]
"opt+cmd+right" = { action = "window.snap_right", id = "U05b", only = ["windows"] }
# More ideas (remove the # to use them):
# "cmd+;"       = "input.emoji_picker"    # Ctrl+Cmd+Space, the Mac's own keys, opens it too
# "opt+space"   = "launcher.open"
# "f17"         = "media.volume_down"     # the keys above the number pad
# "f18"         = "media.volume_up"
# "f19"         = "system.sleep"

# Built-in rows that are off: F13 = region screenshot (KY02), F16 = mute (KY05), and the Emacs keys that delete:
# Ctrl+D, Ctrl+H, Ctrl+K, Ctrl+O and Cmd+Forward Delete. Outside a text field those can delete the selected
# files, mail, cells or slides.
# [rows]
# enable = ["KY02", "KY05", "C07", "C08", "C09", "C11", "B18"]

# Same Hands steps aside while a listed game is in front:
# [group.games.match]
# windows = { exe = ["eldenring.exe"] }

[safety]
panic_chords = [["ShiftLeft", "ShiftRight", "Escape"]]   # resets the keyboard; again within 3 s pauses Same Hands
```

The snap rows win in Chrome because they are user-layer global rows (tier 2) and the browser rows W03a/W03b are built-in group rows (tier 0); SH4002 lists the replaced rows. Deleting U05a/U05b brings Chrome's ⌥⌘←/→ tab switching back.

### 13.2 Rebind, unbind, block, revert, disable on one OS

```toml
# Rebind, the three edit verbs, and per-OS withdrawal
version = 1

[bind]
"ctrl+cmd+f" = "window.zoom"              # rebind: maximize toggle instead of fullscreen (row D13 replaced)
"cmd+h"      = "unbind"                   # "Stop translating": Windows gets native Ctrl+H; macOS keeps Hide
"cmd+e"      = "block"                    # "Make it do nothing", on every OS
"cmd+m"      = { action = "window.minimize", enabled = false }   # parked: not a candidate, built-in D09 applies
# "Revert my change" = delete your row; the built-in row returns.

# Withdraw one binding on one OS: on Windows the next candidate (built-in S07, Win+Shift+R) applies again.
[bind."shift+cmd+5"]
action = "screenshot.region_to_clipboard"
[bind."shift+cmd+5".on.windows]
disabled = true
```

`explain "cmd+h"` shows the winner `unbind` (user global) and then the fallback: slot `cmd`, policy `translate`, Cmd Native → Native: the OS sees Ctrl+H.

### 13.3 Built-in rows by id and tags

```toml
# Switch built-in rows off/on without restating them; drop a family by tag
version = 1

[profile]
disable_tags = []                         # e.g. ["emacs"] drops the Emacs-style Control rows C01-C14f

[rows]
disable = ["W03a", "W03b", "X05"]         # browser Option+Cmd+arrows tab rows; Explorer Cmd+Backspace = Delete
enable  = []                              # rows shipped with enabled = false ("optional" rows) go here
```

### 13.4 Cmd+Space and the launcher

Default (decision 3): ⌘Space = switch input language on Windows (held Win+Space; Shift reverses), Spotlight on the Mac; `launcher.open` is unbound on Windows.

```toml
# Add a launcher chord and tune the held language switch
version = 1

[bind."opt+space"]
action = "launcher.open"                  # Win+S on Windows; macOS: whatever Spotlight is set to (symbolic 64)

[session.win_space]
max_duration_ms = 10000                   # end a forgotten Cmd+Space hold sooner
```

```toml
# Undo decision 3 on this setup: Cmd+Space opens Search everywhere, Ctrl+Option+Space (E12) switches language
version = 1

[bind."cmd+space"]
action = "launcher.open"                  # user global row beats the built-in E10 (and its on.windows override)

# Variant instead of a held session: one plain Win+Space tap per press (uncomment, and drop the row above)
# [bind."cmd+space"]
# action = "launcher.open"
# [bind."cmd+space".on.windows]
# send = "windows:win+space"
```

### 13.5 The Windows key

Default (decision 5): only Left Cmd is remapped below the hook; Right Cmd stays the native Windows key. Each variant below is one `windows_key` value; the map bytes are in [§3.6.3](#363-the-generated-below-hook-map). All need `samehands scancode-map apply` + Restart in M1; until then keys keep their applied roles (SH6011).

```toml
# Choose which key is the Windows key (pick ONE line)
version = 1

[keyboard.apple]
windows_key = "MetaRight"                 # default: Right Cmd is the Windows key
# windows_key = "none"                    # no Windows key: both Cmd keys are Cmd (SH9007 suggests a launcher chord)
# windows_key = "AltRight"                # Right Option becomes the Windows key; Right Cmd becomes Cmd
# windows_key = ["MetaRight", "CapsLock"] # two Windows keys
```

```toml
# Keep the Windows key but customize its chords and its tap (the Win role is data like everything else)
version = 1

[bind]
"win+q"   = "app.quit"                    # Right Cmd+Q = quit the front app instead of Windows Search
"win+x"   = "block"                       # Right Cmd+X does nothing (no Start opens: the release is masked)
"tap:win" = "block"                       # a lone Right Cmd tap no longer opens Start

[profile.unbound]
win = "passthrough"                       # default; "block" makes every unbound Win chord do nothing
```

```toml
# Make CapsLock a Windows key through a remap (the source takes the target's role and Windows-key status)
version = 1

[keyboard.apple.remap]
CapsLock = "MetaRight"                    # CapsLock now produces Right Win, like Right Cmd (SH6004: the two are
                                          # indistinguishable, harmless since both are Windows keys);
                                          # windows_key = ["MetaRight", "CapsLock"] keeps them distinct (Left Win)
```

A `win+l` binding is refused (SH6002) while `DisableLockWorkstation` is unset, because Windows locks before any hook sees the key; pressing Right Cmd+L locks the PC, which is correct for a Windows key.

### 13.6 Keyboard roles and policies

```toml
# Roles: CapsLock acts as Control on both OSes; Right Option gets no role; Option+click works now
version = 1

[keyboard.apple.roles.mac]
CapsLock = "lctrl"                        # M1: realized below the hook as Left Ctrl (SH6004: indistinguishable
                                          # from physical Control); M3: hook-level, distinct
AltRight = "none"                         # Right Option produces Alt at the OS but bindings never see it held

[keyboard.apple.policy]
option         = "lazy"                   # Windows sees Option only when a chord needs it: no menu opens after a
                                          # lone tap, but Option+click does nothing; default "native"
tap_timeout_ms = 300                      # a role key held longer than this is not a lone tap
```

```toml
# VirtualBox users: move Cmd off Right Ctrl (VirtualBox's default Host key) and keep Control distinct
version = 1

[keyboard.apple.policy]
cmd_scan = "ControlLeft"                  # Cmd keys produce Left Ctrl below the hook

[keyboard.apple.roles.mac]
ControlLeft = "rctrl"                     # physical Control now produces Right Ctrl, so the premap can tell them
                                          # apart; it becomes VirtualBox's Host key instead, so changing the Host
                                          # key in VirtualBox (SH6014) remains the better fix
```

### 13.7 Remapping and disabling keys

```toml
# Remaps (below the hook in M1: `samehands scancode-map apply` + Restart)
version = 1

[keyboard.apple.remap]
CapsLock = "Escape"                       # a swap: a key still produces Escape, so no unsafe_ok is needed
Escape   = "CapsLock"
F16      = "none"                         # disable a key entirely
F15      = { to = "PrintScreen", only = ["windows"], note = "PrtScn opens Snipping Tool on Windows 11" }
```

```toml
# Removing the last Escape is your choice, acknowledged per entry (SH9003 without unsafe_ok)
# expect: SH9004
version = 1

[keyboard.apple.remap]
Escape = { to = "F20", unsafe_ok = true, note = "spare key for an app hotkey" }
# No key produces Escape any more. The default panic chord still works: it names the physical Escape key,
# which the premap still identifies because no other key produces F20. (A target that another key already
# produces, e.g. "Backquote", would make the two keys indistinguishable: SH6004, and SH9002 for the panic chord.)
```

### 13.8 Per-app and per-group rules

```toml
# App rules, a new app with matchers on both OSes, extending groups
version = 1

[app.vscode.bind]                                   # app id is cross-OS: Code.exe / com.microsoft.VSCode
"shift+cmd+k" = "vscode:editor.action.deleteLines"
"ctrl+`"      = "passthrough"                       # VS Code's own Toggle Terminal (native Control)

[app.vscode.unbound]
cmd = "translate"                                   # per-app unbound policy (same as the default here)

[app.obsidian]                                      # an app the built-in registry does not know
name   = "Obsidian"
groups = ["editors"]

[app.obsidian.match]
windows = { exe = ["Obsidian.exe"] }
macos   = { bundle_id = ["md.obsidian"] }           # on a Mac

[app.obsidian.bind]
"opt+cmd+left"  = "nav.back"                        # app rule beats the starter snap row, in Obsidian only
"opt+cmd+right" = "nav.forward"

[group.browsers]
add     = ["vivaldi"]                               # extend a built-in group
exclude = ["brave"]                                 # trim it (exclude wins over add and over an app's `groups`)

[app.vivaldi]
name = "Vivaldi"
[app.vivaldi.match]
windows = { exe = ["vivaldi.exe"] }
macos   = { bundle_id = ["com.vivaldi.Vivaldi"] }
```

### 13.9 Terminals

The Terminals page of the settings app writes the `[app.<id>]` entries: a click into the terminal gives it the program file and the class name of the control.

```toml
# Terminals: add one, let single chords through, restore Cmd+Z in PowerShell-only Windows Terminal
version = 1

# A terminal Same Hands does not know. `terminals`: Cmd+C -> Ctrl+Insert, Cmd+V -> Shift+Insert, Cmd+A/T/W/Z ->
# swallowed. `literal-control`: Control stays literal (T24), or the Emacs-style Control rows reach it. Add
# `ctrl-shift-c-terminals` for one that copies with Ctrl+Shift+C.
[app.rio]
name   = "Rio"
groups = ["terminals", "literal-control"]
[app.rio.match]
windows = { exe = ["rio.exe"] }

# The terminal inside an app: the same, while the control with this class name has the keyboard. It is the one of
# xterm.js, which most of them are built on.
[app.kiro-terminal]
name   = "Kiro: terminal"
groups = ["terminals", "app-terminals", "literal-control"]
[app.kiro-terminal.match]
windows = { exe = ["Kiro.exe"], focus_class = ["xterm-helper-textarea"] }

[group.terminals.bind]
"cmd+r" = "passthrough"                   # Cmd+R reaches the shell as Ctrl+R (reverse history search)
"opt+f" = "passthrough"                   # the shell sees Alt+F (word forward), never a bare F

# Cmd+Z is blocked in terminals in M1 (a WSL tab would get Ctrl+Z = suspend). PowerShell-only users:
[[action."edit.undo".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+z" }       # user scoped impls outrank the catalog's

# Opt-in Kinto-style fallback (unlisted Cmd+X -> Ctrl+Shift+X); not recommended, shown for syntax:
# [group.terminals.unbound]
# cmd = { materialize = "windows:ctrl+shift" }
```

### 13.10 File Explorer and desktop safety rows

```toml
# Override a protected safety row deliberately (SH4005 warns what protection is lost)
version = 1

[group.file-managers.bind]
"cmd+d" = "unbind"                        # Cmd+D in Explorer now falls to the unbound policy = Ctrl+D (delete!)

[group.shell-surfaces.bind]
"cmd+q" = "passthrough"                   # Cmd+Q on the desktop reaches Windows as Ctrl+Q instead of being swallowed (D06s)
```

### 13.11 Games and remote sessions

```toml
# Game and remote lists
version = 1

[group.games.match]                                 # mode = off: the engine unhooks while one is in front
windows = { exe = ["eldenring.exe", "Cyberpunk2077.exe"] }   # absolute paths go in the machine overlay

[group.remote]
exclude = ["msrdc"]                                 # msrdc also hosts WSLg windows: translate them locally

[app.mstsc]
mode = "active"                                     # translate inside Remote Desktop instead of raw passthrough
```

### 13.12 Outputs: text, macros, your own actions, built-ins

```toml
# Every output form a binding can take in M1
version = 1

[bind]
"ctrl+opt+cmd+m" = { text = "Best regards,\nAlex" }          # 18 UTF-16 units -> script; typed with every
                                                             # modifier released, "\n" as an Enter tap
"ctrl+opt+cmd+c" = { seq = [{ action = "edit.select_all" }, { action = "edit.copy" }] }   # portable macro
"ctrl+opt+cmd+v" = "user.paste_twice"                        # an action of your own, defined below
"ctrl+opt+cmd+n" = { seq = ["windows:ctrl+n", { wait_ms = 300 }, { text = "TODO: " }] }   # Windows-native
                                                             # steps; inactive on the other systems (SH5007)
"f13"            = { send = "windows:win+shift+s", note = "Windows-native output" }
"f14"            = "system.lock_screen"                      # built-in function (LockWorkStation, on release)
"f15"            = "samehands.pause_toggle"                   # Same Hands' own functions

[app.vscode.bind]
"ctrl+opt+cmd+z" = "vscode:workbench.action.toggleZenMode"   # app command defined below, bound in VS Code only

[action."user.paste_twice"]
title        = "Paste twice"
impl.windows = { seq = [{ action = "edit.paste" }, { action = "edit.paste" }] }
impl.macos   = { seq = [{ action = "edit.paste" }, { action = "edit.paste" }] }

[action."vscode:workbench.action.toggleZenMode"]   # a VS Code command the catalog lacks; app implied by prefix
title        = "VS Code: Toggle Zen Mode"
impl.windows = { seq = ["ctrl+k", "z"] }           # chords inside impl.<os> are native to <os>: no prefix needed
impl.macos   = { seq = ["cmd+k", "z"] }

[action."user.minimize_front"]
title        = "Minimize the front window"
impl.windows = { builtin = "syscommand", args = { command = "minimize" } }
impl.macos   = { chord = "cmd+m" }
```

Nested action steps lower per context: `user.paste_twice` uses each context's own paste (Ctrl+V in GUI apps, Ctrl+Shift+V in Windows Terminal, Shift+Insert in other terminals). In a terminal without its own select-all row (e.g. WezTerm, where `edit.select_all` is blocked) the select-all-and-copy macro is swallowed as a whole, never run halfway; in Windows Terminal it runs as Ctrl+Shift+A, Ctrl+Insert.

### 13.13 Per-OS and per-app implementation overrides

```toml
# Per-OS triggers and bindings, and how an action runs on one OS or in one app
version = 1

# Per-OS trigger: Fn is invisible on this Windows keyboard (SH6003), so Windows uses another chord.
[bind."fn+ctrl+left"]
action = "window.snap_left"
[bind."fn+ctrl+left".on.windows]
trigger = "ctrl+opt+cmd+left"

# Windows-only binding.
[bind."ctrl+opt+cmd+e"]
action = "desktop.new_space"              # Win+Ctrl+D; on macOS the action is unsupported (notify)
only   = ["windows"]

# How a catalog action runs on ONE OS (impl tables use `chord`; bindings use `send`).
[action."clipboard.history".impl.macos]
chord = "shift+cmd+c"                     # e.g. a third-party clipboard manager on the Mac

# Change a Windows lowering everywhere (a global impl override; SH4006 lists contexts where scoped impls win).
[action."launcher.open".impl.windows]
chord = "win+alt+space"                   # e.g. PowerToys Command Palette instead of Windows Search

# How a catalog action runs in ONE app on ONE OS (user scoped impl; beats catalog scoped impls).
[[action."edit.redo".scoped]]
scope        = "app:obsidian"
impl.windows = { chord = "ctrl+shift+z" }

# Field overrides on a catalog action.
[action."window.minimize"]
fire_on = "release_all"                   # minimize only after every key of the chord is up
```

### 13.14 Authored on one OS, applied on the other

```toml
# A custom VS Code shortcut authored on the Mac, applied on Windows (decision 4)
version = 1

# Preferred: a semantic app command, lowered per host from the catalog.
# Shift+Alt+Down on Windows, Shift+Option+Down on a Mac.
[app.vscode.bind."cmd+d"]
action = "vscode:editor.action.copyLinesDownAction"
note   = "duplicate line"

# Raw form, as the M2 recorder stores an output it could not lift: the chord authored on the Mac.
# M1 on Windows: inactive (SH5007). M2: lifted through the VS Code catalog -> Shift+Alt+Down, applied.
[app.vscode.bind."ctrl+shift+cmd+d"]
send = "macos:shift+opt+down"
from = "macbook"

# The same raw form, active on Windows today through an explicit per-OS override (what "Accept" writes in M2).
[app.vscode.bind."ctrl+opt+cmd+d"]
send = "macos:shift+opt+up"
[app.vscode.bind."ctrl+opt+cmd+d".on.windows]
send = "windows:shift+alt+up"

# A hotkey deliberately set identically in a cross-platform app: no semantic translation
# (M2 keeps slot names: ctrl->ctrl, opt->alt).
[bind."ctrl+opt+cmd+r"]
send      = "macos:ctrl+opt+shift+f12"
translate = "same"
```

### 13.15 Unbound chord policies

```toml
# What happens to chords nothing binds
version = 1

[profile.unbound]
cmd       = "translate"                   # default: unbound Cmd+X -> Ctrl+X on Windows
opt       = "block"                       # unbound Option+letter does nothing (no Alt menus)
ambiguous = "notify"                      # Control+Cmd chords: swallow + balloon instead of silent block

[app.chrome.unbound]
opt = "translate"                         # but in Chrome, unbound Option+X still sends Alt+X
```

### 13.16 Lone modifier taps

```toml
# Lone taps of role keys
version = 1

[bind]
"tap:ropt" = "input.switch_language"      # a lone Right Option tap = one Win+Space (next input language)
"tap:lopt" = "input.switch_language_previous"

[app.vscode.bind]
"tap:ropt" = "block"                      # taps are scoped like any binding: in VS Code a lone Right Option does nothing

[engine.windows]
option_tap = "none"                       # what an unbound lone Option tap does ("alt" = send a bare Alt tap)
```

### 13.17 Held sessions

```toml
# Edit a built-in session and define one of your own
version = 1

[session.alt_tab]
max_duration_ms = 15000                   # end a forgotten Cmd+Tab session sooner

[session.alt_tab.keys]                    # merged per key: tab, grave, escape ... stay
q    = "tap_once:delete"                  # opt in: Q closes the highlighted window (bypasses the Cmd+Q guards)
down = "remove"                           # Down now ends the session, then acts normally

[session.ctrl_tab]                        # a held-Ctrl session (e.g. VS Code's recently used editors)
os            = "windows"
hold          = "ctrl"
start         = "tab"
release_owner = true

[session.ctrl_tab.keys]
tab   = "tap:tab"
grave = "tap:shift+tab"

[action."user.recent_editors"]
title        = "Recently used editors (held)"
kind         = "modal"
impl.windows = { session = "ctrl_tab" }

[app.vscode.bind]
"opt+tab" = "user.recent_editors"
```

### 13.18 Engine and masking knobs

```toml
# Masking and engine behaviour ([engine.windows]: all defaults except option_tap; [settings]: example values)
version = 1

[engine.windows]
mask_vk                    = 0xE8         # the key tapped before a bare Alt/Win/Shift release (0x07 is rejected)
option_tap                 = "alt"        # a lone Option tap sends Alt (e.g. to reach an app's menu bar)
mask_engine_releases       = true         # mask cases 1-3; false -> SH9010
mask_bare_modifier_release = true         # mask cases 4-6; false -> SH9009 while input hotkeys are on
foreign_injected           = "pass"
powertoys_kbm              = "shadow"     # "active" forces Active while PowerToys Keyboard Manager is enabled

[settings]
degraded_notice       = "always"
macro_max_wait_ms     = 500
macro_max_duration_ms = 2000
```

### 13.19 Panic chord

```toml
# Change the panic chord, or add a second one (several chords may coexist)
version = 1

[safety]
panic_chords       = [["ShiftLeft", "ShiftRight", "Escape"], ["ShiftLeft", "ShiftRight", "F13"]]
second_press_pause = true
window_ms          = 2000
```

```toml
# A single dedicated key is allowed (SH9012 warns: every press resets the keyboard)
# expect: SH9012
version = 1

[safety]
panic_chords = [["F16"]]
```

```toml
# Removing the panic chord needs the explicit opt-out; warned at every start
# expect: SH9008
version = 1

[safety]
panic_chords         = []
allow_no_panic_chord = true
```

### 13.20 Machine overlay

```toml
# kind: machine
# <config root>/machines/desktop.toml  (layer = machine; overrides samehands.toml on the reference PC only)
version = 1

[machine]
name = "desktop"
os   = "windows"

[profile]
keyboard = "apple"                        # Apple Magic Keyboard with Numeric Keypad (USB 05AC:026C, BT 004C:026C)

[keyboard.apple]
windows_key = "MetaRight"                 # per-machine choice (Restart after changing it in M1)

[group.games.match]                       # unioned with the shared file's list; an array of tables is OR
windows = [
  { exe = ["eldenring.exe"] },
  { path = ["C:/XboxGames/*", "D:/SteamLibrary/steamapps/common/*"] },   # absolute paths belong here
]

[bind]
"f16" = "samehands.reset_keyboard"         # a machine-only binding

[defaults.apps]                           # inert until M2 (@terminal-style launch targets); validated now
terminal = "windows-terminal"
browser  = "chrome"
```

### 13.21 Local state

```toml
# kind: local
# %LOCALAPPDATA%\samehands\machine.toml  (local, never synced; written only by the Medium CLI)
version     = 1
machine_id  = "6f1c2b0e-8d3a-4c55-9a51-2f7e1d0c9b44"
overlay     = "desktop"              # selects <config root>/machines/desktop.toml
config_root = "C:/Users/you/AppData/Roaming/samehands"
```

### 13.22 Mistakes and the diagnostics they produce

```toml
# Typos and wrong forms: each entry is dropped or disabled alone; the rest of the file applies
# expect: SH3002, SH3006, SH2003, SH2004, SH2009, SH3015
version = 1

[bind]
"cmd+j"          = "edit.copyy"                                     # SH3002 unknown action id (did you mean edit.copy?)
"cmd+delete"     = "text.delete_to_line_start"                      # SH3006 `delete` is forward delete: backspace?
"ctrl+opt+cmd+t" = { launch = "@terminal" }                         # SH3015 launch arrives in M2
"ctrl+opt+cmd+y" = { action = "edit.copy", send = "windows:ctrl+c" }   # SH2009 two value forms

[bind."ctrl+opt+cmd+u"]
action = "edit.paste"
when   = "text"                           # SH2003 reserved until M3: the entry is disabled (fail-closed)

[bind."ctrl+opt+cmd+i"]
action = "edit.undo"
only   = ["windows"]
[bind."ctrl+opt+cmd+i".on.macos]          # SH2004 on.macos for an OS excluded by `only`: ignored
action = "edit.redo"
```

```toml
# Keyboard and impl mistakes
# expect: SH3011, SH3012
version = 1

[keyboard.apple.roles.mac]
CapsLock = "win"                          # SH3011 the Windows-key role is set only through windows_key

[action."user.bad_prefix"]
title        = "Wrong OS prefix inside impl.windows"
impl.windows = { chord = "macos:cmd+k" }  # SH3012 chords inside impl.windows are Windows chords
```

```toml
# Guardrails: refused until acknowledged, or restored to the default
# expect: SH9003, SH9001
version = 1

[bind]
"escape" = "block"                        # SH9003 blocking an essential key globally needs unsafe_ok = true

[safety]
panic_chords = []                         # SH9001 no opt-out given: the default chord is restored
```

---

## 14. Additions to the contracts and open items

| Item | What this spec adds | Why |
|---|---|---|
| SH9008 | assigned to "no panic chord (`allow_no_panic_chord = true` with an empty list), warned at every start" | the contracts require a warning at every start but leave SH9008 unused and the warning unnumbered |
| Host-facts file format | `[host]`, `[[reserved]]` with `level`, `physical` (key may be `*`), `extra_mods`, `when_host`, `verified` ([§8.4](#84-reserved-chords-per-os)) | the contracts name the file and its levels but not its keys |
| Built-in function `args` | `syscommand` `command = …`, `samehands` `op = …`, `cycle_app_windows` `reverse = true`; `notify`, `run_script` and `sleep` are not builtins (SH3012) | needed to write actions; the names come from `Call::BUILTINS` (§9.2) |
| Remap removal | `P = "P"` removes a lower layer's `[keyboard.<id>.remap]` entry | per-key merge needs a way to cancel an entry from a higher layer |
| `[rows]` tie | within one layer `disable` wins | unspecified in the contracts |
| `with_shift` rank | synthesized candidates rank just below explicit ones of the same tier, scope and layer | unspecified |
| Map comparison | desired vs active compared as an unordered set of entries; emission order fixed | makes "desired == active" independent of foreign tools' ordering |
| CLI | `check` exit codes 0/1/2 and `--format json` shape (from the shell design); `explain --exe/--context/--all`; `--assume-map` meaning | the contracts list the commands, not their flags |
| `AdvisoryFacts` | facts used only for SH6010/6012/6014/9009 | the contracts restrict the compiler's `HostFacts` to three fields; these warnings still need inputs |
| Debounce | about 250 ms | sections differed (200/250 ms); the 1 s exit criterion holds either way |
| SH7xxx/SH8xxx/SH5001–5006 | meanings filled in from the configuration design | the contracts list only ranges for these |
| `# kind: foreign` | a fourth `docs-toml` marker for non-samehands TOML shown in the docs (syntax check only) | the implementation plan shows Cargo, rustup and cargo-deny manifests |
| Keys not yet specified | `[settings] game_detection` (automatic game unhooking, M3, spike K21) and the remote-session option that re-synthesizes Win for Cmd (`remote_cmd = "win"`, M3, spike K22) are named in the design but get their type and default when their milestone is planned; until then they are not part of the schema (an M1 build reports them as unknown keys) | both need the M3 hook-only path or heuristics that do not exist yet; adding them later is an additive, optional-key change |

**Open questions affecting configuration defaults** (answers change data, not schema): Option lazy vs native by default (answered 2026-12-24: native); whether ⌃Space keeps "previous input source" or Pinyin's toggle; ⌘Q/⌘H approximations vs unbound (answered 2026-11-07: Mac behaviour through the app window builtins, [§9.2](#92-built-in-functions)); the panic chord; hold vs apply-with-badge for low-confidence mappings (M2); macOS config location (M5); restoring ⌘Z in Windows Terminal in the starter file.

**Note on snippets:** every complete file, including one-row opt-ins such as the terminal ⌘Z opt-in, starts with `version = 1` (without it the file is rejected, SH2005); [§13.9](#139-terminals) shows the complete form.
