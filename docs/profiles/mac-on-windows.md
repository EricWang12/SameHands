# Mac keyboard + Mac shortcuts on Windows: the default profile

> **Status:** describes 0.1. The *reference PC* in the text is the one it was developed on: Windows 11 Pro, an Apple Magic Keyboard with Numeric Keypad over USB, en-US and Microsoft Pinyin.
>
> **What this page owns:** the *content* of `data/profiles/mac.toml`, the catalog `scoped` impls that the profile depends on, the app-registry seeds in `data/catalog/apps/core.toml`, and the session data in `data/catalog/sessions.toml`.
>
> **Owned elsewhere (linked, not repeated):** the pipeline, engine, Scancode Map lifecycle and safety mechanisms are in [design.md](../design.md). The schema, chord grammar, precedence, diagnostics (`SHxxxx` codes) and the action-id registry rules are in [config-spec.md](../config-spec.md). Installation and everyday use are in the [guide](../guide.md).

Pipeline (this page fills in the middle two stages): physical key → **keyboard profile `apple`** (physical key → role) → **shortcut profile `mac`** (role chord → semantic action) → per-app context → Windows backend (action → keystrokes or API call).

**Defaults on the reference PC.** Apple Magic Keyboard with Numeric Keypad (USB 05AC:026C), Windows 11 Pro 26200, en-US + Microsoft Pinyin. Left ⌘ is remapped below the hook to Right Ctrl. Right ⌘ stays the real Windows key. Option is lazy. Control and Shift are native.

## Contents

1. [Everything here is a default](#1-everything-here-is-a-default)
2. [Sources and clean-room rule](#2-sources-and-clean-room-rule)
3. [Keyboard profile `apple` on the reference PC](#3-keyboard-profile-apple-on-the-reference-pc)
4. [How to read the tables](#4-how-to-read-the-tables)
5. [Unbound chords (fallback policy)](#5-unbound-chords-fallback-policy)
6. [Editing and clipboard](#6-editing-and-clipboard)
7. [Text navigation and selection](#7-text-navigation-and-selection)
8. [Tabs](#8-tabs)
9. [App and window management](#9-app-and-window-management)
10. [System](#10-system)
11. [Screenshots](#11-screenshots)
12. [F-row and extended keys](#12-f-row-and-extended-keys)
13. [Mouse](#13-mouse)
14. [Emacs-style Control keys](#14-emacs-style-control-keys)
15. [The starter's extras](#15-the-starters-extras)
16. [Per-app context groups](#16-per-app-context-groups)
17. [Known gaps and open items](#17-known-gaps-and-open-items)
18. [Catalog data this profile seeds](#18-catalog-data-this-profile-seeds)
19. [M1 profile: `data/profiles/mac.toml`](#19-m1-profile-dataprofilesmactoml)
20. [Starter `samehands.toml`](#20-starter-samehandstoml)

---

## 1. Everything here is a default

Nothing in this profile is hard-coded. Every row below is a default, written in the same TOML schema that you edit in `%APPDATA%\samehands\samehands.toml`. `samehands data dump <dir>` prints all built-in data, and `samehands explain "<chord>"` shows which row wins in which context and why. Your layer always outranks the built-in layer, with one exception: the `protect = true` safety rows. A user *group* or *app* rule still overrides those, and a warning (SH4005) tells you what protection is lost.

| You want to change… | Built-in default lives in | Change it with (in `samehands.toml`) |
|---|---|---|
| any row on this page | `data/profiles/mac.toml` (§19) | rebind (`"cmd+h" = "window.zoom"`); `"unbind"` (fall to the unbound policy); `"block"`; `"passthrough"`; scope it with `[group.<id>.bind]` or `[app.<id>.bind]`; limit it with `only = ["windows"]` or `on.windows`; switch a built-in row off or on by id with `[rows] disable = […]` / `enable = […]` |
| what unbound chords do | `[profile.unbound]` (§5) | per slot: `translate`, `passthrough`, `block`, `{ materialize = "windows:<mods>" }`, globally or per group/app |
| how an action runs on Windows | catalog `impl.windows` and `scoped` (§18.1) | `[action."<id>".impl.windows]` (everywhere) or `[[action."<id>".scoped]]` (one app or group; it wins over the catalog's scoped impls) |
| which key is the Windows key | `[keyboard.apple] windows_key = "MetaRight"` | `"none"`, another key, or an array of keys (M1: `samehands scancode-map apply` and a Restart) |
| roles and below-hook remaps | `data/keyboards/apple.toml` | `[keyboard.apple.roles.mac]`, `[keyboard.apple.remap]`, `[keyboard.apple.policy] option` / `cmd_scan` |
| app lists and process names | `data/catalog/apps/core.toml` (§18.2) | `[group.<id>] add` / `exclude` / `mode`, `[group.<id>.match]`, `[app.<id>.match]` |
| terminal swallow rule, Explorer safety rows, remote/game passthrough | the `terminals`, `file-managers`, `shell-surfaces`, `remote` and `games` groups (§16) | the same tables at group or app scope |
| Cmd+Tab and Cmd+Space held sessions | `data/catalog/sessions.toml` (§18.3) | any field of `[session.<name>]`; keys merge one by one (`"remove"` deletes a key); sessions of your own |
| lone-modifier taps, masking | `[engine.windows]` | `"tap:<role>"` bindings, `option_tap`, `mask_vk`, `mask_engine_releases`, `mask_bare_modifier_release` |
| new shortcuts | — | `[action."user.<name>"]` (keystrokes, `seq`, `text`, built-ins, sessions), `[action."<app>:<command>"]`; launch/open/run arrive in M2 |

Only the safety guardrails are fixed. The panic chord (default ⇧ + ⇧ + Esc) can be changed but not removed without the warned opt-out `allow_no_panic_chord = true`. Generated keyboard maps must keep a Shift key and a reachable panic chord, and must never let a Cmd-role key produce Win. Anything that could make the keyboard awkward but is still usable needs `unsafe_ok = true` on that entry. The details are in [config-spec.md](../config-spec.md).

One example of each kind of change (not the starter file; that is §20):

```toml
# kind: user
# samehands.toml -- one example of each way to change a default from this page
version = 1

[bind]
"cmd+h"       = "unbind"                  # D11 off: the chord falls to [profile.unbound] (Windows: native Ctrl+H)
"cmd+e"       = "block"                   # make a chord do nothing
"ctrl+cmd+f"  = "window.zoom"             # rebind D13 to maximize/restore everywhere
"opt+space"   = "launcher.open"           # bind the optional launcher chord (Win+S)
"tap:ropt"    = "input.switch_language"   # a lone Right Option tap = one Win+Space
"win+q"       = "app.quit"                # rebind a Windows-key chord: Right Cmd+Q = quit the front app

[rows]
disable = ["E11"]                         # built-in row off by id: Control+Space = Pinyin's own Ctrl+Space toggle again
enable  = ["KY02"]                        # switch on a row that ships with enabled = false (F13 screenshot)

[app.vscode.bind]
"shift+cmd+k" = "vscode:editor.action.deleteLines"   # an app-scoped row

[group.browsers.bind]
"opt+cmd+left"  = "tab.prev"              # a user GROUP rule beats the user's global snap row (U05a), in browsers only
"opt+cmd+right" = "tab.next"

[[action."edit.copy".scoped]]             # change HOW an action runs in one app (wins over the catalog's T01)
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+c" }

[action."window.minimize".impl.windows]   # change how an action runs everywhere on Windows
chord = "win+down"

[app.rio]                                 # a terminal M1 does not know gets every terminal-safe default at once
name   = "Rio"
groups = ["terminals", "literal-control"]
[app.rio.match]
windows = { exe = ["rio.exe"] }

[session.alt_tab]
max_duration_ms = 15000                   # held-session behaviour is data too
```

**Define once, works on the other OS (decision 4).** Each row stores a trigger written as a Mac-convention role chord and a semantic action id. It never stores Windows keystrokes. On Windows (M1) the action is lowered through the catalog's `impl.windows`. On a Mac (M5) the same row lowers through `impl.macos`, and for almost every row that is the Mac chord itself (Identity), so macOS behaves natively. Rows marked `only = ["windows"]` (E10b and the starter rows U01–U05) leave the Mac's own meaning alone. Nothing on this page needs migrating when the M2 translator or the M5 macOS backend arrives.

## 2. Sources and clean-room rule

| Ref | Source | Used for |
|---|---|---|
| [A1] | Apple, *Mac keyboard shortcuts*, https://support.apple.com/en-us/102650 | most Mac chords (checked 2026-10-10/11) |
| [A2] | Apple, *Take a screenshot on Mac*, https://support.apple.com/en-us/102646 | S rows |
| [A3] | Apple, *Work in multiple spaces*, https://support.apple.com/guide/mac-help/mh14112/mac | E06/E07 |
| [A4] | Apple, *Tile windows on Mac* (Fn-⌃ arrows), Mac Help mchl9674d0b0 | D15 (unreachable here) |
| [A5] | Apple HIG, *Keyboards*, https://developer.apple.com/design/human-interface-guidelines/keyboards | ⌘. Cancel (A21), ⇧⌘Tab, ⇧⌘\` |
| [A6] | Apple, *Keyboard shortcuts for Pages on Mac*, https://support.apple.com/guide/pages/keyboard-shortcuts-tanc0ffef022/mac | ⌥↑ / ⌥↓ paragraph start/end (B12/B13) |
| [A7] | Apple, *Safari keyboard shortcuts*, https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac | ⇧⌘[ / ⇧⌘], ⌘1–⌘8, ⌘9, ⌘[ / ⌘], ⌘L |
| [A8] | Apple, macOS Tahoe 26 Mac Help: Spotlight clipboard history (open Spotlight, then ⌘4) | `clipboard.history` macOS impl |
| [M1] | Microsoft, *Keyboard shortcuts in Windows*, https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec | every Windows target chord |
| [M2] | Microsoft Learn, *Windows Terminal actions*, https://learn.microsoft.com/windows/terminal/customize-settings/actions | T rows |
| [M3] | Microsoft Learn: `LockWorkStation`, `SetSuspendState`, virtual-key codes, keyboard scan-code table (https://learn.microsoft.com/windows/win32/inputdev/about-keyboard-input) | E01, KY rows |
| [G1] | Google, *Chrome keyboard shortcuts*, https://support.google.com/chrome/answer/157179 | W rows, zoom |
| [V1] | *VS Code default keyboard shortcuts*, https://code.visualstudio.com/docs/reference/default-keybindings | V rows |
| [F1] | Mozilla, *Firefox keyboard shortcuts* (support.mozilla.org) | Firefox notes, all marked *(verify)* |
| [L1] | Read-only facts from the reference PC (2026-10-10): `Get-PSReadLineKeyHandler`, PowerToys `default.json`, registry | T rows, overlay, screenshots |

- **Clean room.** Rows were written from the sources above. Kinto (GPL-2.0), Toshy (GPL-3.0), keymapper (GPL-3.0), kanata (LGPL-3.0) and kasparek-net (no licence) were used only afterwards, as a coverage checklist. No table text, names or comments were copied from them. Titles and notes are our own wording. Permissive sources (Karabiner KE-complex_modifications, PowerToys, Chromium `dom_code_data.inc`, ShortcutMapper and others) may be borrowed from with attribution in `THIRD_PARTY_NOTICES`. No row on this page needed them.
- **Provenance in data.** Every built-in row carries `source` URLs on an allow-listed domain, which reviews check (`cargo xtask provenance` is planned to). A binding row's `source` documents the *Mac meaning* of its chord. The Windows realization's source sits on the catalog action. The allow-list ([design.md §9.1](../design.md#91-licence-and-provenance-d2)) counts developer.apple.com and learn.microsoft.com as Apple and Microsoft domains.
- **Provenance gap P1 (open).** B16 (⌘⌫ deletes to the start of the line), B17 (⌥⌦ deletes the next word), B18 (⌘⌦ deletes to the end of the line) and the ⌃⇧ selection rows C14a–f are Cocoa text-system defaults. No allow-listed page lists them: [A1] has ⌘⌫ only for Finder, and Apple's Text System guide points to `StandardKeyBinding.dict` without listing its entries. The rows ship with a `note` and no `source`. The terminal passthrough rows T24a–p (§16.2) carry neither a `source` nor a `note` yet. Before `xtask provenance` turns green, either a source is found or the user signs off on a recorded exception.

## 3. Keyboard profile `apple` on the reference PC

### 3.1 Roles

| Physical key (label) | W3C code | Role | Arrives at the hook as (default map) | Policy | Notes |
|---|---|---|---|---|---|
| left command | `MetaLeft` | Cmd (`lcmd`) | Right Ctrl, E0 1D (`cmd_scan = "ControlRight"`) | Native | Unbound ⌘X, ⌘+click, ⌘+drag and ⌘+wheel pass as Ctrl, with no injection. Bound chords use suppress/restore (Right Ctrl up, output, Right Ctrl down). When the engine is paused, crashed or blind (UAC, login), Left ⌘ is plain Ctrl |
| right command | `MetaRight` | **Windows key** (`windows_key = "MetaRight"`) | RWin, E0 5C (hardware) | Native passthrough | A tap opens Start. Win+E/D/L/V/Shift+S and every other Windows shortcut work as on a PC keyboard. Nothing in the profile binds it. With Option held: Win+Alt+key |
| left / right option | `AltLeft` / `AltRight` | Option (`lopt` / `ropt`) | LAlt / RAlt | Lazy (`option = "lazy"`) | Held back until a chord resolves. A lone tap emits nothing (`option_tap = "none"`): no menu bar, no language switch. `option = "native"` makes ⌥+click work (open item O1) |
| control | `ControlLeft` | Control (`lctrl`) | LCtrl | Native | Outside the group `literal-control` ⌃A ⌃E ⌃F ⌃B ⌃N ⌃P and their ⌃⇧ forms are the Mac's Emacs-style text keys (§14; ⌃D ⌃H ⌃K ⌃O ship off). Terminals, console windows, Emacs and the Vim GUIs keep a real Ctrl (⌃C = SIGINT; T24 rows). The keyboard has no right Control |
| left / right shift | `ShiftLeft` / `ShiftRight` | Shift | LShift / RShift | Native | A lone tap reaches the OS (Microsoft Pinyin's Chinese/English toggle) |
| fn | `Fn` | Fn | nothing | — | Invisible without a vendor driver. Every Fn chord is unreachable (SH6003) |
| caps lock | `CapsLock` | none | CapsLock | — | Can be given a role or remapped (M1: below the hook, Restart) |
| keypad clear | `NumLock` | none | Num Lock (sc 0x45) | — | Row KY13 |
| F13–F19 | `F13`…`F19` | none | sc 0x64–0x6A [M3] | — | KY02, KY05–KY08 |

Devices: USB 05AC:026C and Bluetooth Classic 004C:026C. These are only a setup hint, because the generated Scancode Map applies to *every* keyboard, including the G HUB virtual keyboard (046D:C232).

### 3.2 The Windows key and the generated Scancode Map

`windows_key` names the key or keys that stay real Windows keys. The below-hook map entries are **generated** from it, from the roles, from `[keyboard.apple.remap]` and from `cmd_scan`. Changing any of these needs `samehands scancode-map apply` and a Restart (not Shut down). Until the Restart, each key keeps the role it has today (SH6011 names the keys). The M3 hook-only path makes the change live.

| `windows_key` | Generated `Scancode Map` (REG_BINARY) | Effect |
|---|---|---|
| `"MetaRight"` (**default**) | `00000000 00000000 02000000 1DE05BE0 00000000` | Left ⌘ → Right Ctrl. Right ⌘ = RWin |
| `"none"` | `00000000 00000000 03000000 1DE05BE0 1DE05CE0 00000000` | Both ⌘ → Right Ctrl, and there is no Windows key. Start/Search only through an optional launcher chord (SH9007). The two ⌘ keys share a scan code (SH6004) |
| `"AltRight"` | `00000000 00000000 04000000 1DE05BE0 1DE05CE0 5BE038E0 00000000` | Both ⌘ → Right Ctrl. Right Option → LWin |
| `["MetaRight", "CapsLock"]` | `00000000 00000000 03000000 1DE05BE0 5BE03A00 00000000` | The default, plus CapsLock → LWin |

### 3.3 ⌘L, Win+L and other reserved chords

| Physical chord | Windows sees | Result |
|---|---|---|
| Left ⌘L (and ⇧⌘L, ⌥⌘L, ⌃⌘L) | Right Ctrl + L | Bindable. ⌘L = `nav.address_bar` (W12). It cannot lock, because no Cmd key produces Win |
| Right ⌘ + L | Win+L (hardware) | **Locks the PC**, which is correct for a Windows key. A `win+l` binding is refused (SH6002) while `DisableLockWorkstation` is unset |
| Right ⌘ tap | RWin down/up | Start (native), unless you bind `"tap:win"` |
| ⌃⌘Q | LCtrl + Right Ctrl + Q | `system.lock_screen` → `LockWorkStation()` once every key is up. Quick Assist (Win+Ctrl+Q) cannot fire |
| ⌥⌘⌦, ⌃⌥⌦ (either Option) | Ctrl+Alt+Del | Unreachable: the secure attention sequence (SH6002) |
| any Fn chord | — | Unreachable on this keyboard (SH6003) |

## 4. How to read the tables

| Column | Meaning |
|---|---|
| row id | Stable id, used by `[rows] disable/enable`, `explain` and the goldens. A suffix letter splits a multi-chord row (A30a = ⌘1 … A30h = ⌘8). `g` marks the `group:terminals` default of a T row (T01g) |
| Mac chord | Apple glyphs in Apple order ⌃⌥⇧⌘. ⌫ = the Mac delete key (Backspace), ⌦ = forward delete. Chords match by **key position** (US ANSI), so ⌘+ is `shift+cmd+=` and ⌘{ is `shift+cmd+[`. Config spellings are in §19 |
| action id | A semantic id from the registry ([config-spec.md](../config-spec.md)). `(fallback)` = no row, the unbound policy applies. `(native)` = not a binding: the OS gets the physical keys |
| Windows implementation | What Windows receives on the reference PC. **N** = the physical events pass untouched (the Identity rule: Left ⌘ already arrives as Right Ctrl). Otherwise keystrokes are injected with exact modifiers. `seq(a, b)` = in order. `session X` = held session (§18.3). `builtin X` = API call (`lock`, `syscommand`, `ensure_num_lock`, and the app window operations of §9: `quit_app`, `close_app_windows`, `hide_app`, `hide_others`, `minimize_app_windows`, `cycle_app_windows`). `Remap K` = key-for-key while held. `block` = swallowed |
| scope | `global` = `[bind]`. `global·gui` = the action is gui-only (`applies_in = "gui"`), so it has no implementation in terminals and is swallowed there. `group:<id>` / `app:<id>` = a binding in that group or app. `impl·group:<id>` / `impl·app:<id>` = a catalog scoped impl: the same chord and action with different keystrokes there. `starter` = your user layer (§20) |
| tier | `M1` = ships in M1. `M1 (off)` = ships with `enabled = false`. `M1 (action)` = the action exists, but no default chord is bound. `M2` / `M3` / `M5` = arrives with that milestone, using the id named. `unbound` / `not shipped` = deliberately left out by a user decision. `gap` = known, no fix scheduled in M1 (§17) |
| notes | Caveats, per-app refinements and sources ([A1]…, §2) |

On a macOS host (M5) every row runs the Mac chord itself unless the notes say otherwise.

## 5. Unbound chords (fallback policy)

These rules apply to chords that no row claims. They are slot policies in `[profile.unbound]` (and per group/app `unbound` tables), not hard-coded rules.

| Draft rule | Chord shape | Policy (default) | Result on the reference PC | Change it with |
|---|---|---|---|---|
| F1 | ⌘K, ⇧⌘K | `cmd = "translate"` | passes natively as Ctrl+K / Ctrl+Shift+K, so every app's Ctrl shortcuts work without a row | `[profile.unbound] cmd` |
| F1t | the same, in a `terminals` app | `[group.terminals.unbound] cmd = "block"` | **swallowed**, and an "unmapped chord" event is logged (chord shape only). A Mac terminal never sends ⌘S as XOFF, ⌘D as EOF or ⌘Z as SIGTSTP | set `translate`, `passthrough` or `{ materialize = "windows:ctrl+shift" }` (Kinto style; opt-in only) |
| F2 | ⌥⌘K | translate (cmd and opt) | Ctrl+Alt+K (Alt re-created) | AltGr check for other layouts: M3 |
| F3 | ⌥K, ⌥⇧K | `opt = "translate"` | Alt+K. In terminals, ⌥B / ⌥F reach readline as Meta-B / Meta-F | `[profile.unbound] opt` |
| F4 | ⌃K | `ctrl = "translate"` | native Ctrl+K (⌃C, ⌃D, ⌃R untouched). The Emacs rows (§14) claim ⌃A ⌃E ⌃F ⌃B ⌃N ⌃P and their ⌃⇧ forms outside `literal-control` (⌃D ⌃H ⌃K ⌃O once switched on) | `[profile.unbound] ctrl` |
| F5, F6 | ⌃⌘K, ⌃⌥⌘K | `ambiguous = "block"` | swallowed: Win+Ctrl shell shortcuts can never fire by accident. The draft's ⌃⌥⌘ "Win escape hatch" (E16) is not shipped, because the real Windows key replaces it | `ambiguous = "notify"` or `"passthrough"` |
| F7 | ⌃⌥K | translate | Ctrl+Alt+K | — |
| F8 | lone taps | `option_tap = "none"`; Windows key → Start | Option: nothing. Right ⌘: Start. Left ⌘: a Right Ctrl tap reaches the OS (harmless; K3 checks PowerToys Find My Mouse). Shift: passes | `"tap:opt"`, `"tap:ropt"`, `"tap:win"` … bindings |
| F9 | unmodified, Shift-only | always native | typing | — |
| Win | Right ⌘ + K | `win = "passthrough"` | native Win+K. With Option held: Win+Alt+K | `win = "block"`, or `win+k` bindings |
| F10, F11 | mouse; remote/games | §13; group modes `raw` / `off` (§16) | | |

## 6. Editing and clipboard

Terminal refinements are listed per row here and in full in §16.2.

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| A01 | ⌘X | `edit.cut` | Ctrl+X **N** | global | M1 | terminals: block (T03) |
| A02 | ⌘C | `edit.copy` | Ctrl+C **N** | global | M1 | terminals: Ctrl+Insert (T01g); Windows Terminal: Ctrl+Insert (T01). Never Ctrl+C in a terminal |
| A03 | ⌘V | `edit.paste` | Ctrl+V **N** | global | M1 | terminals: Shift+Insert (T02g); WT: Ctrl+Shift+V (T02) |
| A04 | ⌥⇧⌘V | `edit.paste_plain` | Ctrl+Shift+V | global | M1 | [M1] "paste as plain text". Word in Microsoft 365/2024: Paste Text Only. Office 2021 and older: Ctrl+Shift+V = Paste Formatting (Office rows, M3). Terminals as A03 |
| A05 | ⌘Z | `edit.undo` | Ctrl+Z **N** | global | M1 | terminals: block (T23). Opt-in for PowerShell-only users in §20 |
| A06 | ⇧⌘Z | `edit.redo` | Ctrl+Y | global | M1 | Windows redo is Ctrl+Y [M1]. Terminals: block (T23). JetBrains Ctrl+Shift+Z (M3) |
| A07 | ⌘A | `edit.select_all` | Ctrl+A **N** | global | M1 | terminals: block (T04g); WT, Orca, Tabby, Hyper: Ctrl+Shift+A (T04, T04s) |
| A08 | ⌘F | `edit.find` | Ctrl+F **N** | global | M1 | terminals: block (T05g); WT: Ctrl+Shift+F (T05). Outlook Ctrl+E (M3) |
| A09 | ⌘G | `edit.find_next` | F3 | global | M1 | browsers: Ctrl+G (W17a). In Word F3 is AutoText (M3) |
| A10 | ⇧⌘G | `edit.find_prev` | Shift+F3 | global | M1 | browsers: Ctrl+Shift+G (W17b) |
| A11 | ⌘S | `doc.save` | Ctrl+S **N** | global·gui | M1 | swallowed in terminals (never XOFF) |
| A12 | ⇧⌘S | `doc.save_as` | Ctrl+Shift+S **N** | global·gui | M1 | **Decision 7:** Save As. Office F12 (M3) |
| A13 | ⌘O | `doc.open` | Ctrl+O **N** | global·gui | M1 | |
| A14 | ⌘N | `doc.new` | Ctrl+N **N** | global | M1 | terminals: block (T07g); WT: Ctrl+Shift+N, new window (T07) |
| A15 | ⌘P | `doc.print` | Ctrl+P **N** | global·gui | M1 | |
| A17a–c | ⌘B / ⌘I / ⌘U | `format.bold` / `format.italic` / `format.underline` | Ctrl+B / Ctrl+I / Ctrl+U **N** | global·gui | M1 | |
| A18 | ⌘K | `format.insert_link` | Ctrl+K **N** | global·gui | M1 | VS Code chord prefixes (⌘K ⌘X → Ctrl+K Ctrl+X) work unchanged |
| A19 | ⌘, | `app.settings` | Ctrl+, **N** | global | M1 | VS Code and WT [M2]. Browsers have no settings chord on Windows; there ⌘, opens the settings page in a new tab (W14) |
| A20a–d | ⌘= / ⌘+ / ⌘- / ⌘0 | `view.zoom_in` (×2) / `view.zoom_out` / `view.zoom_reset` | Ctrl+= / Ctrl+= / Ctrl+- / Ctrl+0 | global | M1 | Applies in every context, terminals included (T13). ⌘+ is `shift+cmd+=` [G1] |
| A21 | ⌘. | `edit.cancel` | Ctrl+. **N** | global | M1 | [A5] "Cancel an operation". Windows has no system-wide Cancel chord, and Ctrl+. is VS Code Quick Fix. Microsoft Pinyin uses Ctrl+. as its punctuation toggle (open item O2) |
| A22 | ⌘; | `text.find_misspelled` | — | global | M3 | The starter suggests ⌘; for emoji |
| A23 | ⇧⌘; | `text.spelling_panel` | F7 (Office) | app | M3 | |
| A24 | ⌥⌘C / ⌥⌘V | `format.copy_style` / `format.paste_style` | Office | app | M3 | On Windows ⌥⌘V is U04 (clipboard history) |
| A25 | ⌘{ / ⌘} / ⇧⌘\| | `format.align_left` / `_right` / `_center` | Ctrl+L / Ctrl+R / Ctrl+E (Office) | app | M3 | Same physical keys as ⇧⌘[ / ⇧⌘] (A29), so it must stay app-scoped |
| A26 | ⇧⌘/ | `help.search` | F1 | global | M3 | |
| A27 | ⌃⌘D | `text.lookup` | — | — | M3 | M1: swallowed (ambiguous slot) |
| A28 | ⌘E | `edit.use_selection_for_find` | — | — | M3 | M1: no row, so native Ctrl+E (search box in Explorer and browsers, Quick Open in VS Code). The HIG's ⌘E meaning [A5] needs a per-app impl |

## 7. Text navigation and selection

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| B01 | ⌘← | `text.line_start` | Home | global | M1 | [A1]. Also in WT (T15: PSReadLine BeginningOfLine) |
| B02 | ⌘→ | `text.line_end` | End | global | M1 | T15 |
| B03 | ⇧⌘← | `text.select_to_line_start` | Shift+Home | global | M1 | |
| B04 | ⇧⌘→ | `text.select_to_line_end` | Shift+End | global | M1 | |
| B05 | ⌘↑ | `text.doc_start` | Ctrl+Home | global·gui | M1 | On a browser page it scrolls to the top. Explorer: X01 (parent folder) |
| B06 | ⌘↓ | `text.doc_end` | Ctrl+End | global·gui | M1 | Explorer: X02 (open the selection) |
| B07 | ⇧⌘↑ | `text.select_to_doc_start` | Ctrl+Shift+Home | global·gui | M1 | |
| B08 | ⇧⌘↓ | `text.select_to_doc_end` | Ctrl+Shift+End | global·gui | M1 | |
| B09 | ⌥← | `text.word_left` | Ctrl+Left | global | M1 | T16 in WT |
| B10 | ⌥→ | `text.word_right` | Ctrl+Right | global | M1 | Divergence: the Mac stops at the end of the word, Windows at the start of the next one |
| B11a/b | ⇧⌥← / ⇧⌥→ | `text.select_word_left` / `text.select_word_right` | Ctrl+Shift+Left / Ctrl+Shift+Right | global | M1 | |
| B12 | ⌥↑ | `text.paragraph_start` | Ctrl+Up | global·gui | M1 | [A6]. Moves by paragraph in Word and RichEdit; plain Edit controls may only scroll. VS Code: V01 |
| B13 | ⌥↓ | `text.paragraph_end` | Ctrl+Down | global·gui | M1 | [A6]. VS Code: V01 |
| B14a/b | ⇧⌥↑ / ⇧⌥↓ | `text.select_to_paragraph_start` / `_end` | Ctrl+Shift+Up / Ctrl+Shift+Down | global·gui | M1 | VS Code: V02 |
| B15 | ⌥⌫ | `text.delete_word_back` | Ctrl+Backspace | global | M1 | WT: Ctrl+Backspace, K5 verifies (T17). Plain Win32 Edit controls without autocomplete type a control character instead; the Edit-class impl `seq(Ctrl+Shift+Left, Backspace)` arrives in M3 |
| B16 | ⌘⌫ | `text.delete_to_line_start` | `seq(Shift+Home, Backspace)` (approximate) | global | M1 | Backspace, not Delete: at column 0 it joins the line with the previous one, as on the Mac. If a selection already exists, it is extended instead of deleted. "Smart Home" editors stop at the first non-blank character. WT: Ctrl+Home (T18). Explorer: X05. Provenance gap P1 |
| B17 | ⌥⌦ (`opt+forwarddelete`) | `text.delete_word_forward` | Ctrl+Delete | global·gui | M1 | Edit-class impl M3. In terminals Alt+Delete passes (Option slot). Provenance gap P1 |
| B18 | ⌘⌦ (`cmd+forwarddelete`) | `text.delete_to_line_end` | `seq(Shift+End, Delete)` (approximate) | global | M1 (off) | Ships with `enabled = false`: macOS has no system default for ⌘⌦ (only some editors bind it), and outside a text field Shift+End then Delete would delete the selected files, mail or cells. `[rows] enable = ["B18"]` switches it on; File Explorer and the desktop swallow ⌘⌦ even then (X05b, X05bs). If a selection already exists, it is extended instead of deleted; in wrapped text End stops at the end of the visual line. WT: Ctrl+End (T20). Provenance gap P1 |
| B19 | Fn-↑↓←→ | — | — | — | — | Unreachable (no Fn). The keyboard's own Home/End/PgUp/PgDn keys keep their Windows meaning |

## 8. Tabs

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| A16 | ⌘T | `tab.new` | Ctrl+T **N** | global | M1 | terminals: block (T06g); WT: Ctrl+Shift+T (T06) |
| A29a/b | ⇧⌘[ / ⇧⌘] | `tab.prev` / `tab.next` | Ctrl+Shift+Tab / Ctrl+Tab | global | M1 | [A7]. Browsers (W02), Explorer and VS Code get the same chords. Terminals: block (T11g); WT: same chords (T11) |
| A30a–h | ⌘1 … ⌘8 | `tab.select_1` … `tab.select_8` | Ctrl+1 … Ctrl+8 **N** | global | M1 | [A7]. Terminals: block (T09g); WT: Ctrl+Alt+1…8 (T09), because WT reserves Ctrl+Shift+1…9 for "new tab with profile N" |
| A31 | ⌘9 | `tab.select_last` | Ctrl+9 **N** | global | M1 | Terminals: block (T10g); WT: Ctrl+Alt+9, WT's default "switch to last tab" (T10) |
| W02 | ⇧⌘[ / ⇧⌘] in browsers | `tab.prev` / `tab.next` | Ctrl+Shift+Tab / Ctrl+Tab | — | M1 | No data row: A29 covers it. It has a golden in the browser context |
| W03a/b | ⌥⌘← / ⌥⌘→ | `tab.prev` / `tab.next` | Ctrl+Shift+Tab / Ctrl+Tab | group:browsers | M1 | Chrome's Mac chord [G1]. **Outranked by your U05a/b snap rows** (decision 7). Delete the overlay rows and the browser behaviour returns |

## 9. App and window management

The app window operations (D04–D07, D10–D12) act on the **front app**: the visible, titled, activatable top-level windows on the current virtual desktop whose program (exe path) and taskbar app id (AppUserModelID, AUMID) are those of the foreground window's root owner. Tool windows, owned windows (dialogs, palettes) and windows that never take the focus (`WS_EX_NOACTIVATE`, unless they have a taskbar button) are not app windows. The windows only receive `WM_SYSCOMMAND` (`SC_CLOSE` or `SC_MINIMIZE`), a z-order change or an activation, so apps keep their save prompts and nothing is terminated. In detail ([design.md §6.3](../design.md#63-how-m1-actions-are-realized-selection)):

- An installed web app (PWA) of Edge or Chrome is its own app, and browser profiles with their own taskbar id are separate apps, as on the taskbar. A UWP app (`ApplicationFrameHost.exe`) is the frames with its AUMID.
- File Explorer is Finder: with a folder window in front, the app is every folder window, so ⌘\` cycles them, ⌘H and ⌥⌘M minimize them and ⌥⌘W closes them; ⌘Q does nothing (Finder has no Quit; X19 blocks it too). The desktop, the taskbars, the shell's dialogs (copy progress, Properties, Run) and the shell's surfaces (Start, Search, the notification center …) are no app: only ⌥⌘H acts there.
- A console window is the app alone and is never closed by ⌘Q or ⌥⌘W (closing a console ends its programs without a prompt). Exes that host unrelated windows (MMC, `rundll32`, `dllhost`, `msiexec`, Java, Python, PowerShell, script hosts, WebView2 …) count as the front window alone, and so does a window whose exe or AUMID cannot be read.

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| D01 | ⌘⇥ | `app.switcher` | `session alt_tab`: Right Ctrl released, Alt held, Tab tapped. Further Tabs step through the list, releasing ⌘ commits | global | M1 | Approximate: Windows lists windows, not apps (recommend Settings › Multitasking › "Don't show tabs"). The daemon runs elevated, so the switcher also works over admin windows |
| D02 | ⇧⌘⇥ | `app.switcher` | the same session; native Shift reverses (Shift+Tab) | global | M1 | |
| D03 | inside ⌘⇥: \` / arrows / ⎋ / ↩ / Q / H | session keys | \` → Shift+Tab; arrows pass; ⎋ → Esc and end; ↩ ends; Q and H do nothing and the switcher stays open | `[session.alt_tab.keys]` | M1 | Any other key ends the session and is then processed normally. Without the Q and H keys, ⌘⇥ then Q would end the session and run ⌘Q at once on whatever window Windows has in front before the switch completes. Both are `swallow`. Sending Delete would make Windows' switcher close the highlighted window itself, past the guards ⌘Q has (a console's programs would end without a prompt, a copy would be cancelled); a guarded quit of the highlighted app needs the engine to hold the call until the switch completes (open item). `q = "tap_once:delete"` in your `[session.alt_tab.keys]` is the opt-in (spike K3 step 8 must confirm Delete). Windows has no hide |
| D04 | ⌘\` | `window.cycle_app_windows` | `builtin cycle_app_windows`: brings the front app's next open window forward | global | M1 | [A1]. Minimized windows are skipped, as on the Mac, and so are always-on-top windows (a Mac has no always-on-top document windows). Relies on `SetForegroundWindow` from the elevated daemon; K8 checks it on the reference PC (G1). In VS Code ⌘\` now cycles windows; the terminal toggle stays on ⌃\` (V06), as on the Mac |
| D05 | ⇧⌘\` | `window.cycle_app_windows_reverse` | the same with `reverse = true` (the previous window) | global | M1 | [A5] |
| D06 | ⌘Q | `app.quit` | `builtin quit_app` (close): `SC_CLOSE` to every window of the front app, the front window last. Firefox: Ctrl+Shift+Q, its own Quit (scoped impl, §18.1; Firefox may ask to confirm) | global | M1 | An app that lives on in the tray keeps running (Windows has no app-level quit). Chrome, Edge, Brave and VS Code count every window but the last as closed by you: with "Continue where you left off" (Chromium) or VS Code's default `window.restoreWindows`, the next start brings back only the last window (Chromium keeps the others under History ▸ Recently closed), and VS Code may ask to save the other windows' unsaved editors instead of keeping them; their own Exit menu item keeps every window (the M2 QuitApp job uses it). Console windows are never closed. Blocked in Explorer (X19) and on the desktop and taskbar (D06s). Open item O5 |
| D07 | ⌥⌘W | `window.close_all_of_app` | `builtin close_app_windows`: `SC_CLOSE` to every window of the front app | global | M1 | [A1]. Most Windows apps exit with their last window. In File Explorer it closes every folder window; console windows are never closed |
| D08 | ⌘W | `window.close` | Ctrl+W **N** | global | M1 | In Explorer it closes the tab, or the window if it is the last tab. Terminals: block (T08g); WT: Ctrl+Shift+W (T08). JetBrains Ctrl+F4 (M3) |
| D09 | ⌘M | `window.minimize` | `builtin syscommand minimize` (WM_SYSCOMMAND SC_MINIMIZE to the front window) | global | M1 | Deterministic, unlike Win+Down |
| D10 | ⌥⌘M | `app.minimize_all_windows` | `builtin minimize_app_windows`: `SC_MINIMIZE` to every window of the front app | global | M1 | [A1] |
| D11 | ⌘H | `app.hide` | `builtin hide_app` (close): `SC_MINIMIZE` to every window of the front app | global | M1 | Windows has no app-level hide, so the windows stay on the taskbar, minimized. Windows' Ctrl+H meanings are reached through ⌥⌘F (replace, V04) and ⌘Y (history, W04). Open item O5 |
| D12 | ⌥⌘H | `app.hide_others` | `builtin hide_others` (close): `SC_MINIMIZE` to every window of the other apps | global | M1 | [A1]. Always-on-top windows and the window in front are left alone. The one app operation that also acts with the desktop, a taskbar or a shell dialog in front |
| D13 | ⌃⌘F | `window.toggle_fullscreen` | `builtin syscommand maximize_toggle` | global | M1 | F11 in browsers (W16), Explorer, VS Code (V11) and WT (T14) via scoped impls. Never a global F11 (Visual Studio Step Into, Excel chart sheet). `window.zoom` (same toggle) is unbound; bind it if you prefer |
| D14 | ⌥⌘⎋ | `system.force_quit` | Ctrl+Shift+Esc (approximate: Task Manager) | global | M1 | The daemon is elevated, so Same Hands keeps working inside Task Manager |
| D15 | (Fn-⌃←/→, Fn-⌃F [A4]) | `window.snap_left` / `window.snap_right` / `window.snap_maximize` | Win+Left / Win+Right / Win+Up | — | M1 (action) | Unbound in the base profile because Fn is unreachable. Your overlay binds ⌥⌘←/→ (U05a/b) |
| D16 | ⌥⌘D | `system.toggle_dock` | taskbar auto-hide | global | M3 | M1: native Ctrl+Alt+D |

## 10. System

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| E01 | ⌃⌘Q | `system.lock_screen` | `builtin lock` → `LockWorkStation()` after every key is up (`release_all`) | global | M1 | Never synthesizes Win+L (Windows does not allow it). If `DisableLockWorkstation` is set, SH6010 warns. Right ⌘+L locks natively too |
| E02 | ⇧⌘Q | `system.log_out` | confirm, then log off | global | M3 | M1: native Ctrl+Shift+Q |
| E03 | ⌥⇧⌘Q | `system.log_out_now` | log off | global | M3 (off) | |
| E04 | ⌃↑ | `desktop.mission_control` | Win+Tab | global | M1 | [A1] → Task View [M1]. Every context, terminals included |
| E05 | ⌃↓ | `desktop.app_expose` | Win+Tab (approximate) | global | M1 | |
| E06 | ⌃← | `desktop.space_left` | Win+Ctrl+Left | global | M1 | [A3]. Applies in terminals too; shells keep word motion on ⌥← |
| E07 | ⌃→ | `desktop.space_right` | Win+Ctrl+Right | global | M1 | |
| E08 | ⌃1 … ⌃9 | `desktop.space_n` | repeated Win+Ctrl+←/→ | global | M3 (off) | Windows has no public "go to desktop N" API |
| E09 | ⌘F3 | `desktop.show_desktop` | Win+D | global | M1 | [A1] "Command-Mission Control" (F3 is the Mission Control key) |
| **E10** | **⌘Space** | `launcher.open`, `on.windows` → **`input.switch_language`** | **`session win_space`**: Right Ctrl released, Win held, Space tapped. More Spaces walk the list, Shift reverses, releasing ⌘ commits | global | M1 | **Decision 3.** Stored once for both OSes: macOS keeps Spotlight. ⌘Space is physically Right Ctrl+Space, so it is never passed through. ⌘Space then C ends the session first, so the C becomes ⌘C (copy), never Win+C |
| E10b | ⇧⌘Space | `input.switch_language` (`only = ["windows"]`) | the same session started with Shift: Win+Shift+Space (backward) | global | M1 | Without it the chord would fall through to Ctrl+Shift+Space (WT's new-tab menu) |
| E11 | ⌃Space | `input.switch_language_previous` | Win+Ctrl+Space | global | M1 | [A1] "previous input source". Shadows Microsoft Pinyin's Ctrl+Space toggle (open item O3: to keep Pinyin's, `[rows] disable = ["E11"]`) |
| E12 | ⌃⌥Space | `input.switch_language` | `session win_space` | global | M1 | [A1] "next input source" |
| E13 | (⌥Space) | `launcher.open` | Win+S | — | **unbound** | **Decision 3:** Search/Start is reached through the real Windows key. The starter file has a commented `opt+space` row |
| E14 | ⌥⌘Space | `launcher.file_search` | Explorer search | global | M2 | M1: native Ctrl+Alt+Space |
| E15 | ⌃⌘Space | `input.emoji_picker` | Win+. | global | M1 | [A1] Character Viewer → emoji panel. |
| E16 | ⌃⌥⌘ + key | `system.win_chord` | Win+key | — | not shipped | The real Windows key replaces this escape hatch. ⌃⌥⌘ chords are swallowed (ambiguous slot) unless you bind them |
| E17 | ⌃⎋ | `system.start_menu` | Ctrl+Esc **N** | global | M1 | [M1]. macOS has no counterpart (notify there) |
| E18 | ⌃⇧⎋ | (native) | Ctrl+Shift+Esc | — | M1 | No row: Control and Shift are native. Opens Task Manager |
| E20a | ⌘⎋, ⌥⎋ and any other ⎋ with ⌘ or ⌥ | (engine rule) | plain Esc | global | M1 | No row: Esc closes what is in front whatever keys are held (design §4.9). Also with ⌃, ⌥⌘ or ⇧ right after another shortcut with the same keys. ⌃⎋ (E17), ⌃⇧⎋ (E18) and ⌥⌘⎋ (D14) pressed with fresh keys keep theirs |
| E19 | (⌥⌘V, starter) | `clipboard.history` | Win+V | starter | M1 | Bound by U04 (§15). Clipboard history must be turned on in Windows Settings |
| — | Right ⌘ tap | (native) | Start | `windows_key` | M1 | Bind `"tap:win"` to change it (the up is then masked, so Start stays closed) |
| — | Right ⌘ + any key | (native, Win role) | Win+key | `[profile.unbound] win` | M1 | Win+E, Win+L, Win+V, Win+Shift+S, Win+I … exactly as on a PC keyboard. `win+<key>` bindings may rebind any of them except Win+L (SH6002) |
| — | (unbound) | `desktop.new_space` / `input.switch_language_reverse` / `window.snap_maximize` | Win+Ctrl+D / Win+Shift+Space / Win+Up | — | M1 (action) | Available for your own bindings |
| E20 | Fn-E, Fn-N, Fn-A, Fn-Q … | — | — | — | — | Unreachable. The real Windows key covers them (Win+N, Win+A, Win+H) |
| E21 | ⌘⌘, ⇧⌘6 (Siri) | — | — | — | — | Excluded. ⇧⌘Space is E10b on Windows |

## 11. Screenshots

M1 uses keystrokes (the Snipping Tool). Same Hands' own capture, with Mac-style file names and folder, may come in M2 or later.

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| S01 | ⇧⌘3 | `screenshot.screen_to_file` | Win+PrtScn | global | M1 | [A2] [M1]. Saves to Pictures\Screenshots; the Mac uses the Desktop. K7 checks whether it also copies to the clipboard |
| S02 | ⌃⇧⌘3 | `screenshot.screen_to_clipboard` | Win+PrtScn (approximate: also saves a file) | global | M1 | On the reference PC PrtScn opens region snipping (`PrintScreenKeyForSnippingEnabled` unset = on) |
| S03 | ⇧⌘4 | `screenshot.region_to_file` | Win+Shift+S (approximate: clipboard, plus a file if Snipping Tool's auto-save is on) | global | M1 | **Decision 7:** fixes the PowerToys slip (Win+Ctrl+S). Esc cancels, as on the Mac |
| S04 | ⌃⇧⌘4 | `screenshot.region_to_clipboard` | Win+Shift+S | global | M1 | |
| S05 | ⇧⌘4 then Space | `screenshot.window_to_file` | own capture | — | M2 | M1: the Space goes to the snipping overlay |
| S06 | ⌃⇧⌘4 then Space | `screenshot.window_to_clipboard` | Alt+PrtScn | — | M2 | |
| S07 | ⇧⌘5 | `screenshot.toolbar` | Win+Shift+R (approximate: Snipping Tool region recording) | global | M1 | M2: launch Snipping Tool by AUMID `Microsoft.ScreenSketch_8wekyb3d8bbwe!App` [L1] |
| S08 | (none) | `screenshot.record_region` | Win+Shift+R | — | M2 | Unbound; bind it yourself if you want |

## 12. F-row and extended keys

| row id | Key | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| KY01 | F1–F12 | (native) | F1–F12 | — | M1 | The printed media icons do nothing without a driver (Fn is invisible) |
| KY02 | F13 | `screenshot.region_to_clipboard` | Win+Shift+S | global | M1 (off) | Sits where PrtScn is on a PC keyboard. `[rows] enable = ["KY02"]` |
| KY03/04 | F14 / F15 | `display.brightness_down` / `_up` | DDC/CI step | global | M3 | |
| KY05 | F16 | `media.mute` | Remap Mute | global | M1 (off) | `[rows] enable = ["KY05"]` |
| **KY06** | **F17** | `media.volume_down` | Remap VolumeDown | suggested in the starter | M1 | |
| **KY07** | **F18** | `media.volume_up` | Remap VolumeUp | suggested in the starter | M1 | |
| **KY08** | **F19** | `system.sleep` | VK_SLEEP, sent only after F19 is released (`release_all`) | suggested in the starter | M1 | |
| KY09 | ⌥⇧F17 / ⌥⇧F18 | `media.volume_fine_down` / `_up` | small volume step | global | M3 | [A1] ⌥⇧ volume = finer steps |
| KY10 | ⌥F17 / ⌥F18 | `system.sound_settings` | open Sound settings | global | M3 | |
| KY11 | Home / End / PgUp / PgDn | (native) | Windows caret behaviour | — | M1 | The Mac scrolls without moving the caret; not emulated |
| KY12 | ⌦ | (native) | Delete | — | M1 | |
| KY13 | keypad clear (`numlock`) | `keypad.clear` | swallow, then `builtin ensure_num_lock` | global | M1 | Otherwise the keypad silently turns into arrows. K7 checks that swallowing VK_NUMLOCK prevents the toggle [M3] |
| KY14 | keypad = | — | — | — | M3 | No catalog id. If K7 shows the key types nothing, `"numpadequal" = { text = "=" }` covers it (a user row works today) |

## 13. Mouse

There is no mouse hook in M1. Native Cmd makes the ⌘ rows free.

| row id | Mac gesture | action id | Windows result | scope | tier | notes |
|---|---|---|---|---|---|---|
| MS01 | ⌘+click | (native) | Ctrl+click | — | M1 | new tab, multi-select |
| MS02 | ⇧⌘+click | (native) | Ctrl+Shift+click | — | M1 | |
| MS03 | ⌥+click | — | Alt+click | — | M3 | Lazy Option means nothing happens in M1 (e.g. VS Code multi-cursor). `[keyboard.apple.policy] option = "native"` makes it work now (open item O1) |
| MS04 | ⌘+wheel | (native) | Ctrl+wheel | — | M1 | zoom; Explorer icon size |
| MS05 | ⌃+click | — | right-click | — | M3 (off) | needs the mouse hook |
| MS06 | ⌥+drag (copy) | — | Ctrl+drag | — | M3 | |
| MS07 | ⌘+drag (move) | — | Shift+drag | — | M3 | M1: ⌘+drag is native Ctrl+drag, which *copies* on Windows |

## 14. Emacs-style Control keys

Tag `emacs`. On a Mac, physical Control moves, selects and deletes in every text field. M1 ships these keys as global rows: the ones that only move the caret or select are on (C01–C06, C14a–f); the four that delete or insert a line break (C07 ⌃D, C08 ⌃H, C09 ⌃K, C11 ⌃O) ship with `enabled = false`. Outside a text field the Delete, Backspace and Shift+End, Delete they send would delete the selected files, mail, cells or slides, and C11's Shift+Enter is not a line break everywhere (Excel commits the cell, a web form may submit); Same Hands cannot tell where the focus is until the M3 focus probe (`when = "text"`). Switch them on with `[rows] enable = ["C07", "C08", "C09", "C11"]` (the starter file lists them in a commented `[rows] enable` line); `[profile] disable_tags = ["emacs"]` drops every C row at once. Windows' own Ctrl meanings of these keys (select all, find, new, print, the VS Code command palette …) stay on ⌘ and ⇧⌘, as on the Mac. The members of the group `literal-control` (Windows Terminal, console windows, mintty, PuTTY, KiTTY, WezTerm, Alacritty, Tabby, Emacs, gVim, Neovim Qt, Neovide; §16.2) keep a literal Control key through the protected rows T24a–p, so no C row applies there, even after `[rows] enable`. A terminal you add yourself gets a literal Control only once you add it to `literal-control` too.

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| C01 / C02 | ⌃A / ⌃E | `text.line_start` / `text.line_end` | Home / End | global | M1 | [A1]. Shadows Windows' Ctrl+A / Ctrl+E, which stay on ⌘A / ⌘E |
| C03 / C04 | ⌃F / ⌃B | `text.char_right` / `text.char_left` | Right / Left | global | M1 | [A1] |
| C05 / C06 | ⌃N / ⌃P | `text.line_down` / `text.line_up` | Down / Up | global | M1 | [A1] |
| C07 | ⌃D | `text.delete_char_right` | Delete | global | M1 (off) | [A1]. Even when switched on, File Explorer and the desktop swallow physical ⌃D (X23, X23s), because Ctrl+D deletes files there; Open/Save dialogs are covered only by the `file-dialogs` group (M3) |
| C08 | ⌃H | `text.delete_char_left` | Backspace | global | M1 (off) | [A1]. Off with C07, C09 and C11 (see above): outside a text field Backspace may delete the selection |
| C09 | ⌃K | `text.kill_to_line_end` | `seq(Shift+End, Delete)` (approximate) | global | M1 (off) | [A1]. No kill buffer yet, so ⌃Y cannot yank the text back (C10). At the end of a line it joins the next one; an existing selection is extended first |
| C10 | ⌃Y | `text.yank` | swallow (later: paste the kill buffer) | — | M3 | M1: no row, so native Ctrl+Y (redo in many Windows apps) |
| C11 | ⌃O | `text.open_line` | `seq(Shift+Enter, Left)` (approximate) | global | M1 (off) | [A1]. Inserts a line break after the caret. Shift+Enter, not Enter: chat composers (Slack, Teams, Discord) send the message on Enter, and on the Mac ⌃O never sends. It is still not a line break everywhere: Excel commits the cell, and a single-line web field or an address bar may act on Shift+Enter |
| C12, C13 | ⌃T / ⌃L | `text.transpose` / `text.center_view` | — | — | M3 | M1: no rows, so native Ctrl+T / Ctrl+L |
| C14a/b | ⌃⇧A / ⌃⇧E | `text.select_to_line_start` / `text.select_to_line_end` | Shift+Home / Shift+End | global | M1 | Provenance gap P1 |
| C14c/d | ⌃⇧F / ⌃⇧B | `text.select_char_right` / `text.select_char_left` | Shift+Right / Shift+Left | global | M1 | P1. Physical ⌃⇧F was Microsoft Pinyin's simplified/traditional toggle; the toggle stays reachable on ⇧⌘F (O2) |
| C14e/f | ⌃⇧N / ⌃⇧P | `text.select_line_down` / `text.select_line_up` | Shift+Down / Shift+Up | global | M1 | P1 |

## 15. The starter's extras

Four rows go further than a Mac does. They live in the user's layer (the starter file, §20), not in the built-in profile, so anyone can delete or edit them.

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| U01 | ⇧⌘V | `edit.paste_plain` | as ⌥⇧⌘V (A04) | starter, `only = ["windows"]` | M1 | The Mac's own ⌥⇧⌘V stays |
| U04 | ⌥⌘V | `clipboard.history` | Win+V | starter, `only = ["windows"]` | M1 | Clipboard history must be turned on in Windows |
| U05a | ⌥⌘← | `window.snap_left` | Win+Left | starter, `only = ["windows"]` | M1 | In every app, browsers included: a user's global row beats a built-in group row (SH4002 lists W03a). Browser tabs stay on ⇧⌘[ / ⇧⌘] and ⌃Tab |
| U05b | ⌥⌘→ | `window.snap_right` | Win+Right | starter, `only = ["windows"]` | M1 | As U05a |

**Before Same Hands goes Active, PowerToys Keyboard Manager must be off.** Under the map, KBM's shortcut rows keyed on LCtrl would fire from the *physical Control* key: ⌃Space → Win+Space would collide with E11, and ⌃; ⌃⇧4 ⌃⇧S ⌃⌥V would be remapped too. The F17–F19 and ⌥⌫ / ⌥← rows would be processed twice. If `windows_key` later moved to a non-Meta key, KBM's dead LWin rows would come back to life on it. While KBM is enabled the engine starts in Shadow mode (`[engine.windows] powertoys_kbm`). In M1 you switch KBM off yourself in PowerToys Settings. The importer and automatic switch-off arrive in M4.

## 16. Per-app context groups

Each foreground window resolves to one context: the app first, then its groups by priority, then global. Precedence is flattened at compile time ([config-spec.md](../config-spec.md)). Groups and their member lists are data (§18.2), and you can extend all of them.

### 16.1 App registry and Windows process names

| App id | Windows match (exe / top-level class) | macOS match (stored now, used in M5) | Group | M |
|---|---|---|---|---|
| `windows-terminal` | `WindowsTerminal.exe` | — | terminals, literal-control | M1 |
| `terminal-app`, `iterm2` | — | `com.apple.Terminal`, `com.googlecode.iterm2` | terminals, literal-control | M5 |
| `conhost` | class `ConsoleWindowClass` (a console window reports the shell's exe, not conhost.exe) | — | terminals, literal-control | M1 |
| `mintty`, `putty`, `kitty-putty` | `mintty.exe` (Git Bash, MSYS2, Cygwin), `putty.exe`, `kitty.exe` | — | terminals, literal-control | M1 |
| `wezterm`, `alacritty`, `tabby`, `hyper`, `warp` | `wezterm-gui.exe`, `alacritty.exe`, `Tabby.exe`, `Hyper.exe`, `warp.exe` | — | terminals, ctrl-shift-c-terminals, literal-control | M1 |
| `vscode-terminal` | `Code.exe`, `Code - Insiders.exe`, `VSCodium.exe`, `Windsurf.exe` + focused control `xterm-helper-textarea` | — | terminals, app-terminals, literal-control | M1 |
| `cursor-terminal`, `claude-terminal`, `chatgpt-terminal` | `Cursor.exe`, `Claude.exe`, `ChatGPT.exe` / `Codex.exe` + the same control | — | terminals, app-terminals, literal-control | M1 |
| `orca-terminal` | `Orca.exe` + the same control | — | terminals, app-terminals, ctrl-shift-c-terminals, literal-control | M1 |
| `emacs`, `gvim`, `nvim-qt`, `neovide` | `emacs.exe` / `runemacs.exe`, `gvim.exe`, `nvim-qt.exe`, `neovide.exe` | — | literal-control | M1 |
| `chrome` | `chrome.exe` + class `Chrome_WidgetWin_1` | `com.google.Chrome` | browsers | M1 |
| `edge` | `msedge.exe` + class `Chrome_WidgetWin_1` | `com.microsoft.edgemac` | browsers | M1 |
| `firefox` | `firefox.exe` + class `MozillaWindowClass` | `org.mozilla.firefox` | browsers | M1 |
| `brave` | `brave.exe` + class `Chrome_WidgetWin_1` | `com.brave.Browser` | browsers | M1 |
| `safari` | — | `com.apple.Safari` | browsers | M5 |
| `vscode` | `Code.exe` | `com.microsoft.VSCode` | editors | M1 |
| `explorer` | `explorer.exe` + class `CabinetWClass` | — (Finder is `finder`) | file-managers | M1 |
| `finder` | — | `com.apple.finder` | file-managers | M5 |
| `desktop` | `explorer.exe` + class `Progman` / `WorkerW` | — | shell-surfaces | M1 |
| `taskbar` | class `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` | — | shell-surfaces | M1 |
| `mstsc` | `mstsc.exe` | — | remote | M1 |
| `msrdc` | `msrdc.exe` (also hosts WSLg windows) | — | remote | M1 |
| `vmconnect` | `vmconnect.exe` | — | remote | M1 |
| `virtualbox` | `VirtualBoxVM.exe` | — | remote | M1 |
| `vmware` | `vmware.exe`, `vmplayer.exe`, `vmrc.exe` | — | remote | M1 |
| `parsec` | `parsecd.exe` | — | remote | M1 |
| `anydesk` | `AnyDesk.exe` | — | remote | M1 |
| `rustdesk` | `rustdesk.exe` | — | remote | M1 |
| `moonlight` | `Moonlight.exe` | — | remote | M1 |
| *(yours)* | `[group.games.match]` exe names; absolute path globs in the machine overlay | — | games | M1 (heuristics M3) |

The browsers match their main window class as well as the exe: the browser's Windows dialogs (`#32770`: Save As, Open, the system Print dialog) are not the browser window, so they get the global rows and never W14's typed settings URL and Enter. The group `literal-control` only keeps physical Control literal (T24, §16.2). Every terminal is in it; Emacs and the Vim GUIs are not in `terminals`, because that group also changes ⌘ (⌘C = Ctrl+Insert, unlisted ⌘ chords swallowed). They read Control themselves on the Mac too (Emacs.app, MacVim).

Not in M1: tab, find and window chords of the terminals other than Windows Terminal (swallowed there: M2, with `shell_family`); context matching by AUMID (M2, K12): an installed web app (PWA) of Edge or Chrome has the browser's exe and window class, so it still gets the browser rows, although ⌘Q, ⌘H and ⌘\` already treat it as its own app (design §6.3); VS Code forks as separate ids (Cursor, VSCodium, Windsurf; their terminals are known); JetBrains IDEs and Office (M3). Any of these can be added today with `[app.<id>.match]` and `groups` (§1 example).

### 16.2 Terminals (group `terminals`)

No ⌘ chord reaches the program in a terminal as a control character, and physical Control always arrives as typed. That holds for every terminal in §16.1, with Windows Terminal (and PSReadLine's defaults) refined furthest. This section also covers the group `literal-control`, which keeps physical Control literal in terminals, Emacs and the Vim GUIs.

Group-wide rules, all data:
- **F1t swallow:** `[group.terminals.unbound] cmd = "block"`. Any ⌘ chord no row claims is swallowed and logged as an "unmapped chord" (chord shape only). Gui-only actions (⌘S, ⌘O, ⌘P, ⌘B/I/U, ⌘K, ⌘L, ⌘↑ / ⌘↓ …) have no implementation here, so they end up in the same swallow.
- **Physical Control is literal:** ⌃C = SIGINT (a `protect = true` passthrough row in `terminals`, so a global `ctrl+c` binding of yours cannot take it), ⌃D = EOF, ⌃R = history search. The keys the Emacs rows (§14) take everywhere else, ⌃A ⌃E ⌃F ⌃B ⌃N ⌃P ⌃H ⌃D ⌃K ⌃O and ⌃⇧A/E/F/B/N/P, are protected passthrough rows (T24a–p) of the group `literal-control`, as in the Mac's Terminal. Its members are all terminals, Emacs, gVim, Neovim Qt and Neovide (§16.1). A terminal you add to `terminals` keeps a literal Control only once you add it to `literal-control` too (`[group.literal-control] add = ["<app id>"]`); otherwise the C rows reach it. The group has priority 30, below the other built-in groups, so a rule of yours in a higher group or the app wins (SH4005 if it overrides a protected row). ⌃← / ⌃→ still switch desktops (E06/E07).
- **Group defaults (`g` rows)** are catalog scoped impls for `group:terminals`. Every member gets them, including terminals you add with `[group.terminals] add = [...]`, and none of them can emit a control character. A CI lint (`xtask catalog-lint`) fails any `all` action whose Windows impl is Ctrl+letter (or Ctrl+Shift+letter, Ctrl+[ \ ]) unless it has such a scoped impl or a `terminal_safe = true` acknowledgement.
- In the table, scope `both` means a `group:terminals` scoped impl plus an `app:windows-terminal` one.
- WT reserves Ctrl+Shift+1…9 ("new tab with profile N"), so no row emits Ctrl+Shift+digit there.
- **Terminals inside other apps** (group `app-terminals`: VS Code and its forks, Cursor, Orca, Claude, ChatGPT) are apps of their own, told apart from the rest of the window by the class of the control with the keyboard (xterm.js: `xterm-helper-textarea`; [design §4.13](../design.md#413-context-tracking-and-context-modes-d24-d28)). ⌘ alone is swallowed there too, except for the chords the app takes before its terminal sees them (T26 VS Code: its commands that skip the shell; T27 Cursor: tried in 3.27; T28 Orca: its default shortcuts, but not ⌘B, which reaches the shell once Orca's own Ctrl+B is off). With ⇧ or ⌥ as well such a terminal types nothing, so those chords pass to the app, but for four (T25). Not looked at one by one: Claude and ChatGPT, so ⌘ with a letter or digit does nothing in their terminals unless a row below names it.
- **Terminals that copy with Ctrl+Shift+C** (group `ctrl-shift-c-terminals`: WezTerm, Alacritty, Tabby, Hyper, Warp, Orca) get T01s and T02s. The chords come from their documentation, Orca's from the program itself.

| row id | Mac chord | action id | Windows implementation (`terminals` default · Windows Terminal) | scope | tier | notes |
|---|---|---|---|---|---|---|
| T01s, T02s | ⌘C; ⌘V, ⌥⇧⌘V | `edit.copy`; `edit.paste`, `edit.paste_plain` | Ctrl+Shift+C; Ctrl+Shift+V | impl·group:ctrl-shift-c-terminals | M1 | instead of the two rows below |
| T01g · T01 | ⌘C | `edit.copy` | Ctrl+Insert (close) · Ctrl+Insert | both | M1 | Never Ctrl+C. With nothing selected, WT hands the chord on to the program. Ctrl+Shift+C then stops it like ^C (tried with bash and Command Prompt). Ctrl+Insert does not: bash types a stray `~`, PowerShell and Command Prompt do nothing |
| T02g · T02 | ⌘V, ⌥⇧⌘V | `edit.paste`, `edit.paste_plain` | Shift+Insert (close) · Ctrl+Shift+V | both | M1 | never Ctrl+V (literal-next) |
| T03 | ⌘X | `edit.cut` | block | impl·group:terminals | M1 | terminals have no cut |
| T04g · T04 | ⌘A | `edit.select_all` | block · Ctrl+Shift+A | both | M1 | |
| T04s | ⌘A | `edit.select_all` | Orca, Tabby, Hyper: Ctrl+Shift+A | impl·app:orca-terminal, tabby, hyper | M1 | their own key for it. VS Code, Cursor, WezTerm and Alacritty have none on Windows; Warp's picks blocks, not text |
| T05g · T05 | ⌘F | `edit.find` | block · Ctrl+Shift+F | both | M1 | |
| T06g · T06 | ⌘T | `tab.new` | block · Ctrl+Shift+T | both | M1 | |
| T07g · T07 | ⌘N | `doc.new` | block · Ctrl+Shift+N | both | M1 | WT: new window |
| T08g · T08 | ⌘W | `window.close` | block · Ctrl+Shift+W | both | M1 | WT closes the pane; the last pane closes the tab |
| T09g · T09 | ⌘1 … ⌘8 | `tab.select_1` … `_8` | block · Ctrl+Alt+1 … 8 | both | M1 | [M2] |
| T10g · T10 | ⌘9 | `tab.select_last` | block · Ctrl+Alt+9 | both | M1 | WT's default "switch to last tab" |
| T11g · T11 | ⇧⌘[ / ⇧⌘] | `tab.prev` / `tab.next` | block · Ctrl+Shift+Tab / Ctrl+Tab | both | M1 | |
| T11v | ⇧⌘[ / ⇧⌘] | `tab.prev` / `tab.next` | VS Code, Cursor: Ctrl+PageUp / Ctrl+PageDown | impl·app:vscode-terminal, cursor-terminal | M1 | the previous and next terminal, as on the Mac |
| T13 | ⌘= ⌘+ ⌘- ⌘0 | `view.zoom_*` | base: Ctrl+= / Ctrl+- / Ctrl+0 | global | M1 | WT font size |
| T13p | ⌘- | `view.zoom_out` | PuTTY, KiTTY: block | impl·app:putty, kitty-putty | M1 | they have no zoom and type a control character for Ctrl+- |
| T14 | ⌃⌘F | `window.toggle_fullscreen` | WT: F11 | impl·app:windows-terminal | M1 | other terminals: maximize toggle |
| T15 | ⌘← / ⌘→ | `text.line_start` / `_end` | base: Home / End | global | M1 | PSReadLine BeginningOfLine / EndOfLine [L1] |
| T16 | ⌥← / ⌥→ | `text.word_left` / `_right` | base: Ctrl+Left / Ctrl+Right | global | M1 | PSReadLine BackwardWord / NextWord |
| T17 | ⌥⌫ | `text.delete_word_back` | WT: Ctrl+Backspace | impl·app:windows-terminal | M1 | PSReadLine BackwardKillWord. K5 may switch it to Ctrl+W |
| T18g · T18 | ⌘⌫ | `text.delete_to_line_start` | block · Ctrl+Home | both | M1 | PSReadLine BackwardDeleteInput |
| T18a | ⌘⌫ | `text.delete_to_line_start` | Ctrl+U | impl·group:app-terminals | M1 | what VS Code and Orca send for ⌘⌫ on the Mac |
| T20 | ⌘⌦ | `text.delete_to_line_end` | WT: Ctrl+End | impl·app:windows-terminal | M1 | PSReadLine ForwardDeleteInput |
| T22 | ⌘Q / ⌘, | `app.quit` / `app.settings` | base: `builtin quit_app` (closes every Windows Terminal window) / Ctrl+, | global | M1 | |
| T23 | ⌘Z / ⇧⌘Z | `edit.undo` / `edit.redo` | block | impl·group:terminals | M1 | WT is one app whether a tab runs PowerShell, cmd or WSL, and Ctrl+Z suspends a WSL job. PowerShell-only users get PSReadLine Undo back with one row (§20, commented) |
| — | ⌃C (physical Control) | `passthrough` (`protect = true`) | native Ctrl+C = SIGINT | group:terminals | M1 | |
| T24a–j | ⌃A ⌃E ⌃F ⌃B ⌃N ⌃P ⌃H ⌃D ⌃K ⌃O (physical Control) | `passthrough` (`protect = true`) | native Ctrl+A … Ctrl+O | group:literal-control | M1 | The shell (or the program in it) gets the literal Control key, as in the Mac's Terminal (in bash: line start and end, history, EOF, kill line …). The Emacs rows (§14) never apply in a member of `literal-control` |
| T24k–p | ⌃⇧A ⌃⇧E ⌃⇧F ⌃⇧B ⌃⇧N ⌃⇧P | `passthrough` (`protect = true`) | native Ctrl+Shift+A … Ctrl+Shift+P | group:literal-control | M1 | Keeps C14a–f out of terminals, consoles, Emacs and the Vim GUIs; WT's own Ctrl+Shift chords (Ctrl+Shift+F find, Ctrl+Shift+P command palette …) keep working |
| T25a–d | ⇧⌘2 ⇧⌘6 ⇧⌘- ⇧⌘⌫ | `block` | swallowed | group:app-terminals | M1 | the four ⇧⌘ chords xterm.js types (Ctrl+@, Ctrl+^, Ctrl+_, Ctrl+H) |
| T26a–m | ⌘F ⌘J ⌘K ⌘P ⌘1 … ⌘9 | `passthrough` | native Ctrl+F … Ctrl+9 | app:vscode-terminal | M1 | VS Code's own commands: find, panel, ⌘K chords, Quick Open, editor groups |
| T27a–o | the same and ⌘L ⌘N | `passthrough` | native Ctrl+F … Ctrl+9 | app:cursor-terminal | M1 | also Cursor's chat and new agent |
| T28a–u | ⌘E ⌘F ⌘K ⌘L ⌘N ⌘P ⌘T ⌘W ⌘[ ⌘] ⇧⌘[ ⇧⌘] ⌘1 … ⌘9 | `passthrough` | native Ctrl+E … Ctrl+9 | app:orca-terminal | M1 | Orca's default shortcuts |
| T29g · T29v | ⌘G / ⇧⌘G | `edit.find_next` / `edit.find_prev` | block · VS Code, Cursor: F3 / Shift+F3 | impl·group:terminals, impl·app | M1 | elsewhere F3 reaches the program: a Command Prompt repeats its last command |
| F1t | any other ⌘ chord | (fallback) | swallowed | `[group.terminals.unbound]` | M1 | e.g. ⌘S (XOFF), ⌘D (EOF), ⌘\ (SIGQUIT), ⌘U (kill line) never reach the shell |
| T12 | ⌘K | `terminal.clear` | WT needs a `clearBuffer` binding (none by default) | app | M2 | M1: swallowed |
| T19 | ⌥⌦ | `text.delete_word_forward` | Alt+D | app | M2 | needs `shell_family`. M1: Alt+Delete passes |
| T21 | ⌘↑ / ⌘↓ | `terminal.scroll_line_up` / `_down` | Ctrl+Shift+Up / Down | app | M2 | M1: swallowed |

Where the chords for copy, paste and select all come from: tried in Cursor 3.27; Windows Terminal's default key bindings; Orca's, Claude's and ChatGPT's own program files; the documentation of the others.

### 16.3 File Explorer, desktop and taskbar

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| X01 | ⌘↑ | `nav.parent_folder` | Alt+Up | group:file-managers | M1 | [A1] Finder [M1] |
| X02 | ⌘↓ | `file.open_selected` | Enter | group:file-managers | M1 | [A1] Finder "open the selected item". In the address bar, the search box or a rename box Enter confirms the text instead (open item O5) |
| X04a/b | ⌘[ / ⌘] | `nav.back` / `nav.forward` | Alt+Left / Alt+Right | group:file-managers | M1 | |
| X05 | ⌘⌫ | `file.move_to_trash` | Delete (Recycle Bin) | group:file-managers | M1 | Without it, B16 would select to the start and Backspace (= go back). In the address bar or rename box it deletes one character forward. Accepted until the M3 focus probe (open item O5) |
| X08 | ⌘D | `block` (`protect = true`) | swallowed | group:file-managers | M1 | Ctrl+D would delete the selection. `file.duplicate` (clipboard-preserving copy/paste) arrives in M2 |
| X09 | ⌘I | `file.get_info` | Alt+Enter (the Properties dialog) | group:file-managers | M1 | [A1] Finder Get Info. Replaces A17b (⌘I = Ctrl+I) in File Explorer |
| X19 | ⌘Q | `block` (`protect = true`) | swallowed | group:file-managers | M1 | Finder has no Quit. ⌘W closes the tab or window |
| X23 | ⌃D (physical Control) | `block` (`protect = true`) | swallowed | group:file-managers | M1 | [M1] Ctrl+D would delete the selection; in Finder ⌃D does nothing. Also keeps C07 (§14) away from the file list when you switch it on |
| X24 | ⌃K (physical Control) | `block` (`protect = true`) | swallowed | group:file-managers | M1 | Keeps C09 (§14, opt-in) away from the file list: its Shift+End, Delete would select to the last file and delete the selection |
| X05b | ⌘⌦ (`cmd+forwarddelete`) | `block` (`protect = true`) | swallowed | group:file-managers | M1 | Keeps B18 (§7, opt-in) away from the file list for the same reason; Finder ignores ⌘⌦ |
| D13 | ⌃⌘F | `window.toggle_fullscreen` | F11 | impl·app:explorer | M1 | |
| D06s | ⌘Q on the desktop / taskbar | `block` (`protect = true`) | swallowed | group:shell-surfaces | M1 | A backstop: Alt+F4 there opens Shut Down, and `quit_app` itself never touches the desktop or taskbar |
| X08s | ⌘D on the desktop / taskbar | `block` (`protect = true`) | swallowed | group:shell-surfaces | M1 | Ctrl+D deletes desktop items |
| X23s | ⌃D on the desktop / taskbar | `block` (`protect = true`) | swallowed | group:shell-surfaces | M1 | Physical Control+D, for the same reason |
| X24s, X05bs | ⌃K, ⌘⌦ on the desktop / taskbar | `block` (`protect = true`) | swallowed | group:shell-surfaces | M1 | Keep C09 and B18 (opt-in) from selecting and deleting desktop items |
| X11, X12, X21 | ⌘N ⌘T ⌘W, ⇧⌘N; ⇧⌘[ ]; ⌘R | (base / fallback) | Ctrl+N new window, Ctrl+T, Ctrl+W, Ctrl+Shift+N new folder; Ctrl+Shift+Tab / Ctrl+Tab; Ctrl+R refresh | — | M1 | goldens only. ⌘R differs from the Mac (Show Original) |
| X03 | ⌘O | `file.open_selected` | Enter | group:file-managers | M3 | focus-gated. M1: ⌘O = Ctrl+O (A13) |
| X10 | ↩ | `file.rename` | F2 | group:file-managers | M3 | file list focus only |
| X06, X07 | ⇧⌘⌫, ⌥⇧⌘⌫ | `file.empty_trash`, `file.empty_trash_now` | empty Recycle Bin (with / without confirmation) | group:file-managers | M3 (X07 off) | |
| X13 | ⌘1–⌘4 | `view.icons` / `view.list` / `view.columns` / `view.gallery` | Ctrl+Shift+2 / 6 / 5 / 1 | group:file-managers | M3 | M1: ⌘1–⌘8 select Explorer tabs (A30) |
| X14 | ⇧⌘G | `nav.go_to_folder` | Alt+D | group:file-managers | M1 | type or paste a path. Without the row it would be A10, Shift+F3 |
| X15 | ⇧⌘P | `view.toggle_preview_pane` | Alt+P | group:file-managers | M3 | |
| X16 | ⇧⌘H ⇧⌘D ⌥⌘L ⇧⌘O ⇧⌘C | `nav.home_folder`, `nav.desktop_folder`, `nav.downloads_folder`, `nav.documents_folder`, `nav.computer` | Alt+D, `shell:` path, Enter | group:file-managers | M3 | |
| X17, X18, X20 | Space / ⌘Y, ⌥⌘V, ⇧⌘. | `file.quick_look`, `file.paste_move`, `view.toggle_hidden` | — | group:file-managers | M3 | ⌥⌘V is U04 on Windows |
| X22 | ⌘D in Open/Save dialogs | `nav.desktop_folder` | — | group `file-dialogs` | M3 | |

### 16.4 Browsers (Chrome, Edge, Brave, Firefox)

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| W01a/b | ⌘[ / ⌘] | `nav.back` / `nav.forward` | Alt+Left / Alt+Right | group:browsers | M1 | [A7] [G1] |
| W02 | ⇧⌘[ / ⇧⌘] | `tab.prev` / `tab.next` | Ctrl+Shift+Tab / Ctrl+Tab | (A29) | M1 | §8 |
| W03a/b | ⌥⌘← / ⌥⌘→ | `tab.prev` / `tab.next` | Ctrl+Shift+Tab / Ctrl+Tab | group:browsers | M1 | Outranked by U05a/b (snap) |
| W04 | ⌘Y | `browser.history` | Ctrl+H | group:browsers | M1 | [G1] |
| W06 | ⇧⌘J | `browser.downloads` | Ctrl+J | group:browsers | M1 | Chrome's Mac chord. Firefox's ⌘J reaches Ctrl+J (Downloads) through the fallback *(verify [F1])* |
| W08 | ⌥⌘I | `browser.devtools` | Ctrl+Shift+I | group:browsers | M1 | |
| W09 | ⌥⌘J | `browser.devtools_console` | Ctrl+Shift+J | group:browsers | M1 | Firefox: Ctrl+Shift+J is the Browser Console; its web console is Ctrl+Shift+K *(verify)* |
| W10 | ⌥⌘U | `browser.view_source` | Ctrl+U | group:browsers | M1 | |
| W12 | ⌘L | `nav.address_bar` | Ctrl+L **N** | global·gui | M1 | A global row (address bars exist outside browsers too). Swallowed in terminals, where Ctrl+L would clear the screen |
| W14 | ⌘, | `app.settings` (browser scoped impls) | Chrome: `seq(Ctrl+T, wait 150 ms, Ctrl+L, text "chrome://settings", Delete, Enter)`; Edge, Brave and Firefox the same with `edge://settings`, `brave://settings`, `about:preferences` | impl·app:chrome, edge, brave, firefox | M1 | As on the Mac, the settings page opens in a new tab. Only in the browser's main window: the four apps match `Chrome_WidgetWin_1` or `MozillaWindowClass` as well as the exe, so a Save As, Open or Print dialog (`#32770`) gets the global ⌘, row (Ctrl+,) and never the typed URL and Enter. Ctrl+L puts the focus in the address bar even when a new-tab page takes it, and Delete drops an inline autocompletion before Enter. If a slow new tab misses the typed text, raise `wait_ms` in your own `[[action."app.settings".scoped]]` entry |
| W15 | ⇧⌘⌫ | `browser.clear_data` | Ctrl+Shift+Delete | group:browsers | M1 | Windows needs Delete, not Backspace |
| W16 | ⌃⌘F | `window.toggle_fullscreen` | F11 | impl·group:browsers | M1 | |
| W17a/b | ⌘G / ⇧⌘G | `edit.find_next` / `edit.find_prev` | Ctrl+G / Ctrl+Shift+G | impl·group:browsers | M1 | [G1] |
| W19 | ⇧⌘N ⇧⌘T ⇧⌘W ⌘D ⌘R ⇧⌘R … | (fallback) | Ctrl + the same keys | — | M1 | goldens only |
| W05 | ⇧⌘H | `browser.home_page` | Alt+Home | group:browsers | M1 | not in Firefox (W05f) |
| W05f | ⇧⌘H | `browser.history` | Ctrl+H | app:firefox | M1 | Firefox shows the history there |
| W07 | ⌥⌘B | `browser.bookmarks_manager` | Ctrl+Shift+O | group:browsers | M1 | Firefox opens its Library window |
| W13 | ⌥⌘F | `browser.search_web` | Ctrl+K | group:browsers | M1 | |
| W18 | ⌘← / ⌘→ outside text fields | `nav.back` / `nav.forward` | Alt+Left / Alt+Right | group:browsers, `when` | M3 | M1 keeps B01/B02 (Home/End) |
| W11 | ⌥⌘C (inspect element) | `browser.inspect` | Ctrl+Shift+C | group:browsers | M1 | |

### 16.5 VS Code (`app:vscode`)

| row id | Mac chord | action id | Windows implementation | scope | tier | notes |
|---|---|---|---|---|---|---|
| V01a/b | ⌥↑ / ⌥↓ | `vscode:editor.action.moveLinesUpAction` / `moveLinesDownAction` | Alt+Up / Alt+Down | app:vscode | M1 | [V1]. Overrides B12/B13 |
| V02a/b | ⇧⌥↑ / ⇧⌥↓ | `vscode:editor.action.copyLinesUpAction` / `copyLinesDownAction` | Shift+Alt+Up / Shift+Alt+Down | app:vscode | M1 | Overrides B14 |
| V04 | ⌥⌘F | `vscode:editor.action.startFindReplaceAction` | Ctrl+H | app:vscode | M1 | |
| V08a/b | ⌘[ / ⌘] | `vscode:editor.action.outdentLines` / `indentLines` | Ctrl+[ / Ctrl+] **N** | app:vscode | M1 | |
| V11 | ⌃⌘F | `window.toggle_fullscreen` | F11 | impl·app:vscode | M1 | part of D13 |
| V03, V10 | ⌥⌘↑/↓; ⌘K ⌘X chords | (fallback) | Ctrl+Alt+Up/Down; Ctrl+K Ctrl+X | — | M1 | goldens only |
| V06 | ⌃G, ⌃\`, ⌃⇧\` | (native) | Ctrl+G, Ctrl+\`, Ctrl+Shift+\` | — | M1 | Control is native |
| V09, V14 | ⌘⌫; ⇧⌘Z | (base) | B16; Ctrl+Y | — | M1 | |
| V05a/b | ⌃- / ⌃⇧- | `nav.back` / `nav.forward` | Alt+Left / Alt+Right | app:vscode | M1 | native Ctrl+- would zoom out |
| V07a/b | ⌥⌘[ / ⌥⌘] | `vscode:editor.fold` / `vscode:editor.unfold` | Ctrl+Shift+[ / ] | app:vscode | M1 | |
| V13 | ⌘C in the integrated terminal | `edit.copy` | Ctrl+Insert (T01g) | app:vscode-terminal | M1 | a terminal like any other (§16.2) |

### 16.6 Remote desktops and VMs (group `remote`, mode `raw`)

- **Raw** = hardware events pass untranslated, so the remote machine translates (a Mac target, or a PC that runs Same Hands itself). Leaving a raw context triggers a proactive rehook, because RDP clients install their own hooks.
- With the default map the remote sees **Left ⌘ as Right Ctrl** (Windows convention on a Windows target) and **Right ⌘ as Win** (with mstsc "Apply Windows key combinations: On the remote computer"). Win+L still locks the *local* PC. Re-synthesizing Win for ⌘ (`remote_cmd = "win"`) needs the lazy-Cmd path: M3.
- **VirtualBox caveat.** VirtualBox's default Host key is Right Ctrl, which Left ⌘ now produces. In a VM window ⌘R resets the VM, ⌘Q opens the power-off dialog, ⌘H sends ACPI shutdown, ⌘T takes a snapshot, ⌘F / ⌘C toggle full-screen / scaled mode, and a lone ⌘ toggles keyboard capture. `samehands setup` / `check` warn (SH6014) when `GUI/Input/HostKeyCombination` is 163 or unset. Fix: choose another Host key in VirtualBox's preferences. VirtualBox is not installed on the reference PC.
- `msrdc.exe` also hosts WSLg Linux windows. To translate those locally, use `[group.remote] exclude = ["msrdc"]`. Telling them apart automatically is M3 (K22).
- Change anything: `[group.remote] add` / `exclude` / `mode = "active"`, or `[app.<id>] mode` for one client.

### 16.7 Games (group `games`, mode `off`)

- `off` = the hook thread hard-releases and **unhooks** while a member is in front, then rehooks when focus leaves. With the map active, Left ⌘ is Ctrl and Right ⌘ is Win while unhooked. The watchdog does not fight the unhook.
- **No built-in members.** List your games with `[group.games.match] windows = { exe = [...] }` in `samehands.toml`, and put absolute path globs (e.g. `D:/SteamLibrary/steamapps/common/*`) in the machine overlay. Lists are unioned across layers. The tray also has Pause.
- Anti-cheat software may object to an elevated hooking process even while it is unhooked (a documented risk). Automatic detection (QUNS_BUSY plus monitor coverage plus a second hint, ABN_FULLSCREENAPP, anti-cheat lists) is M3 (K21).

### 16.8 Later groups

| Group | Rows (draft ids) | M | Notes |
|---|---|---|---|
| JetBrains | J01 ⇧⌘Z → `edit.redo` scoped Ctrl+Shift+Z (Ctrl+Y deletes a line); J03 ⌘W → `window.close` scoped Ctrl+F4; others as `jetbrains:*` | M3 | the IDE stays on its Windows keymap; check against the reference cards first (K23) |
| Office | O01 Excel grid ⌘arrows (`excel:sheet.edge_*`, focus-gated); O02 ⇧⌘S → F12; O03 Word find next; O04 paste style (build-dependent); O05 Outlook ⌘F → Ctrl+E; O06–O08 | M3 | `office_build` attribute (M365/2024 vs 2021 and older) |
| File dialogs | X22, ⌘↑ / ⌘D in Open/Save dialogs | M3 | class `#32770` with a shell view |
| More terminals | tabs, find and windows by ⌘ in conhost, WezTerm, Alacritty, mintty (swallowed now), `shell_family` | M2 | §16.2 |

## 17. Known gaps and open items

| Id | Item | Default today | Decided by |
|---|---|---|---|
| O1 | Option lazy (no menu-bar flashes or accidental language switches, but ⌥+click does nothing) vs native (⌥+click works, masking prevents side effects) | lazy | user (design.md open questions) |
| O2 | May `samehands setup` turn off Windows' Left Alt+Shift / Ctrl+Shift input hotkeys and Pinyin's Ctrl+. / Ctrl+Shift+F? Masking covers the chords meanwhile (SH6012). Physical ⌃⇧F is now C14c, so Pinyin's Ctrl+Shift+F is reached through ⇧⌘F | hotkeys left on | user |
| O3 | ⌃Space: Mac "previous input source" (E11) vs Pinyin's Ctrl+Space toggle | E11 on | user; one-line switch-off in §1 |
| O4 | Other keyboards and G HUB: the map is global. On another PC keyboard, Left Win becomes Cmd, Right Win stays Win, and its Right Ctrl also reads as Cmd | — | user (K1 records G HUB behaviour) |
| O5 | M1 approximations: ⌘Q closes every window of the app, but an app that lives on in the tray keeps running, and Chromium browsers and VS Code then restore only the last window at the next start (Firefox uses its own Quit); ⌘H and ⌥⌘H minimize, because Windows has no hide; ⌘⌦ and ⌃K (both off by default) send Shift+End, Delete (an existing selection is extended first, and in wrapped text End stops at the visual line end); ⌘Tab lists windows, not apps (D01); in File Explorer ⌘⌫ = Delete and ⌘↓ = Enter even in the address bar or a rename box | as listed | user; M2 jobs (hidden windows restored when the app is activated), M3 focus probe |
| O6 | ⌘Z in Windows Terminal blocked (WSL Ctrl+Z = suspend) | blocked | user; opt-in row in §20 |
| O7 | ⌃D, ⌃K and ⌃O (C07, C09, C11) ship off: outside a text field their Delete, Shift+End then Delete, and Enter would delete or open the selected files, mail or cells | off; `[rows] enable = ["C07", "C09", "C11"]` | user; M3 focus probe (`when = "text"`) |
| G1 | D04/D05 (⌘\`) bring the next window forward with `SetForegroundWindow` from the elevated daemon; K8 checks that Windows' foreground rules allow it on the reference PC. In VS Code ⌘\` now cycles windows, and the terminal toggle stays on ⌃\` (as on the Mac) | rows on | K8 |
| G2 | T17's chord depends on K5 | Ctrl+Backspace | K5 |
| G3 | KY08 VK_SLEEP and KY13 Num Lock swallow depend on K7 | as listed | K7 |
| G4 | Lone Left ⌘ tap = Right Ctrl tap reaches the OS. PowerToys Find My Mouse (double Ctrl) must not trigger | — | K3 |
| G5 | B16 on the desktop: selects icons, then Backspace does nothing. Harmless; a desktop X05 can be added in M3 | — | M3 |
| G6 | Terminals that are not recognised (JetBrains, Zed, a terminal in a web page): ⌘C with no selection = SIGINT | — | those built on xterm.js can be added on the settings app's Terminals page; the others later |
| G7 | Terminals other than Windows Terminal: ⌘⌦ (once switched on) sends Shift+End, Delete (no group default exists). The Control of a terminal you add stays literal only once it is in `literal-control` too | — | M2 per-terminal rows |
| P1 | Provenance for B16, B17, B18 and C14a–f (§2); the T24 rows have no `source` either | `note`, no `source` | user sign-off or a source |

<details>
<summary>Changes from the profile-section draft (for readers of the design history)</summary>

| Draft | Now | Why |
|---|---|---|
| key rows K01–K14, mouse rows M01–M07 | KY01–KY14, MS01–MS07 | no clash with spike (K) or milestone (M) ids |
| `file.save` / `save_as` / `open` / `new` / `print` | `doc.*` | registry: `file.*` is for file-manager items |
| `edit.find_previous`, `edit.cancel_or_app`, `tab.go_n`, `tab.go_last` | `edit.find_prev`, `edit.cancel`, `tab.select_1`…`_8`, `tab.select_last` | registry naming rules |
| `text.delete_word_left` / `_right` | `text.delete_word_back` / `_forward` | direction rule |
| `app.switch_next` / `_prev`, `window.next_of_app` / `prev_of_app` | `app.switcher` (one session), `window.cycle_app_windows` / `_reverse` | registry |
| `system.lock`, `system.mission_control`, `system.app_windows`, `system.space_*`, `system.show_desktop` | `system.lock_screen`, `desktop.*` | registry |
| `input.switch_language_backward`, `input.previous_source`, `input.next_source` | E10b = `input.switch_language` with Shift; `input.switch_language_previous`; `input.switch_language` | one session reversed by native Shift |
| `window.tile_*`, `app.force_quit_panel`, `go.parent_folder`, `nav.focus_address`, `history.show`, `devtools.*`, `screenshot.app`, `editor.*`, `terminal.clear_scrollback` | `window.snap_*`, `system.force_quit`, `nav.parent_folder`, `nav.address_bar`, `browser.*`, `screenshot.toolbar`, `vscode:editor.action.*`, `terminal.clear` | registry |
| `[[bind]]` with `hosts`, `kind`, `tier`, `except`, `app_keys`, `windows_impl."@terminal[...]"` | `only`, catalog `scoped`, milestones, a scoped `"unbind"`, `send` + `on.<os>` | one schema |
| hook-only default, `apple.rctrl` variant | one `apple` profile; the Scancode Map is generated (Left ⌘ only); Right ⌘ = Windows key | decisions 5, 6 |
| E13 ⌥Space launcher by default; E16 ⌃⌥⌘ escape hatch | unbound; not shipped | decisions 3, 5 |
| U07 ⇧⌘S → Win+Shift+S | dropped | decision 7 |
| D06 close all windows, D11 minimize all | as drafted since 2026-11-07 (Alt+F4 and minimize the front window before) | the app window builtins moved into M1 |
| D14 launch taskmgr, S07 AUMID launch, KY08 SetSuspendState first | Ctrl+Shift+Esc, Win+Shift+R, VK_SLEEP first | M1 has no launches |
| T10 WT ⌘9 n/a | Ctrl+Alt+9 | WT default |
| emacs C rows MVP | C01–C06, C14a–f on; C07, C08, C09, C11 shipped off; C10, C12, C13 M3 | ⌃D, ⌃H, ⌃K and ⌃O need the focus probe; T24 keeps the `literal-control` apps literal |
| X03/X10, O01, W18 | M3 | need the focus probe |
| A28 ⌘E, A22–A27, D16, E02, E03, E08, E14, S05, S06, S08 | M2/M3 | need jobs, focus or capture |

</details>

## 18. Catalog data this profile seeds

Every block below was parsed with Python 3.13 `tomllib` and carries the `# kind:` marker that `cargo xtask docs-toml` loads it as.

### 18.1 Scoped impls (`[[action."<id>".scoped]]` across `data/catalog/actions/*.toml`)

```toml
# kind: builtin
# The `scoped` impls this profile defines, as they appear across data/catalog/actions/*.toml (the base impl.windows /
# impl.macos rows and `source` of each action are omitted here; see the group tables). Lookup order (per context):
# user scoped > catalog scoped (app, then group) > user global impl > catalog impl.windows.
version = 1

# ---- group:terminals: safe in EVERY terminal, including ones the user adds with [group.terminals] add = [...] ----
[[action."edit.copy".scoped]]               # T01g: never Ctrl+C (SIGINT)
scope        = "group:terminals"
impl.windows = { chord = "ctrl+insert", fidelity = "close" }

[[action."edit.paste".scoped]]              # T02g: never Ctrl+V (literal-next)
scope        = "group:terminals"
impl.windows = { chord = "shift+insert", fidelity = "close" }

[[action."edit.paste_plain".scoped]]        # T02g
scope        = "group:terminals"
impl.windows = { chord = "shift+insert", fidelity = "close" }

[[action."edit.cut".scoped]]                # T03: terminals have no cut
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."edit.undo".scoped]]               # T23: Ctrl+Z would suspend a WSL job
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."edit.redo".scoped]]               # T23
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."edit.select_all".scoped]]         # T04g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."edit.find".scoped]]               # T05g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.new".scoped]]                 # T06g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."doc.new".scoped]]                 # T07g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."window.close".scoped]]            # T08g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_1".scoped]]            # T09g (tab.select_1 .. tab.select_8)
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_2".scoped]]
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_3".scoped]]
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_4".scoped]]
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_5".scoped]]
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_6".scoped]]
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_7".scoped]]
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_8".scoped]]
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.select_last".scoped]]         # T10g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.prev".scoped]]                # T11g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."tab.next".scoped]]                # T11g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."edit.find_next".scoped]]          # T29g: F3 would go to the program (a Command Prompt repeats its last command)
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."edit.find_prev".scoped]]          # T29g
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

[[action."text.delete_to_line_start".scoped]]   # T18g: Shift+Home would scroll, and Backspace delete one character
scope        = "group:terminals"
impl.windows = { unsupported = "block" }

# ---- terminals that copy with Ctrl+Shift+C, terminals inside other apps, PuTTY ----
[[action."edit.copy".scoped]]               # T01s
scope        = "group:ctrl-shift-c-terminals"
impl.windows = { chord = "ctrl+shift+c" }

[[action."edit.paste".scoped]]              # T02s
scope        = "group:ctrl-shift-c-terminals"
impl.windows = { chord = "ctrl+shift+v" }

[[action."edit.paste_plain".scoped]]        # T02s
scope        = "group:ctrl-shift-c-terminals"
impl.windows = { chord = "ctrl+shift+v" }

[[action."text.delete_to_line_start".scoped]]   # T18a: what VS Code and Orca send for Cmd+Backspace on the Mac
scope        = "group:app-terminals"
impl.windows = { chord = "ctrl+u" }

[[action."edit.find_next".scoped]]          # T29v
scope        = "app:vscode-terminal"
impl.windows = { chord = "f3" }

[[action."edit.find_next".scoped]]          # T29v
scope        = "app:cursor-terminal"
impl.windows = { chord = "f3" }

[[action."edit.find_prev".scoped]]          # T29v
scope        = "app:vscode-terminal"
impl.windows = { chord = "shift+f3" }

[[action."edit.find_prev".scoped]]          # T29v
scope        = "app:cursor-terminal"
impl.windows = { chord = "shift+f3" }

[[action."tab.prev".scoped]]                # T11v: the previous terminal, as Shift+Cmd+[ does there on the Mac
scope        = "app:vscode-terminal"
impl.windows = { chord = "ctrl+pageup" }

[[action."tab.prev".scoped]]                # T11v
scope        = "app:cursor-terminal"
impl.windows = { chord = "ctrl+pageup" }

[[action."tab.next".scoped]]                # T11v
scope        = "app:vscode-terminal"
impl.windows = { chord = "ctrl+pagedown" }

[[action."tab.next".scoped]]                # T11v
scope        = "app:cursor-terminal"
impl.windows = { chord = "ctrl+pagedown" }

[[action."view.zoom_out".scoped]]           # T13p: PuTTY has no zoom and types a control character for Ctrl+-
scope        = "app:putty"
impl.windows = { unsupported = "block" }

[[action."view.zoom_out".scoped]]           # T13p
scope        = "app:kitty-putty"
impl.windows = { unsupported = "block" }

# ---- app:orca-terminal, app:tabby, app:hyper ----
[[action."edit.select_all".scoped]]         # T04s: they select all with the same keys as Windows Terminal
scope        = "app:orca-terminal"
impl.windows = { chord = "ctrl+shift+a" }

[[action."edit.select_all".scoped]]         # T04s
scope        = "app:tabby"
impl.windows = { chord = "ctrl+shift+a" }

[[action."edit.select_all".scoped]]         # T04s
scope        = "app:hyper"
impl.windows = { chord = "ctrl+shift+a" }

# ---- app:windows-terminal (PSReadLine defaults; refine the group defaults) ----
[[action."edit.copy".scoped]]               # T01: Ctrl+Shift+C stops the program when nothing is selected
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+insert" }

[[action."edit.paste".scoped]]              # T02
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+v" }

[[action."edit.paste_plain".scoped]]        # T02
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+v" }

[[action."edit.select_all".scoped]]         # T04
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+a" }

[[action."edit.find".scoped]]               # T05
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+f" }

[[action."tab.new".scoped]]                 # T06
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+t" }

[[action."doc.new".scoped]]                 # T07: new window
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+n" }

[[action."window.close".scoped]]            # T08: close pane (WT closes the tab/window with its last pane)
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+w" }

[[action."tab.select_1".scoped]]            # T09 (WT reserves Ctrl+Shift+1..9 for "new tab with profile N")
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+1" }

[[action."tab.select_2".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+2" }

[[action."tab.select_3".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+3" }

[[action."tab.select_4".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+4" }

[[action."tab.select_5".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+5" }

[[action."tab.select_6".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+6" }

[[action."tab.select_7".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+7" }

[[action."tab.select_8".scoped]]
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+8" }

[[action."tab.select_last".scoped]]         # T10: WT's default "switch to last tab"
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+alt+9" }

[[action."tab.prev".scoped]]                # T11
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+shift+tab" }

[[action."tab.next".scoped]]                # T11
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+tab" }

[[action."window.toggle_fullscreen".scoped]]   # T14
scope        = "app:windows-terminal"
impl.windows = { chord = "f11" }

[[action."text.delete_word_back".scoped]]   # T17: PSReadLine BackwardKillWord; K5 may switch it to ctrl+w
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+backspace" }

[[action."text.delete_to_line_start".scoped]]  # T18: PSReadLine BackwardDeleteInput
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+home" }

[[action."text.delete_to_line_end".scoped]]   # T20: PSReadLine ForwardDeleteInput
scope        = "app:windows-terminal"
impl.windows = { chord = "ctrl+end" }

# ---- browsers, File Explorer, VS Code ----
[[action."edit.find_next".scoped]]          # W17a
scope        = "group:browsers"
impl.windows = { chord = "ctrl+g" }

[[action."edit.find_prev".scoped]]          # W17b
scope        = "group:browsers"
impl.windows = { chord = "ctrl+shift+g" }

[[action."window.toggle_fullscreen".scoped]]   # W16
scope        = "group:browsers"
impl.windows = { chord = "f11" }

[[action."app.settings".scoped]]            # W14: as on the Mac, the settings page opens in a new tab
scope        = "app:chrome"
impl.windows = { seq = ["ctrl+t", { wait_ms = 150 }, "ctrl+l", { text = "chrome://settings" }, "delete", "enter"] }

[[action."app.settings".scoped]]            # W14
scope        = "app:edge"
impl.windows = { seq = ["ctrl+t", { wait_ms = 150 }, "ctrl+l", { text = "edge://settings" }, "delete", "enter"] }

[[action."app.settings".scoped]]            # W14
scope        = "app:brave"
impl.windows = { seq = ["ctrl+t", { wait_ms = 150 }, "ctrl+l", { text = "brave://settings" }, "delete", "enter"] }

[[action."app.settings".scoped]]            # W14
scope        = "app:firefox"
impl.windows = { seq = ["ctrl+t", { wait_ms = 150 }, "ctrl+l", { text = "about:preferences" }, "delete", "enter"] }

[[action."app.quit".scoped]]                # D06 in Firefox: its own Quit keeps every window for the next start
scope        = "app:firefox"
impl.windows = { chord = "ctrl+shift+q" }   # Firefox may ask to confirm first

[[action."window.toggle_fullscreen".scoped]]   # D13 in File Explorer
scope        = "app:explorer"
impl.windows = { chord = "f11" }

[[action."window.toggle_fullscreen".scoped]]   # V11
scope        = "app:vscode"
impl.windows = { chord = "f11" }
```

### 18.2 Groups and app registry (`data/catalog/apps/core.toml`)

The process names of §16.1. Built-in groups ship no matchers; members come from each app's `groups`. Your `[group.<id>.match]` lists are unioned with them, while `[app.<id>.match].<os>` replaces the built-in matcher for that OS.

```toml
# kind: builtin
# data/catalog/apps/core.toml -- built-in groups and cross-OS app registry (M1 ids).
# Users extend or change all of it: [group.<id>] add / exclude / mode / [group.<id>.match], [app.<id>.match].
version = 1

[group.terminals]
title    = "Terminals"
priority = 50
traits   = ["terminal"]                   # gui-only actions have no implementation here; F1t swallow applies

[group.app-terminals]                     # members of `terminals` that are only a part of an app's window
title    = "Terminals inside other apps"
priority = 56

[group.ctrl-shift-c-terminals]            # members of `terminals` that do not copy with Ctrl+Insert
title    = "Terminals that copy with Ctrl+Shift+C"
priority = 55

[group.literal-control]                   # physical Control stays literal here (T24 rows in data/profiles/mac.toml)
title    = "Apps that read Control literally"
priority = 30                             # below the other built-in groups: a user's rule there or here wins (SH4005)

[group.browsers]
title    = "Browsers"
priority = 40

[group.editors]
title    = "Editors"
priority = 40

[group.file-managers]
title    = "File managers"
priority = 40

[group.shell-surfaces]
title    = "Desktop"
priority = 60

[group.remote]
title    = "Remote desktops and VMs"
priority = 100
mode     = "raw"                          # hardware events pass untranslated

[group.games]
title    = "Games"
priority = 100
mode     = "off"                          # the engine unhooks while a member is in front; no built-in members

# ---- terminals ----
[app.windows-terminal]
name   = "Windows Terminal"
groups = ["terminals", "literal-control"]
[app.windows-terminal.match]
windows = { exe = ["WindowsTerminal.exe"] }

[app.terminal-app]
name   = "Terminal (macOS)"
groups = ["terminals", "literal-control"]
[app.terminal-app.match]
macos = { bundle_id = ["com.apple.Terminal"] }

[app.iterm2]
name   = "iTerm2"
groups = ["terminals", "literal-control"]
[app.iterm2.match]
macos = { bundle_id = ["com.googlecode.iterm2"] }

[app.conhost]
name   = "Console window (cmd, PowerShell or WSL without Windows Terminal)"
groups = ["terminals", "literal-control"]
[app.conhost.match]
windows = { class = ["ConsoleWindowClass"] }   # by class: the window reports the shell's exe, not conhost.exe

[app.mintty]
name   = "mintty (Git Bash, MSYS2, Cygwin)"
groups = ["terminals", "literal-control"]
[app.mintty.match]
windows = { exe = ["mintty.exe"] }

[app.putty]
name   = "PuTTY"
groups = ["terminals", "literal-control"]
[app.putty.match]
windows = { exe = ["putty.exe"] }

[app.kitty-putty]
name   = "KiTTY (a PuTTY fork)"
groups = ["terminals", "literal-control"]
[app.kitty-putty.match]
windows = { exe = ["kitty.exe"] }

[app.wezterm]
name   = "WezTerm"
groups = ["terminals", "ctrl-shift-c-terminals", "literal-control"]
[app.wezterm.match]
windows = { exe = ["wezterm-gui.exe"] }

[app.alacritty]
name   = "Alacritty"
groups = ["terminals", "ctrl-shift-c-terminals", "literal-control"]
[app.alacritty.match]
windows = { exe = ["alacritty.exe"] }

[app.tabby]
name   = "Tabby"
groups = ["terminals", "ctrl-shift-c-terminals", "literal-control"]
[app.tabby.match]
windows = { exe = ["Tabby.exe"] }

[app.hyper]
name   = "Hyper"
groups = ["terminals", "ctrl-shift-c-terminals", "literal-control"]
[app.hyper.match]
windows = { exe = ["Hyper.exe"] }

[app.warp]
name   = "Warp"
groups = ["terminals", "ctrl-shift-c-terminals", "literal-control"]
[app.warp.match]
windows = { exe = ["warp.exe"] }

# ---- terminals inside other apps ----
# The rest of the window keeps the app's own rules: `focus_class` picks the part with the terminal. These apps draw
# it with xterm.js, whose hidden text field carries this class name in every one of them.
[app.vscode-terminal]
name   = "Visual Studio Code: terminal"
groups = ["terminals", "app-terminals", "literal-control"]
[app.vscode-terminal.match]
windows = { exe = ["Code.exe", "Code - Insiders.exe", "VSCodium.exe", "Windsurf.exe"], focus_class = ["xterm-helper-textarea"] }

[app.cursor-terminal]
name   = "Cursor: terminal"
groups = ["terminals", "app-terminals", "literal-control"]
[app.cursor-terminal.match]
windows = { exe = ["Cursor.exe"], focus_class = ["xterm-helper-textarea"] }

[app.orca-terminal]
name   = "Orca: terminal"
groups = ["terminals", "app-terminals", "ctrl-shift-c-terminals", "literal-control"]
[app.orca-terminal.match]
windows = { exe = ["Orca.exe"], focus_class = ["xterm-helper-textarea"] }

[app.claude-terminal]
name   = "Claude: terminal"
groups = ["terminals", "app-terminals", "literal-control"]
[app.claude-terminal.match]
windows = { exe = ["Claude.exe"], focus_class = ["xterm-helper-textarea"] }

[app.chatgpt-terminal]
name   = "ChatGPT: terminal"
groups = ["terminals", "app-terminals", "literal-control"]
[app.chatgpt-terminal.match]
windows = { exe = ["ChatGPT.exe", "Codex.exe"], focus_class = ["xterm-helper-textarea"] }

# ---- Emacs and the Vim GUIs ----
# They read Control themselves on the Mac too (Emacs.app, MacVim), so the Emacs-style C rows must not reach them.
[app.emacs]
name   = "GNU Emacs"
groups = ["literal-control"]
[app.emacs.match]
windows = { exe = ["emacs.exe", "runemacs.exe"] }

[app.gvim]
name   = "gVim"
groups = ["literal-control"]
[app.gvim.match]
windows = { exe = ["gvim.exe"] }

[app.nvim-qt]
name   = "Neovim Qt"
groups = ["literal-control"]
[app.nvim-qt.match]
windows = { exe = ["nvim-qt.exe"] }

[app.neovide]
name   = "Neovide"
groups = ["literal-control"]
[app.neovide.match]
windows = { exe = ["neovide.exe"] }

# ---- browsers ----
# Matched by the main window class as well: the browser's Windows dialogs (#32770: Save As, Open, the system Print
# dialog) are not the browser window, so they get the global rows and never W14's typed settings URL and Enter.
[app.chrome]
name   = "Google Chrome"
groups = ["browsers"]
[app.chrome.match]
windows = { exe = ["chrome.exe"], class = ["Chrome_WidgetWin_1"] }   # browser windows and installed web apps
macos   = { bundle_id = ["com.google.Chrome"] }

[app.edge]
name   = "Microsoft Edge"
groups = ["browsers"]
[app.edge.match]
windows = { exe = ["msedge.exe"], class = ["Chrome_WidgetWin_1"] }
macos   = { bundle_id = ["com.microsoft.edgemac"] }

[app.firefox]
name   = "Mozilla Firefox"
groups = ["browsers"]
[app.firefox.match]
windows = { exe = ["firefox.exe"], class = ["MozillaWindowClass"] }
macos   = { bundle_id = ["org.mozilla.firefox"] }

[app.brave]
name   = "Brave"
groups = ["browsers"]
[app.brave.match]
windows = { exe = ["brave.exe"], class = ["Chrome_WidgetWin_1"] }
macos   = { bundle_id = ["com.brave.Browser"] }

[app.safari]
name   = "Safari"
groups = ["browsers"]
[app.safari.match]
macos = { bundle_id = ["com.apple.Safari"] }

# ---- editors ----
[app.vscode]
name   = "Visual Studio Code"
groups = ["editors"]
[app.vscode.match]
windows = { exe = ["Code.exe"] }
macos   = { bundle_id = ["com.microsoft.VSCode"] }

# ---- file managers and shell surfaces ----
[app.explorer]
name   = "File Explorer"
groups = ["file-managers"]
[app.explorer.match]
windows = { exe = ["explorer.exe"], class = ["CabinetWClass"] }

[app.finder]
name   = "Finder"
groups = ["file-managers"]
[app.finder.match]
macos = { bundle_id = ["com.apple.finder"] }

[app.desktop]
name   = "Desktop"
groups = ["shell-surfaces"]
[app.desktop.match]
windows = { exe = ["explorer.exe"], class = ["Progman", "WorkerW"] }

[app.taskbar]
name   = "Taskbar"
groups = ["shell-surfaces"]
[app.taskbar.match]
windows = { class = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] }

# ---- remote desktops and VMs (group mode raw) ----
[app.mstsc]
name   = "Remote Desktop Connection"
groups = ["remote"]
[app.mstsc.match]
windows = { exe = ["mstsc.exe"] }

[app.msrdc]
name   = "Remote Desktop client (msrdc; also hosts WSLg windows)"
groups = ["remote"]
[app.msrdc.match]
windows = { exe = ["msrdc.exe"] }

[app.vmconnect]
name   = "Hyper-V Virtual Machine Connection"
groups = ["remote"]
[app.vmconnect.match]
windows = { exe = ["vmconnect.exe"] }

[app.virtualbox]
name   = "VirtualBox VM window"
groups = ["remote"]
[app.virtualbox.match]
windows = { exe = ["VirtualBoxVM.exe"] }  # default Host key = Right Ctrl = Left Cmd under the map (SH6014)

[app.vmware]
name   = "VMware Workstation / Player / Remote Console"
groups = ["remote"]
[app.vmware.match]
windows = { exe = ["vmware.exe", "vmplayer.exe", "vmrc.exe"] }

[app.parsec]
name   = "Parsec"
groups = ["remote"]
[app.parsec.match]
windows = { exe = ["parsecd.exe"] }

[app.anydesk]
name   = "AnyDesk"
groups = ["remote"]
[app.anydesk.match]
windows = { exe = ["AnyDesk.exe"] }

[app.rustdesk]
name   = "RustDesk"
groups = ["remote"]
[app.rustdesk.match]
windows = { exe = ["rustdesk.exe"] }

[app.moonlight]
name   = "Moonlight"
groups = ["remote"]
[app.moonlight.match]
windows = { exe = ["Moonlight.exe"] }
```

### 18.3 Held sessions (`data/catalog/sessions.toml`)

D01–D03 use `alt_tab`; E10, E10b and E12 use `win_space`. In a binding, a `tap:` trigger that runs a session does one full cycle (hold, tap `start`, release), so `"tap:ropt" = "input.switch_language"` is one Win+Space.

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

## 19. M1 profile: `data/profiles/mac.toml`

The complete built-in binding file for M1: 157 entries with 156 row ids. Of those, 107 are global (KY02, KY05, B18, C07, C08, C09 and C11 ship with `enabled = false`), 1 is for terminals (the ⌃C protect row, which has no id), 16 are for the group `literal-control` (the T24 passthrough rows), 10 are for browsers, 11 for File Explorer, 5 for the desktop and taskbar, and 7 for VS Code. The 16 C rows carry the tag `emacs`. B16–B18 and C14a–f carry a `note` instead of `source` (P1). What each action sends on Windows is in the tables above and in the catalog (§18.1 for the scoped part). The starter (§20) adds 4 rows in the user's layer.

```toml
# kind: builtin
# data/profiles/mac.toml -- the built-in "mac" shortcut profile.
# Layer = builtin (tier 0; `protect = true` rows rank in tier 2). SAME schema as the user's samehands.toml:
# copy any row into samehands.toml to change it, set it to "unbind"/"block", or switch it off by id with
# [rows] disable = ["<id>"]. `samehands data dump <dir>` writes this file out. Every row's `source` names where
# the Mac meaning of the chord is documented; how each action runs on Windows lives in data/catalog/actions/.
version = 1

[profile]
id         = "mac"
title      = "macOS shortcut conventions"
convention = "mac"                        # triggers use Mac notation: cmd, opt, ctrl, shift, fn, win

[profile.unbound]                         # chords no row claims (compiled into per-context fallback tables)
cmd       = "translate"                   # Windows: Cmd arrives as Right Ctrl, so Cmd+K passes natively as Ctrl+K
opt       = "translate"                   # Windows: Option arrives as Alt, so Option+K passes as Alt+K
ctrl      = "translate"                   # Windows: Control is native, so Control+K passes as Ctrl+K
fn        = "translate"                   # Fn is invisible on this keyboard without a driver (SH6003)
win       = "passthrough"                 # the real Windows key: Win+K passes natively ("passthrough" | "block")
ambiguous = "block"                       # chords holding Control AND Cmd (would hit Win+Ctrl shell shortcuts)

[bind]
# ---- Editing and clipboard ------------------------------------------------------------------------------
"cmd+x"           = { action = "edit.cut", id = "A01", source = ["https://support.apple.com/en-us/102650"] }
"cmd+c"           = { action = "edit.copy", id = "A02", source = ["https://support.apple.com/en-us/102650"] }
"cmd+v"           = { action = "edit.paste", id = "A03", source = ["https://support.apple.com/en-us/102650"] }
"opt+shift+cmd+v" = { action = "edit.paste_plain", id = "A04", source = ["https://support.apple.com/en-us/102650"] }
"cmd+z"           = { action = "edit.undo", id = "A05", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+z"     = { action = "edit.redo", id = "A06", source = ["https://support.apple.com/en-us/102650"] }
"cmd+a"           = { action = "edit.select_all", id = "A07", source = ["https://support.apple.com/en-us/102650"] }
"cmd+f"           = { action = "edit.find", id = "A08", source = ["https://support.apple.com/en-us/102650"] }
"cmd+g"           = { action = "edit.find_next", id = "A09", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+g"     = { action = "edit.find_prev", id = "A10", source = ["https://support.apple.com/en-us/102650"] }
"cmd+s"           = { action = "doc.save", id = "A11", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+s"     = { action = "doc.save_as", id = "A12", source = ["https://support.apple.com/en-us/102650"] }   # Save As (user decision 7)
"cmd+o"           = { action = "doc.open", id = "A13", source = ["https://support.apple.com/en-us/102650"] }
"cmd+n"           = { action = "doc.new", id = "A14", source = ["https://support.apple.com/en-us/102650"] }
"cmd+p"           = { action = "doc.print", id = "A15", source = ["https://support.apple.com/en-us/102650"] }
"cmd+b"           = { action = "format.bold", id = "A17a", source = ["https://support.apple.com/en-us/102650"] }
"cmd+i"           = { action = "format.italic", id = "A17b", source = ["https://support.apple.com/en-us/102650"] }
"cmd+u"           = { action = "format.underline", id = "A17c", source = ["https://support.apple.com/en-us/102650"] }
"cmd+k"           = { action = "format.insert_link", id = "A18", source = ["https://support.apple.com/en-us/102650"] }
"cmd+,"           = { action = "app.settings", id = "A19", source = ["https://support.apple.com/en-us/102650"] }
"cmd+="           = { action = "view.zoom_in", id = "A20a", source = ["https://support.google.com/chrome/answer/157179"] }
"shift+cmd+="     = { action = "view.zoom_in", id = "A20b", source = ["https://support.google.com/chrome/answer/157179"] }
"cmd+-"           = { action = "view.zoom_out", id = "A20c", source = ["https://support.google.com/chrome/answer/157179"] }
"cmd+0"           = { action = "view.zoom_reset", id = "A20d", source = ["https://support.google.com/chrome/answer/157179"] }
"cmd+."           = { action = "edit.cancel", id = "A21", source = ["https://developer.apple.com/design/human-interface-guidelines/keyboards"] }
"cmd+l"           = { action = "nav.address_bar", id = "W12", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac", "https://support.google.com/chrome/answer/157179"] }

# ---- Tabs -------------------------------------------------------------------------------------------------
"cmd+t"           = { action = "tab.new", id = "A16", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+["     = { action = "tab.prev", id = "A29a", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"shift+cmd+]"     = { action = "tab.next", id = "A29b", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+1"           = { action = "tab.select_1", id = "A30a", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+2"           = { action = "tab.select_2", id = "A30b", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+3"           = { action = "tab.select_3", id = "A30c", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+4"           = { action = "tab.select_4", id = "A30d", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+5"           = { action = "tab.select_5", id = "A30e", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+6"           = { action = "tab.select_6", id = "A30f", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+7"           = { action = "tab.select_7", id = "A30g", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+8"           = { action = "tab.select_8", id = "A30h", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+9"           = { action = "tab.select_last", id = "A31", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }

# ---- Text navigation, selection and deletion -------------------------------------------------------------
"cmd+left"        = { action = "text.line_start", id = "B01", source = ["https://support.apple.com/en-us/102650"] }
"cmd+right"       = { action = "text.line_end", id = "B02", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+left"  = { action = "text.select_to_line_start", id = "B03", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+right" = { action = "text.select_to_line_end", id = "B04", source = ["https://support.apple.com/en-us/102650"] }
"cmd+up"          = { action = "text.doc_start", id = "B05", source = ["https://support.apple.com/en-us/102650"] }
"cmd+down"        = { action = "text.doc_end", id = "B06", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+up"    = { action = "text.select_to_doc_start", id = "B07", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+down"  = { action = "text.select_to_doc_end", id = "B08", source = ["https://support.apple.com/en-us/102650"] }
"opt+left"        = { action = "text.word_left", id = "B09", source = ["https://support.apple.com/en-us/102650"] }
"opt+right"       = { action = "text.word_right", id = "B10", source = ["https://support.apple.com/en-us/102650"] }
"opt+shift+left"  = { action = "text.select_word_left", id = "B11a", source = ["https://support.apple.com/en-us/102650"] }
"opt+shift+right" = { action = "text.select_word_right", id = "B11b", source = ["https://support.apple.com/en-us/102650"] }
"opt+up"          = { action = "text.paragraph_start", id = "B12", source = ["https://support.apple.com/guide/pages/keyboard-shortcuts-tanc0ffef022/mac"] }
"opt+down"        = { action = "text.paragraph_end", id = "B13", source = ["https://support.apple.com/guide/pages/keyboard-shortcuts-tanc0ffef022/mac"] }
"opt+shift+up"    = { action = "text.select_to_paragraph_start", id = "B14a", source = ["https://support.apple.com/en-us/102650"] }
"opt+shift+down"  = { action = "text.select_to_paragraph_end", id = "B14b", source = ["https://support.apple.com/en-us/102650"] }
"opt+backspace"   = { action = "text.delete_word_back", id = "B15", source = ["https://support.apple.com/en-us/102650"] }
"cmd+backspace"   = { action = "text.delete_to_line_start", id = "B16", note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
"opt+forwarddelete" = { action = "text.delete_word_forward", id = "B17", note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
# B18 ships off: macOS has no system default for Cmd+Forward Delete (only some editors bind it), and outside a
# text field its Shift+End then Delete would delete the selected files, mail or cells. [rows] enable = ["B18"].
"cmd+forwarddelete" = { action = "text.delete_to_line_end", id = "B18", enabled = false, note = "no macOS system default; some editors bind it" }

# ---- Emacs-style Control keys (Mac text-field conventions) -----------------------------------------------
# Physical Control moves, selects and deletes as in a Mac text field. Every row is tagged "emacs": drop them all
# with [profile] disable_tags = ["emacs"]. Terminals, console windows, Emacs and the Vim GUIs keep a literal Control
# key (group `literal-control`, T24 rows below).
"ctrl+a"       = { action = "text.line_start", id = "C01", tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+e"       = { action = "text.line_end", id = "C02", tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+f"       = { action = "text.char_right", id = "C03", tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+b"       = { action = "text.char_left", id = "C04", tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+n"       = { action = "text.line_down", id = "C05", tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+p"       = { action = "text.line_up", id = "C06", tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+shift+a" = { action = "text.select_to_line_start", id = "C14a", tags = ["emacs"], note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
"ctrl+shift+e" = { action = "text.select_to_line_end", id = "C14b", tags = ["emacs"], note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
"ctrl+shift+f" = { action = "text.select_char_right", id = "C14c", tags = ["emacs"], note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
"ctrl+shift+b" = { action = "text.select_char_left", id = "C14d", tags = ["emacs"], note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
"ctrl+shift+n" = { action = "text.select_line_down", id = "C14e", tags = ["emacs"], note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
"ctrl+shift+p" = { action = "text.select_line_up", id = "C14f", tags = ["emacs"], note = "provenance gap P1: Cocoa text default, no allow-listed page found" }
# Offered, off by default: outside a text field the Delete, Backspace and Shift+End, Delete they send would delete
# the selected files, mail, cells or slides, and C11's Shift+Enter is not a line break everywhere (Excel commits the
# cell, a web form may submit); Same Hands cannot see where the focus is until M3. Switch them on with
# [rows] enable = ["C07", "C08", "C09", "C11"] in samehands.toml (File Explorer and the desktop still swallow Ctrl+D
# and Ctrl+K: X23, X24).
"ctrl+d"       = { action = "text.delete_char_right", id = "C07", enabled = false, tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+h"       = { action = "text.delete_char_left", id = "C08", enabled = false, tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+k"       = { action = "text.kill_to_line_end", id = "C09", enabled = false, tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }
"ctrl+o"       = { action = "text.open_line", id = "C11", enabled = false, tags = ["emacs"], source = ["https://support.apple.com/en-us/102650"] }

# ---- App and window management ---------------------------------------------------------------------------
"cmd+tab"         = { action = "app.switcher", id = "D01", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+tab"   = { action = "app.switcher", id = "D02", source = ["https://developer.apple.com/design/human-interface-guidelines/keyboards"] }   # same session; native Shift reverses
"cmd+`"           = { action = "window.cycle_app_windows", id = "D04", source = ["https://support.apple.com/en-us/102650"] }   # VS Code's terminal stays on Control+` (as on the Mac)
"shift+cmd+`"     = { action = "window.cycle_app_windows_reverse", id = "D05", source = ["https://developer.apple.com/design/human-interface-guidelines/keyboards"] }
"cmd+q"           = { action = "app.quit", id = "D06", source = ["https://support.apple.com/en-us/102650"] }
"opt+cmd+w"       = { action = "window.close_all_of_app", id = "D07", source = ["https://support.apple.com/en-us/102650"] }
"cmd+w"           = { action = "window.close", id = "D08", source = ["https://support.apple.com/en-us/102650"] }
"cmd+m"           = { action = "window.minimize", id = "D09", source = ["https://support.apple.com/en-us/102650"] }
"opt+cmd+m"       = { action = "app.minimize_all_windows", id = "D10", source = ["https://support.apple.com/en-us/102650"] }
"cmd+h"           = { action = "app.hide", id = "D11", source = ["https://support.apple.com/en-us/102650"] }
"opt+cmd+h"       = { action = "app.hide_others", id = "D12", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+cmd+f"      = { action = "window.toggle_fullscreen", id = "D13", source = ["https://support.apple.com/en-us/102650"] }
"opt+cmd+escape"  = { action = "system.force_quit", id = "D14", source = ["https://support.apple.com/en-us/102650"] }

# ---- System ----------------------------------------------------------------------------------------------
"ctrl+cmd+q"      = { action = "system.lock_screen", id = "E01", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+up"         = { action = "desktop.mission_control", id = "E04", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+down"       = { action = "desktop.app_expose", id = "E05", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+left"       = { action = "desktop.space_left", id = "E06", source = ["https://support.apple.com/guide/mac-help/mh14112/mac"] }
"ctrl+right"      = { action = "desktop.space_right", id = "E07", source = ["https://support.apple.com/guide/mac-help/mh14112/mac"] }
"cmd+f3"          = { action = "desktop.show_desktop", id = "E09", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+space"      = { action = "input.switch_language_previous", id = "E11", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+opt+space"  = { action = "input.switch_language", id = "E12", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+cmd+space"  = { action = "input.emoji_picker", id = "E15", source = ["https://support.apple.com/en-us/102650"] }
"ctrl+escape"     = { action = "system.start_menu", id = "E17", source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }
# No rows for the other Esc chords: Esc with Cmd or Option held reaches the app as plain Esc and closes what is in
# front (engine rule, design §4.9). Start is on the Windows key and Control+Esc; Force Quit is Option+Cmd+Esc (D14).

# ---- Screenshots (keystrokes in M1) ----------------------------------------------------------------------
"shift+cmd+3"      = { action = "screenshot.screen_to_file", id = "S01", source = ["https://support.apple.com/en-us/102646"] }
"ctrl+shift+cmd+3" = { action = "screenshot.screen_to_clipboard", id = "S02", source = ["https://support.apple.com/en-us/102646"] }
"shift+cmd+4"      = { action = "screenshot.region_to_file", id = "S03", source = ["https://support.apple.com/en-us/102646"] }   # Win+Shift+S
"ctrl+shift+cmd+4" = { action = "screenshot.region_to_clipboard", id = "S04", source = ["https://support.apple.com/en-us/102646"] }
"shift+cmd+5"      = { action = "screenshot.toolbar", id = "S07", source = ["https://support.apple.com/en-us/102646"] }

# ---- Keys --------------------------------------------------------------------------------------------------
"numlock" = { action = "keypad.clear", id = "KY13", source = ["https://learn.microsoft.com/windows/win32/inputdev/about-keyboard-input"] }   # Apple keypad "clear" = HID Num Lock
# Offered, off by default: switch on with [rows] enable = ["KY02", "KY05"] in samehands.toml.
"f13" = { action = "screenshot.region_to_clipboard", id = "KY02", enabled = false, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }
"f16" = { action = "media.mute", id = "KY05", enabled = false, source = ["https://learn.microsoft.com/windows/win32/inputdev/virtual-key-codes"] }

# ---- Decision 3: Cmd+Space, encoded once for both OSes ----------------------------------------------------
[bind."cmd+space"]
action = "launcher.open"                  # macOS: Spotlight (lowers to Identity there)
id     = "E10"
source = ["https://support.apple.com/en-us/102650"]
[bind."cmd+space".on.windows]
action = "input.switch_language"          # Windows: held Win+Space session (session win_space)

[bind."shift+cmd+space"]
action = "input.switch_language"          # the same session started with Shift held = backward
only   = ["windows"]                      # macOS keeps its own meaning for this chord
id     = "E10b"
source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"]

# ---- Terminals (every member of group `terminals`, including apps the user adds) --------------------------
[group.terminals.unbound]
cmd = "block"                             # F1t: unlisted Cmd chords are swallowed, never sent as control characters

[group.terminals.bind."ctrl+c"]
action  = "passthrough"                   # physical Control+C stays SIGINT
protect = true                            # a user's GLOBAL ctrl+c binding does not apply here (SH4005 if overridden)
source  = ["https://learn.microsoft.com/windows/terminal/customize-settings/actions"]

# ---- Terminals inside other apps (VS Code, Cursor, Orca, Claude, ChatGPT) --------------------------------------
# Cmd alone does nothing there either, except for the keys the app acts on itself before its terminal sees them.
# With Shift or Option as well such a terminal types nothing, so those chords are all the app's, but for four.
[group.app-terminals.unbound]
"shift+cmd"     = "translate"
"opt+cmd"       = "translate"
"opt+shift+cmd" = "translate"

[group.app-terminals.bind]
"shift+cmd+2"         = { action = "block", id = "T25a" }   # would type Ctrl+@
"shift+cmd+6"         = { action = "block", id = "T25b" }   # Ctrl+^
"shift+cmd+-"         = { action = "block", id = "T25c" }   # Ctrl+_
"shift+cmd+backspace" = { action = "block", id = "T25d" }   # Ctrl+H

# Its commands that "skip the shell": find, panel, Cmd+K chords, Quick Open, editor groups.
[app.vscode-terminal.bind]
"cmd+f"       = { action = "passthrough", id = "T26a", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+j"       = { action = "passthrough", id = "T26b", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+k"       = { action = "passthrough", id = "T26c", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+p"       = { action = "passthrough", id = "T26d", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+1"       = { action = "passthrough", id = "T26e", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+2"       = { action = "passthrough", id = "T26f", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+3"       = { action = "passthrough", id = "T26g", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+4"       = { action = "passthrough", id = "T26h", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+5"       = { action = "passthrough", id = "T26i", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+6"       = { action = "passthrough", id = "T26j", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+7"       = { action = "passthrough", id = "T26k", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+8"       = { action = "passthrough", id = "T26l", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }
"cmd+9"       = { action = "passthrough", id = "T26m", source = ["https://code.visualstudio.com/docs/terminal/advanced"] }

# The same and its own: chat (Cmd+L), new agent (Cmd+N).
[app.cursor-terminal.bind]
"cmd+f"       = { action = "passthrough", id = "T27a", note = "tried in Cursor 3.27" }
"cmd+j"       = { action = "passthrough", id = "T27b", note = "tried in Cursor 3.27" }
"cmd+k"       = { action = "passthrough", id = "T27c", note = "tried in Cursor 3.27" }
"cmd+l"       = { action = "passthrough", id = "T27d", note = "tried in Cursor 3.27" }
"cmd+n"       = { action = "passthrough", id = "T27e", note = "tried in Cursor 3.27" }
"cmd+p"       = { action = "passthrough", id = "T27f", note = "tried in Cursor 3.27" }
"cmd+1"       = { action = "passthrough", id = "T27g", note = "tried in Cursor 3.27" }
"cmd+2"       = { action = "passthrough", id = "T27h", note = "tried in Cursor 3.27" }
"cmd+3"       = { action = "passthrough", id = "T27i", note = "tried in Cursor 3.27" }
"cmd+4"       = { action = "passthrough", id = "T27j", note = "tried in Cursor 3.27" }
"cmd+5"       = { action = "passthrough", id = "T27k", note = "tried in Cursor 3.27" }
"cmd+6"       = { action = "passthrough", id = "T27l", note = "tried in Cursor 3.27" }
"cmd+7"       = { action = "passthrough", id = "T27m", note = "tried in Cursor 3.27" }
"cmd+8"       = { action = "passthrough", id = "T27n", note = "tried in Cursor 3.27" }
"cmd+9"       = { action = "passthrough", id = "T27o", note = "tried in Cursor 3.27" }

# Its shortcuts that go before the terminal's. Cmd+B is one as well, but not for those who gave Ctrl+B to tmux.
[app.orca-terminal.bind]
"cmd+e"       = { action = "passthrough", id = "T28a", note = "default shortcuts of Orca 1.4" }
"cmd+f"       = { action = "passthrough", id = "T28b", note = "default shortcuts of Orca 1.4" }
"cmd+k"       = { action = "passthrough", id = "T28c", note = "default shortcuts of Orca 1.4" }
"cmd+l"       = { action = "passthrough", id = "T28d", note = "default shortcuts of Orca 1.4" }
"cmd+n"       = { action = "passthrough", id = "T28e", note = "default shortcuts of Orca 1.4" }
"cmd+p"       = { action = "passthrough", id = "T28f", note = "default shortcuts of Orca 1.4" }
"cmd+t"       = { action = "passthrough", id = "T28g", note = "default shortcuts of Orca 1.4" }
"cmd+w"       = { action = "passthrough", id = "T28h", note = "default shortcuts of Orca 1.4" }
"cmd+["       = { action = "passthrough", id = "T28i", note = "default shortcuts of Orca 1.4" }
"cmd+]"       = { action = "passthrough", id = "T28j", note = "default shortcuts of Orca 1.4" }
"shift+cmd+[" = { action = "passthrough", id = "T28k", note = "default shortcuts of Orca 1.4" }
"shift+cmd+]" = { action = "passthrough", id = "T28l", note = "default shortcuts of Orca 1.4" }
"cmd+1"       = { action = "passthrough", id = "T28m", note = "default shortcuts of Orca 1.4" }
"cmd+2"       = { action = "passthrough", id = "T28n", note = "default shortcuts of Orca 1.4" }
"cmd+3"       = { action = "passthrough", id = "T28o", note = "default shortcuts of Orca 1.4" }
"cmd+4"       = { action = "passthrough", id = "T28p", note = "default shortcuts of Orca 1.4" }
"cmd+5"       = { action = "passthrough", id = "T28q", note = "default shortcuts of Orca 1.4" }
"cmd+6"       = { action = "passthrough", id = "T28r", note = "default shortcuts of Orca 1.4" }
"cmd+7"       = { action = "passthrough", id = "T28s", note = "default shortcuts of Orca 1.4" }
"cmd+8"       = { action = "passthrough", id = "T28t", note = "default shortcuts of Orca 1.4" }
"cmd+9"       = { action = "passthrough", id = "T28u", note = "default shortcuts of Orca 1.4" }

# ---- Literal Control (every member of group `literal-control`, including apps the user adds) -------------------
# Members: every terminal (those inside other apps too), Emacs, gVim, Neovim Qt and Neovide. Control stays a literal
# Control key there, as in the Mac's Terminal, Emacs and MacVim: the shell or the program gets Ctrl+A, Ctrl+K ...
# unchanged, so none of the Emacs rows above (C01-C14f, on or off) applies. A terminal you add to `terminals` keeps a
# literal Control once you add it to `literal-control` too.
[group.literal-control.bind]
"ctrl+a"       = { action = "passthrough", id = "T24a", protect = true }
"ctrl+e"       = { action = "passthrough", id = "T24b", protect = true }
"ctrl+f"       = { action = "passthrough", id = "T24c", protect = true }
"ctrl+b"       = { action = "passthrough", id = "T24d", protect = true }
"ctrl+n"       = { action = "passthrough", id = "T24e", protect = true }
"ctrl+p"       = { action = "passthrough", id = "T24f", protect = true }
"ctrl+h"       = { action = "passthrough", id = "T24g", protect = true }
"ctrl+d"       = { action = "passthrough", id = "T24h", protect = true }
"ctrl+k"       = { action = "passthrough", id = "T24i", protect = true }
"ctrl+o"       = { action = "passthrough", id = "T24j", protect = true }
"ctrl+shift+a" = { action = "passthrough", id = "T24k", protect = true }
"ctrl+shift+e" = { action = "passthrough", id = "T24l", protect = true }
"ctrl+shift+f" = { action = "passthrough", id = "T24m", protect = true }
"ctrl+shift+b" = { action = "passthrough", id = "T24n", protect = true }
"ctrl+shift+n" = { action = "passthrough", id = "T24o", protect = true }
"ctrl+shift+p" = { action = "passthrough", id = "T24p", protect = true }

# ---- Browsers ------------------------------------------------------------------------------------------------
[group.browsers.bind]
"cmd+["               = { action = "nav.back", id = "W01a", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"cmd+]"               = { action = "nav.forward", id = "W01b", source = ["https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac"] }
"opt+cmd+left"        = { action = "tab.prev", id = "W03a", source = ["https://support.google.com/chrome/answer/157179"] }   # the user's snap overlay (U05a) outranks it
"opt+cmd+right"       = { action = "tab.next", id = "W03b", source = ["https://support.google.com/chrome/answer/157179"] }
"cmd+y"               = { action = "browser.history", id = "W04", source = ["https://support.google.com/chrome/answer/157179"] }
"shift+cmd+j"         = { action = "browser.downloads", id = "W06", source = ["https://support.google.com/chrome/answer/157179"] }
"opt+cmd+i"           = { action = "browser.devtools", id = "W08", source = ["https://support.google.com/chrome/answer/157179"] }
"opt+cmd+j"           = { action = "browser.devtools_console", id = "W09", source = ["https://support.google.com/chrome/answer/157179"] }
"opt+cmd+u"           = { action = "browser.view_source", id = "W10", source = ["https://support.google.com/chrome/answer/157179"] }
"shift+cmd+backspace" = { action = "browser.clear_data", id = "W15", source = ["https://support.google.com/chrome/answer/157179"] }
"shift+cmd+h"         = { action = "browser.home_page", id = "W05", source = ["https://support.google.com/chrome/answer/157179"] }
"opt+cmd+b"           = { action = "browser.bookmarks_manager", id = "W07", source = ["https://support.google.com/chrome/answer/157179"] }
"opt+cmd+c"           = { action = "browser.inspect", id = "W11", note = "Chrome's, Edge's and Firefox's Mac chord for picking an element" }
"opt+cmd+f"           = { action = "browser.search_web", id = "W13", source = ["https://support.google.com/chrome/answer/157179"] }

[app.firefox.bind]
"shift+cmd+h"         = { action = "browser.history", id = "W05f", source = ["https://support.mozilla.org/en-US/kb/keyboard-shortcuts-perform-firefox-tasks-quickly"] }   # the home page is Option+Home there

# ---- File Explorer --------------------------------------------------------------------------------------------
[group.file-managers.bind]
"cmd+up"        = { action = "nav.parent_folder", id = "X01", source = ["https://support.apple.com/en-us/102650"] }
"cmd+down"      = { action = "file.open_selected", id = "X02", source = ["https://support.apple.com/en-us/102650"] }   # Enter
"cmd+["         = { action = "nav.back", id = "X04a", source = ["https://support.apple.com/en-us/102650"] }
"cmd+]"         = { action = "nav.forward", id = "X04b", source = ["https://support.apple.com/en-us/102650"] }
"shift+cmd+g"   = { action = "nav.go_to_folder", id = "X14", source = ["https://support.apple.com/en-us/102650"] }   # Alt+D: type or paste a path
"cmd+backspace" = { action = "file.move_to_trash", id = "X05", source = ["https://support.apple.com/en-us/102650"] }
"cmd+d"         = { action = "block", id = "X08", protect = true, source = ["https://support.apple.com/en-us/102650", "https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # Ctrl+D would delete
"cmd+i"         = { action = "file.get_info", id = "X09", source = ["https://support.apple.com/en-us/102650"] }   # Alt+Enter: Properties
"cmd+q"         = { action = "block", id = "X19", protect = true, source = ["https://support.apple.com/en-us/102650"] }   # Finder has no Quit
"ctrl+d"        = { action = "block", id = "X23", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # physical Control+D would delete; in Finder it does nothing
"ctrl+k"        = { action = "block", id = "X24", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # C09 (opt-in) would select to the end and delete
"cmd+forwarddelete" = { action = "block", id = "X05b", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # B18 (opt-in) would select to the end and delete; Finder ignores it

# ---- Desktop and taskbar ----------------------------------------------------------------------------------------
[group.shell-surfaces.bind]
"cmd+q"  = { action = "block", id = "D06s", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # Alt+F4 here opens Shut Down
"cmd+d"  = { action = "block", id = "X08s", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # Ctrl+D deletes desktop items
"ctrl+d" = { action = "block", id = "X23s", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # physical Control+D too
"ctrl+k" = { action = "block", id = "X24s", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # C09 (opt-in): Shift+End, Delete
"cmd+forwarddelete" = { action = "block", id = "X05bs", protect = true, source = ["https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec"] }   # B18 (opt-in): Shift+End, Delete

# ---- VS Code ------------------------------------------------------------------------------------------------------
[app.vscode.bind]
"opt+up"         = { action = "vscode:editor.action.moveLinesUpAction", id = "V01a", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"opt+down"       = { action = "vscode:editor.action.moveLinesDownAction", id = "V01b", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"opt+shift+up"   = { action = "vscode:editor.action.copyLinesUpAction", id = "V02a", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"opt+shift+down" = { action = "vscode:editor.action.copyLinesDownAction", id = "V02b", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"opt+cmd+f"      = { action = "vscode:editor.action.startFindReplaceAction", id = "V04", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"cmd+["          = { action = "vscode:editor.action.outdentLines", id = "V08a", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"cmd+]"          = { action = "vscode:editor.action.indentLines", id = "V08b", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"ctrl+-"         = { action = "nav.back", id = "V05a", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }   # native Ctrl+- would zoom out
"ctrl+shift+-"   = { action = "nav.forward", id = "V05b", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"opt+cmd+["      = { action = "vscode:editor.fold", id = "V07a", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
"opt+cmd+]"      = { action = "vscode:editor.unfold", id = "V07b", source = ["https://code.visualstudio.com/docs/reference/default-keybindings"] }
```

## 20. Starter `samehands.toml`

`samehands setup` writes this to `%APPDATA%\samehands\samehands.toml` if no file exists there; the settings app does so with the first change.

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

Every TOML block on this page was extracted and parsed with Python 3.13 `tomllib` on 2026-10-11, and again on 2026-11-07, when the §19 and §20 blocks were also diffed against `data/profiles/mac.toml` and the starter file and every block was loaded through `cargo xtask docs-toml`. The binding tables were also checked for canonical chord order, for unique row ids, for the absence of bare `delete` in Mac chords (SH3006), and for action ids that exist in the M1 registry.
