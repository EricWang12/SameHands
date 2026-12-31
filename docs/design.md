# Same Hands: architecture and design

> **Status:** describes 0.1. The *reference PC* in the text is the one it was developed on: Windows 11 Pro, an Apple Magic Keyboard with Numeric Keypad over USB, en-US and Microsoft Pinyin. What does not work yet is listed in the [guide](guide.md#known-limits).
> **This document owns:** goals, the product model, the overall architecture, the Windows engine (hook, normalizer, injector, echo barrier, core state machine, sessions, masking, below-hook map, watchdog), the process model and file locations, the action backend, the app shell (tray, CLI, install, setup and doctor checks), safety and privacy, open-source readiness, the decision log and risks.
> **It does not repeat:** the configuration schema and compile pipeline ([config-spec.md](config-spec.md)) or the default shortcut rows and app tables ([profiles/mac-on-windows.md](profiles/mac-on-windows.md)).
> **Identifiers:** decisions `D1`–`D39` and user decisions `UD1`–`UD9` (§10), hardware experiments `K1`–`K28`, milestones `M0`–`M5` (M1 = 0.1; later ones are plans), diagnostics `SH<4 digits>`, invariants `QA-I<n>`, default-profile row ids (`A02`, `E10`, `T01g` …). Every document uses the same ones.

| Document | Read it for |
|---|---|
| **design.md** (this file) | how Same Hands works and why |
| [config-spec.md](config-spec.md) | the one TOML schema, chord grammar, precedence, compile pipeline, catalog and app-registry formats, diagnostics, the M2 translator |
| [profiles/mac-on-windows.md](profiles/mac-on-windows.md) | every default binding of the Mac shortcut profile on a Windows host, per app and group |

## Contents

1. [Goals and non-goals](#1-goals-and-non-goals)
2. [Product model](#2-product-model)
3. [Architecture](#3-architecture)
4. [Windows engine](#4-windows-engine)
5. [Process model and file locations](#5-process-model-and-file-locations)
6. [Action backend](#6-action-backend)
7. [App shell](#7-app-shell)
8. [Safety and privacy](#8-safety-and-privacy)
9. [Open-source readiness](#9-open-source-readiness)
10. [Decision log](#10-decision-log)
11. [Risks](#11-risks)
12. [Glossary](#12-glossary)

---

## 1. Goals and non-goals

**The aim:** your shortcuts, whichever you are used to, on every operating system. 0.1 runs on Windows 11, which is what this document describes. The product model, the core and the settings know no operating system, so the others use them as they are: [One app, three systems](platforms.md) describes the version for Ubuntu and the template for the Mac.

### 1.1 Goals

| # | Goal | How we know |
|---|---|---|
| G1 | **No gap.** With an Apple keyboard on Windows 11, Mac shortcuts behave as on a Mac: editing, text navigation, ⌘Tab, ⌘Space (switch input language, UD3), screenshots, per-app conventions (terminals, browsers, VS Code, Explorer). | M1 row set; 14 consecutive days of daily use with PowerToys Keyboard Manager off |
| G2 | **A real Windows key stays available** (UD5). By default Right Cmd *is* the Windows key: Start, Win+E, Win+L … all native. Which key (if any) plays that role is a setting. | D4; Cmd+L/Win+L table in §4.7 |
| G3 | **Full user control** (UD6). Every shipped behaviour is a *default* written in the same schema the user edits; the user can rebind, unbind, scope, disable or add anything. Only safety guardrails are fixed. | D13; §2.4 |
| G4 | **Define once, works on both OSes** (UD4). Bindings are stored as written (logical-role triggers, semantic actions); nothing written in M1 needs migrating when the M2 translator and the M5 macOS backend arrive. | D16, D38 |
| G5 | **Never strand the keyboard.** No stuck modifiers, a panic chord that always works, recovery when the engine crashes or wedges. | M1 exit criteria 1 and 4 (K4 kill drill 20/20) |
| G6 | **Imperceptible latency.** | hook callback p99 ≤ 50 µs; added latency p99 < 1 ms (K2) |
| G7 | **Private by construction.** | no typed text in logs or traces; no networking code in the daemon |
| G8 | **Open-source ready** (UD2): `MIT OR Apache-2.0`, clean-room data, no GPL dependencies. | cargo-deny, `xtask provenance`, `xtask graph` |

### 1.2 Non-goals

- **Wrapping an existing engine** (keymapper, kanata, Kinto, Toshy). The research recommended wrapping keymapper; the user chose an own engine in Rust (D1).
- **Kernel or filter drivers.** Consequences accepted: Fn and the Apple media keys stay invisible on Windows without a vendor driver (K28 is exploratory, nothing is promised), and on Windows there are no rules per keyboard: the hook has to answer before Windows says which keyboard a key came from. Raw Input names it about a millisecond later, and never for a key that a hook took, so holding the key back until then does not help either.
- **Translating on the secure desktop** (UAC prompt, Ctrl+Alt+Del screen, lock and login screens). No hook runs there; the below-hook map makes Left Cmd act as Ctrl there, nothing more.
- **A GUI in M1.** M1 is TOML + CLI + tray; the settings app arrives in M2.
- **A macOS runtime before M5.** An Apple keyboard on a Mac is already Mac-style; M1 only stores macOS data (`impl.macos`, `match.macos`, `on.macos`) so nothing migrates later.
- **Launching programs, URLs or commands in M1** (M2, with a per-machine trust store).
- **Multi-chord sequences and tap-hold as triggers in M1.** A v1 trigger is one non-modifier key plus modifiers, or a lone modifier tap (`tap:<role>`).
- **Own window manager or screenshot tool in M1.** Snap uses native Win+arrows; screenshots use Snipping Tool's keystrokes (D30).
- **One keyboard driving two machines** (network KVM). Out of scope; see the research report.

---

## 2. Product model

### 2.1 Three axes

| Axis | Values | Chosen by | M1 value |
|---|---|---|---|
| **Keyboard profile**: which physical key plays which logical role | `apple` (Cmd, Option, Control, Shift, Fn), `pc` (Win, Alt, Ctrl), later Apple ISO/JIS variants | `profile.keyboard` in the shared config (a machine overlay may override) | `apple`, `pc` (ANSI) |
| **Shortcut profile**: which conventions logical chords follow | `mac`, `windows` | `profile.shortcuts` in the shared config | `mac`, `windows` |
| **Host OS** | Windows, macOS, Linux | detected at runtime | Windows 11 |

| Keyboard × shortcuts | On a Windows host | On a macOS host |
|---|---|---|
| Mac keyboard + Mac shortcuts | **M1 (MVP)** | M5 (native; Same Hands applies the user's customizations) |
| PC keyboard + Mac shortcuts | **M1**: the user chooses between the Mac layout (Left Alt is Cmd, Left Win is Option) and the keyboard's own (Left Win is Cmd, Left Alt is Option). The right side stays | M5 (Windows keyboard on the Mac, via hidutil) |
| Mac keyboard + Windows shortcuts | **M1**: the same choice. Windows layout: Option and Cmd change places, so Ctrl, Win and Alt are where a Windows keyboard has them. The keyboard's own (Cmd is Win, Option is Alt) needs nothing | not scheduled |
| PC keyboard + Windows shortcuts | **M1**: nothing to do | not scheduled |

On a host whose own shortcuts the user is used to, the below-hook map is the whole answer: stages 3 to 5 translate nothing, and the user's own rows wait in their files. Rows written in Windows' notation (`convention = "win"`) arrive in M3.

### 2.2 The pipeline

```mermaid
flowchart LR
  P["Physical key<br/>HID usage, scan code"] --> BH["1. Below-hook map<br/>Scancode Map, generated<br/>from the keyboard profile"]
  BH --> N["2. Normalizer<br/>premap: what Windows saw<br/>back to the physical key"]
  N --> KP["3. Keyboard profile<br/>physical key to logical role<br/>(live roles, role policies)"]
  KP --> SP["4. Shortcut profile + app context<br/>logical chord to binding<br/>(flattened per context)"]
  SP --> HB["5. Host backend<br/>emit_chord, held session,<br/>or ActionSink call"]
  HB --> OS["Windows sees native<br/>keystrokes or API effects"]
  CFG["Config files<br/>built-in data + user layers"] -.->|"compile per host<br/>(samehands-config)"| SP
```

| Stage | What happens | Runs in | When |
|---|---|---|---|
| 1 Below-hook map | `HKLM\…\Keyboard Layout\Scancode Map`, generated from roles + `windows_key` + remaps: by default Left Cmd (E0 5B) arrives as Right Ctrl (E0 1D); Right Cmd stays RWin (§4.7) | Windows' scan code mapper, before any hook | applied at boot (Restart) |
| 2 Normalizer | marker check, phantom filter, `os_key` from the scan, impossible-scan check, premap back to the physical key | T1 hook thread, `samehands_core::normalize` | every event |
| 3 Keyboard profile | physical key → role (Cmd, Option, Control, Shift, Fn, Win) with a per-role policy (Native or Lazy) | T1, `Engine` | every event |
| 4 Shortcut profile + context | dense lookup `rows[key][held RoleSet]` in the foreground context's table; precedence, per-app rules and the per-host implementation are already resolved | T1 lookup; tables built by `samehands-config` on T5 | lookup per key-down; compile per config change |
| 5 Host backend | keystrokes through `emit_chord` (exact modifiers), held sessions, or a `Call` for API work on T3 | T1 → T2 injector; T3 action thread | per chord |

**Compile time vs runtime (D8).** Everything that needs knowledge (which action a chord means in this app, how that action is realized on this OS, which unbound-chord policy applies) is resolved at compile time into one `CompiledKeymap`. The hook thread does O(1) table lookups and never plans, allocates, locks or calls the OS beyond `CallNextHookEx`. API work leaves the hook thread as a `Call`. The compile pipeline is specified in [config-spec.md](config-spec.md).

### 2.3 Example chords through the pipeline (default map, the reference PC)

| Physical chord | Hook sees | Role / context | Binding (lowered) | Windows sees |
|---|---|---|---|---|
| Left ⌘C in Notepad | Right Ctrl + C | Cmd; global | `edit.copy` → Identity → `Native` | Ctrl+C, the physical events themselves, nothing injected |
| Left ⌘C in Windows Terminal | Right Ctrl + C | Cmd; `terminals` / `windows-terminal` | T01: `Keys [Ctrl+Insert]` | exactly Ctrl+Insert (Right Ctrl suppressed and restored around it); never Ctrl+C (SIGINT) |
| ⌥← anywhere | Left Alt + Left | Option (native); global | `text.word_left` → `Keys [Ctrl+Left]` | Ctrl+Left; Alt is let go for it, masked so that no menu opens |
| ⌥F, unbound | Left Alt + F | Option; global | fallback `Materialize { LALT }` | Alt+F (menu mnemonic) |
| ⌘Space, ⌘Space, release | Right Ctrl + Space … | Cmd; global | E10 → `input.switch_language` → `Held(win_space)` | Right Ctrl up, Win down, Space, Space, Win up: the input-language flyout cycles en-US ↔ Microsoft Pinyin; Shift reverses |
| ⌘Tab, Tab, release | Right Ctrl + Tab … | Cmd; global | `app.switcher` → `Held(alt_tab)` | Right Ctrl up first (no Ctrl+Alt+Tab), Alt down, Tab, Tab, Alt up |
| ⌃⌘Q | Left Ctrl + Right Ctrl + Q | Control + Cmd | `system.lock_screen` → `Action { Lock, release_all }` | `LockWorkStation()` after every key is up |
| Right ⌘ tap | RWin down/up | Win (passthrough) | none (`tap:win` unbound) | Start opens, natively |
| Right ⌘ + L | RWin + L | Win | — | Windows locks the PC before any hook runs (correct for a Windows key) |

### 2.4 The customization model (UD4, UD6)

**Principle: nothing is hard-coded.** Every shipped behaviour is a default expressed in the same TOML schema the user edits, embedded in the binary and printable with `samehands data dump <dir>`. A user file only states differences. One schema serves built-in data and user files alike (D9); the schema itself lives in [config-spec.md](config-spec.md).

| Behaviour | Default lives in | The user changes it with |
|---|---|---|
| Keyboard roles | `data/keyboards/apple.toml` `[keyboard.apple.roles.mac]` | `[keyboard.apple.roles.mac]` (merged per key; `"none"` removes a role) |
| Which key is the Windows key | `[keyboard.apple] windows_key = "MetaRight"` | one key, several (`["MetaRight", "CapsLock"]`), or `"none"` |
| Below-hook map entries | generated (§4.7), never hand-written | roles, `windows_key`, `[keyboard.apple.remap]` (swaps, `"none"`), `[keyboard.apple.policy] cmd_scan`; `below_hook = "off"` (M1: engine `Inactive(BelowHookOff)`; M3: hook-only path) |
| Every binding | `data/profiles/mac.toml` | rebind, `"unbind"`, `"block"`, `"passthrough"`, scope (global/group/app), `only`, `on.<os>`, `enabled = false`, `[rows] enable/disable` by row id |
| Lone modifier taps | `[engine.windows] option_tap = "none"`; Windows-key tap = Start | `"tap:<role>"` bindings (`"tap:ropt"`, `"tap:win" = "block"`) |
| Chords nothing binds | `[profile.unbound]` slot policies | `translate`, `passthrough`, `block`, `{ materialize = "windows:<mods>" }`, per slot, globally or per group/app |
| Per-app groups and process lists | `data/catalog/apps/core.toml` | `[group.<id>] add/exclude`, `[group.<id>.match]`, `[app.<id>.match]` |
| Terminal swallow rule and terminal-safe impls | `[group.terminals.unbound] cmd = "block"`; `group:terminals` scoped impls | slot policy, single-chord `passthrough`, scoped impls of your own |
| Explorer/desktop safety swallows | `protect = true` rows (⌘D, ⌘Q) | override at group or app scope (SH4005 says what protection is lost) |
| Game and remote lists | `[group.games]` (mode `off`), `[group.remote]` (mode `raw`) | `add`, `exclude`, `match`, `mode` |
| Panic chord | `data/defaults.toml` `[safety]` | `[safety] panic_chords` (1–4 keys; removal only with a warned opt-out) |
| Masking (all six cases) | `[engine.windows]` | `mask_vk`, `mask_engine_releases`, `mask_bare_modifier_release` |
| Held sessions (⌘Tab, ⌘Space) | `data/catalog/sessions.toml` | any `[session.<name>]` field; keys merge per key (`"remove"` deletes one); sessions of your own |
| How an action runs on each OS | catalog `impl.<os>` and scoped impls | `[action."<id>".impl.<os>]`, `[[action."<id>".scoped]]`, field overrides |
| New actions | — | `[action."user.<name>"]` (keystrokes, `seq`, `text`, built-ins, sessions), `[action."<app id>:<command>"]`; launch/open/run from M2 |

**Non-negotiable guardrails (the complete list, D13).** (1) The panic chord can be changed but not removed without `allow_no_panic_chord = true` (warned at every start), and a configured chord must stay reachable (SH9002). (2) The generated map must leave some key producing Shift, keep every panic chord reachable, and never let a Cmd-role key produce Win (SH9006). (3) An invalid `[safety]` value never disables the panic chord: each key is validated on its own. Everything else that could make the keyboard awkward (blocking an essential key in global scope, removing the last Escape, giving Space a modifier role) is refused only until the user acknowledges it with `unsafe_ok = true` on that entry (SH9003/SH9005, then SH9004 at every load).

**Fixed engine invariants** are correctness, not preferences, and none of them limits which shortcuts a user can have: the panic chord is checked first on raw state; hard-release triggers (§4.16); text and scripts never inherit held modifiers (§4.9); the echo barrier keeps key order (§4.12); watchdog and crash recovery; live roles until the Restart and runtime demotion (§4.7); reserved-chord facts from `data/hosts/windows.toml` (Win+L locks before any hook; a wrong fact is a data bug fixed in `data/`).

**Three edit verbs** (CLI and UI from M2, hand-editing in M1): *Stop translating* = `"unbind"` (the chord falls to the unbound policy: Windows gets native Ctrl+key); *Make it do nothing* = `"block"`; *Revert my change* = delete the user entry (the built-in row returns).

**Cross-OS storage rules (D16).** A binding is stored once, as written: the trigger as a logical-role chord tagged with a convention (`mac`/`win`), the output as a semantic action id or an OS-tagged native chord (`send = "windows:…"`). Derived forms are never stored; only explicit per-OS overrides (`on.<os>`) are, and only on the user's consent. Translation never chains. There is no semantic "Primary" modifier anywhere.

```toml
# kind: user
# samehands.toml -- a few of the ways to change shipped behaviour (all in the same schema as the defaults)
version = 1

[keyboard.apple]
windows_key = "MetaRight"            # or "none", "AltRight", ["MetaRight", "CapsLock"]; M1: apply the map + Restart

[bind]
"cmd+h"     = "unbind"               # stop translating: Windows receives native Ctrl+H
"cmd+e"     = "block"                # make it do nothing
"opt+space" = "launcher.open"        # optional launcher chord (Win+S); unbound by default
"tap:ropt"  = "input.switch_language_previous"   # a lone Right Option tap

[group.terminals.bind]
"cmd+r" = "passthrough"              # Ctrl+R reaches the shell (reverse history search)

[session.alt_tab]
max_duration_ms = 15000              # end a forgotten Cmd+Tab session sooner

[safety]
panic_chords = [["ShiftLeft", "ShiftRight", "Escape"]]   # press: reset keyboard; again within 3 s: pause
```

---

## 3. Architecture

### 3.1 Overview

```mermaid
flowchart LR
  subgraph OS["Windows input stack"]
    KB["Apple Magic Keyboard<br/>USB or Bluetooth"] --> CLS["kbdhid + kbdclass"]
    GH["G HUB virtual keyboard"] --> CLS
    CLS --> SCM["Scan code mapper<br/>generated Scancode Map"]
    SCM --> RIT["Raw input thread<br/>hardware input queue"]
    RIT --> CHAIN["Low-level hook chain"]
    CHAIN --> APP["Foreground app"]
  end
  subgraph WK["samehandsd.exe worker process, High IL"]
    T1["T1 hook<br/>panic check, normalizer,<br/>Engine, echo barrier"]
    T2["T2 injector<br/>SendInput, slot ledger"]
    T3["T3 action<br/>ActionSink"]
    T4["T4 context<br/>WinEvents, AppFacts"]
    T5["T5 config<br/>read, compile"]
    T0["T0 main<br/>hidden window, tray,<br/>Raw Input, file watcher"]
    T6["T6 watchdog"]
    T7["T7 logger"]
  end
  TASK["Task Scheduler<br/>logon task, HighestAvailable"] --> SUP["samehandsd.exe supervisor<br/>restart, key-up recovery"]
  SUP -->|"spawn, watch"| WK
  CHAIN -->|"sync callback"| T1
  T1 -->|"SPSC ring of batches"| T2
  T2 -->|"SendInput, tagged"| RIT
  T2 -->|"ActionRequest"| T3
  T3 -->|"InjectScript chunks"| T1
  T4 -->|"ContextCell, FocusChanged"| T1
  T5 -->|"SetConfig bundle"| T1
  T0 -->|"session, power, device events"| T1
  T6 -->|"Ping, Rehook"| T1
  T1 -->|"trace records"| T7
  T2 -.->|"GuardianBlock slots"| SUP
  CFGF[("config root<br/>samehands.toml")] --> T5
  CLI["samehands.exe CLI<br/>Medium IL, offline"] -->|"elevated child:<br/>scancode-map apply"| REG[("HKLM Scancode Map<br/>+ journal")]
  REG -.->|"applied at boot"| SCM
```

### 3.2 Crates (M1)

| Crate | Kind | May depend on | Rules |
|---|---|---|---|
| `samehands-core` | lib, pure | — | `#![forbid(unsafe_code)]`; builds for `wasm32-unknown-unknown`; no allocation in `Engine::on_*` after construction. Key table, roles and chords, `KeyboardProfile`, normalizer, `CompiledKeymap`, `Binding`, sessions, `Call`, engine state machine, `emit_chord`, marker, trace |
| `samehands-config` | lib, pure | core | forbid unsafe; wasm32 build; no file IO (takes `&str` per logical file). Loading, diagnostics, precedence, lowering, fallbacks, keyboard and below-hook compilation, explain |
| `samehands-win` | lib | core, config | the **only** crate with FFI (`windows-sys` 0.61.2, `windows` 0.62.2, `tray-icon` 0.26.1 with `default-features = false`, `notify` 8.2); every `unsafe` block has `// SAFETY:`. Hook, inject, barrier, context, actions, scancode map, coexist, Raw Input, watchdog, supervisor, guardian, namespace, tray, config IO, logging, task, journal |
| `samehands-daemon` | bin `samehandsd.exe` (GUI subsystem; manifest asInvoker, PerMonitorV2, comctl6) | win | no networking crates; no GUI toolkit beyond tray-icon/muda |
| `samehands-cli` | bin `samehands.exe` (console) | win, config | offline in M1 |
| `samehands-testkit` | dev-only | core, config | OS key model, stream DSL, generators, trace format, mock host |
| `xtask` | tool | — | `ci`, `graph`, `docs-toml` |

Built-in data lives in `data/` (keyboards, profiles, action catalog, app registry, sessions, `hosts/{windows,macos}.toml` reserved-chord facts, `defaults.toml`) and is embedded with `include_str!`. Later crates: `samehands-ipc` and `samehands-settings` (M2), `samehands-import` (M2 VS Code, M4 PowerToys), `win-harness` (M3), `samehands-update` (M4+, CLI and settings only, never the daemon), `samehands-mac` (M5).

### 3.3 The compile/runtime boundary

The compiler (T5 in the daemon; identically in `samehands check`/`explain`) receives the config text, the built-in data and `HostFacts { below_hook: ActiveMap, map_state, lock_disabled }`, and publishes one immutable bundle:

```rust
pub struct EngineConfig {
    pub generation: u32,
    pub host: Os,                    // Windows in M1
    pub below_hook: BelowHookFacts,  // premap + impossible scans + gate (§4.5, §4.7)
    pub keyboard: KeyboardProfile,   // live roles + role policies, from the same HostFacts
    pub keymap: CompiledKeymap,      // per-context tables, precedence already flattened
    pub resolver: AppResolverTable,  // T4 only: exe/class/path -> ContextId, mode, flags
    pub engine: EngineOptions,       // [engine.windows]
    pub safety: SafetyConfig,        // [safety]
}
```

It reaches the hook thread as `Arc<EngineConfig>` through a single `Control::SetConfig` (D23, §4.14). Nothing else crosses the boundary.

---

## 4. Windows engine

### 4.1 Design rules

1. **The callback decides synchronously but never injects.** It runs the pure engine step (bounded, allocation-free, no blocking calls), decides *pass* or *swallow*, and hands output to the injector thread.
2. **Ordering comes from echoes, not timing.** Every injected event carries a sequence number; a physical event passes natively only after all earlier injected events have come back through our own hook (the echo barrier, §4.12). SendInput's "not interspersed" guarantee is not relied on, because it is lost while any other low-level hook is installed and ours always is.
3. **Cmd is native (as Right Ctrl, thanks to the map), Option is native too (or held back with `option = "lazy"`), Control and Shift are native, the Windows key passes through.** Unbound Cmd chords, Cmd+click, Cmd+drag and Cmd+wheel therefore need no injection and no mouse hook (D5).
4. **One engine, two hosts.** `samehands-core` has no OS calls; host differences enter through `HostCaps` (e.g. `menu_mask` for Windows Start/menu-bar masking) and data. The macOS backend (M5) reuses it.

### 4.2 Threads in the worker

| Thread | Priority | Owns | Must never |
|---|---|---|---|
| T0 main/system | normal | hidden **top-level** window (message-only windows get no broadcasts): WTS session notifications, `WM_POWERBROADCAST`, `WM_QUERYENDSESSION/ENDSESSION`, `WM_SETTINGCHANGE`; the **only** keyboard Raw Input registration (`RIDEV_INPUTSINK \| RIDEV_DEVNOTIFY`), fanned out to the watchdog and engine; tray (tray-icon + muda); file-watcher events (posted to T5); 500 ms GuardianBlock heartbeat; balloons and TaskDialogs | block for more than 50 ms |
| T1 hook | TIME_CRITICAL | `WH_KEYBOARD_LL` install/remove (the only thread that does), panic check, normalizer, `Engine`, echo barrier, ring producer, trace records; its own message loop | allocate, lock, `SendInput`, `SendMessage`, IO or format inside the callback |
| T2 injector | HIGHEST | ring consumer; `SendInput` (VK + scan + EXTENDEDKEY, marker in `dwExtraInfo`); per-HKL VK/scan cache; publishes `injected_through`; **single writer of the GuardianBlock slot ledger** | touch engine state |
| T3 action | normal | `ActionSink`: the M1 `Call` set (§6.2) | inject directly (uses `EngineCommand::InjectScript`) |
| T4 context | ABOVE_NORMAL | `SetWinEventHook` (OUTOFCONTEXT, SKIPOWNPROCESS), one registration each for FOREGROUND, SWITCHSTART, SWITCHEND, DESKTOPSWITCH; `AppFacts`; resolver; `ContextCell`; `Control::FocusChanged` on every foreground event; foreground HKL; for an app with a terminal in it also OBJECT_FOCUS of that process and a helper thread that asks it which control has the keyboard | install hooks; act on UNHOOK itself (sends `EngineCommand::SetUnhooked`) |
| T5 config | below normal | hardened reads (§5.5), parse, compile, `Control::SetConfig`, last-good persistence | touch the engine except through `SetConfig` |
| T6 watchdog | ABOVE_NORMAL, 250 ms tick | liveness, ping/pong, latency, idle audit; waits on the supervisor handle | inject heartbeat keys |
| T7 logger | below normal | lossy non-blocking file appender, trace-ring drain, dropping replaced `Arc<EngineConfig>` | — |

**Single writer.** Only T1 mutates engine state. Other threads post `EngineCommand`s (`Core(Control)`, `Rehook`, `SetUnhooked`, `Ping`, `InjectScript`, `Shutdown`) that the hook thread's message loop drains *between* callbacks. No mutex is shared with T1; large deallocations happen on T7.

### 4.3 Worker startup and shutdown

1. `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` before anything loads a DLL by name; ABOVE_NORMAL priority class; opt out of EcoQoS (`ProcessPowerThrottling`, ControlMask EXECUTION_SPEED | IGNORE_TIMER_RESOLUTION, StateMask 0).
2. Read HostFacts: Scancode Map value, `%ProgramData%\samehands\machine\journal.json`, boot time, `state.json` (a demotion recorded for this boot means PendingReboot), `DisableLockWorkstation` in HKCU and HKLM (read only; SH6010 if set).
3. Compile the config on T5 (last-good if the current files fail).
4. Coexistence scan (`coexist.rs`): PowerToys Keyboard Manager enabled with any rows → start in **Shadow** (D27, §4.17).
5. Start T7, T2, T3, T4, T0's tray; wait for the first `ContextCell`.
6. T1: create its queue (`PeekMessageW(PM_NOREMOVE)`), prefault the hot state (< 64 KB), resync from `GetAsyncKeyState` (any modifier already down is *foreign-held*: its up passes natively, masked if Alt/Win), install `WH_KEYBOARD_LL`. If installation fails: report and exit; never run half-hooked.
7. Ready: tray shows the run state.

**Shutdown** (Quit, `WM_ENDSESSION`, supervisor gone, shutdown event): hard release, drain the ring, unhook, exit 0.

### 4.4 The hook callback contract

Microsoft's rules for `LowLevelKeyboardProc`: the hook runs on the installing thread through its message loop; a callback that exceeds `LowLevelHooksTimeout` (capped at 1000 ms since Windows 10 1709) is **silently removed**; the callback runs before the async key state updates (so `GetAsyncKeyState` is useless inside it; we keep our own physical state).

| Inside the callback (bounded) | Elsewhere |
|---|---|
| copy `KBDLLHOOKSTRUCT`, read QPC | `SendInput` (T2) |
| **first**: own echo (marker + current nonce) → record seq, `CallNextHookEx` | foreground facts, `OpenProcess`, HKL (T4) |
| panic-chord test on raw physical state | compile and reload (T5) |
| normalize; `Engine::on_key` into an `ArrayVec<OutOp, 48>` | API actions (T3) |
| echo-barrier decision; push the batch into the rtrb ring; wake T2 | registry, files, log formatting (T5, T7) |
| fixed-size trace record (dropped if the ring is full) | hook install/remove (T1's message loop) |

- **Budget:** p99 ≤ 50 µs per callback (QPC at entry and exit).
- **Never inside:** heap allocation or free, locks, `SendInput`, `SendMessage`, COM, `Sleep`, registry or file access, string formatting.
- **Enforcement:** a debug-build allocator panics on allocation while `IN_HOOK` is set (plus the zero-allocation test); `clippy::disallowed_methods` bans `SendInput`, `SendMessageW`, `Sleep`, `Mutex::lock` crate-wide with explicit `#[allow]` only in `inject.rs` and the action modules.
- **Panics:** caught with `catch_unwind` at the FFI boundary (needs `panic = "unwind"` in every profile; an unwind escaping `extern "system"` aborts). The event passes, the worker is marked poisoned, the watchdog hard-releases and exits so the supervisor restarts it.
- **Ring full:** pass the physical event natively, raise `EngineEvent::Overflow`, resync after the ring drains. Never block.

### 4.5 Normalizer (`samehands_core::normalize`, pure)

Input: `KbdRaw { vk, scan (0xE0xx if extended), flags, extra (64-bit dwExtraInfo), time_ms, qpc }`. Output: `OwnEcho { seq } | Phantom | Impossible { scan } | Event(KeyInput)`.

1. **Own echo:** `Marker::decode(extra)` with the current nonce.
2. **Phantom filter** (pass natively, untracked): AltGr's synthetic LCtrl (scan bit 0x200 → 0x21D; undocumented, same test as QEMU and spice-gtk), fake shifts E0 2A / E0 36 (not the real right Shift, which Windows reports with the extended flag as well, but as `VK_RSHIFT`), scan 0 or `VK_PACKET`, vk 0xFF.
3. **`os_key`** from the scan through the generated key table (Num Lock/Pause E0 inversion special-cased; VK fallback when the scan is 0).
4. **Impossible-scan check:** a *hardware* event whose scan is in `below_hook.impossible` (default map: E0 5B) → `Impossible`; the hook glue calls `Engine::on_control(Control::Demote { scan })` (§4.7).
5. **Premap:** `key` = the physical key, from the inverse of the **active** map (ground truth, carried in `EngineConfig.below_hook`). Default map: hardware E0 1D → `MetaLeft` (Cmd) with `os_key` = Right Ctrl; LCtrl stays `ControlLeft`; E0 5C stays `MetaRight` (Win role).
6. **Repeat and physical state:** `repeat = Down && phys_down.contains(key)`; update `phys_down` and `os_down`.

`KeyInput { key, os_key, host_vk, dir, repeat, t_us, origin }` separates *what the user pressed* (`key`: roles, positional matching) from *what Windows thinks is down* (`os_key`: suppress/restore, masking) and the layout-resolved VK (`host_vk`: layout matching). Raw Windows fields never enter `Engine`.

**Key identity (D18).** One table in core (`key.rs`, written by hand): HID usage (canonical), W3C `code` (config vocabulary), Windows scan, default US VK, macOS kVK. The Windows column follows Microsoft's published scan-code table, also for the special cases (0x2B by physical layout, 0xE05E, 0x76, Num Lock/Pause). Letters and digits match by layout; named keys by position; punctuation by layout when reachable on the active layout, else by position (details in [config-spec.md](config-spec.md)).

**Foreign injected input** (no Same Hands marker: AutoHotkey, on-screen keyboard, other remappers, Windows' own LWin+F17 at shutdown) passes untranslated and does not change role state (`[engine.windows] foreign_injected = "pass"`, default).

### 4.6 Roles and role policies (D5, D19)

Roles: Cmd, Option, Control, Shift, Fn, Win. `RoleSet` (6 bits, 64 values) is the dense lookup index; a parallel `SideSet` records which side is held, checked only for rows that require a side (`lcmd+k`). Policies are **derived by the compiler per host** from the keyboard profile and the active map.

| Role | Physical key (default) | Arrives at the hook as | Policy | Notes |
|---|---|---|---|---|
| Cmd | Left Cmd (+ Right Cmd if it is not a Windows key and the active map realizes it) | E0 1D Right Ctrl (`cmd_scan`) | **Native** | unbound Cmd+X, click, drag, wheel pass as Ctrl; bound chords use suppress/restore (Right Ctrl up, output, Right Ctrl down) |
| Option | Left/Right Option | LAlt / RAlt | **Native** (default since 2026-12-24), `lazy` selectable | passes as Alt: a dictation key on Option and Option+click work; bound chords let Alt go, with masks against menu-bar flashes. `[keyboard.apple.policy] option = "lazy"`: swallowed until a chord resolves; unbound Option+key materializes LAlt; a lone tap emits nothing unless `tap:opt`/`tap:ropt` is bound |
| Control | Control | LCtrl | **Native** | terminals get a real Ctrl (⌃C = SIGINT) |
| Shift | Shift | LShift / RShift | **Native** | selection variants work by leaving Shift down |
| Win | `windows_key` (Right Cmd) | E0 5C RWin | **Native passthrough** | nothing binds it by default; a physical lone tap opens Start; with a lazy Option held, passthrough materializes Alt (Right ⌘+⌥+D = Win+Alt+D) |
| Fn | Fn | nothing | — | invisible without a vendor driver (SH6003) |

- **Live roles (D3).** Policies are computed over *live* roles: while the desired map (from the current config) differs from the active one, a key whose desired realization is not active yet keeps its *applied* role (what it actually produces now). Example: after `windows_key = "MetaRight"` → `"none"` and before the Restart, Right Cmd still arrives as RWin and keeps the Win role; SH6011 says so. A Cmd-role key can therefore never produce Win (QA-I3′).
- **Gate (SH6013).** The engine refuses Active (pause reason `restart_required`, shell `Inactive(RestartRequired)`) only when some key has the Cmd role and the active map realizes Cmd for none of them: before the first Restart after `apply`, after a Shut down instead of a Restart, after a demotion. A config with no Cmd-role key at all runs Active.
- **Lazy Cmd** (shared-VK ownership rule, Start masking for Cmd, on-demand mouse hook) exists only on the M3 hook-only path (§4.7.6).

### 4.7 Below-hook Scancode Map and Win+L handling (LockGuard)

**Why a map.** Windows acts on physical Win+L before any low-level hook can swallow it, and keymapper's maintainer found Windows keeps Win registered after the L even under `DisableLockWorkstation`. With Left Cmd remapped below the hook to Right Ctrl, no Cmd chord can form Win+L, Win+G or a stray Start; when the engine is paused, crashed, not started or blind (secure desktop), Left Cmd degrades to Ctrl, which is what the user already lives with through PowerToys' LWin→LCtrl today. Physical Control stays Left Ctrl, so terminals' Ctrl+C is untouched. Apple keyboards have no Right Ctrl, so the premap can tell Cmd from Control. "LockGuard" in M1 is therefore this map plus reachability facts and a **read-only** `DisableLockWorkstation` check; M1 never writes the lock policy (D7).

#### 4.7.1 Value and default entries

`HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layout\Scancode Map` (REG_BINARY): 8 zero header bytes, a DWORD count (mappings + terminator), mapping DWORDs (new scan in the low word, original scan in the high word, little-endian), a zero terminator. The entries are **generated** from the keyboard profile, never hand-written.

| Keyboard setting | Entries | Bytes |
|---|---|---|
| **Default** (`windows_key = "MetaRight"`) | Left Cmd E0 5B → E0 1D | `00000000 00000000 02000000 1DE05BE0 00000000` |
| `windows_key = "none"` (Right Cmd becomes Cmd too) | + E0 5C → E0 1D | `00000000 00000000 03000000 1DE05BE0 1DE05CE0 00000000` |
| Windows key moved, e.g. `"AltRight"` | both Cmd → E0 1D, Right Option → E0 5B | `00000000 00000000 04000000 1DE05BE0 1DE05CE0 5BE038E0 00000000` |
| Second Windows key, `["MetaRight", "CapsLock"]` | default + CapsLock → E0 5B | `00000000 00000000 03000000 1DE05BE0 5BE03A00 00000000` |

#### 4.7.2 Generator rules (applied by `samehands scancode-map apply`; specified in config-spec)

1. **Remap first:** `[keyboard.<id>.remap] P = "T"` makes P behave exactly like T (role, Windows-key status, realization); `"none"` disables P (→ 00 00).
2. Every Cmd-role key that is not a Windows key → the `cmd_scan` realization: `"ControlRight"` (E0 1D, default) or `"ControlLeft"` (00 1D; then physical Control stays distinct only with the `rctrl` role). Only Ctrl scans are offered, because only they keep "Cmd degrades to Ctrl when the engine is off". If a Cmd key uses E0 1D and `ControlRight` has the role `"none"` ("Left side only" in the settings app), the physical Right Ctrl moves to the spare scan 00 76 (F24); the engine presses Right Ctrl for it in every mode, paused included, and keeps that key down while Cmd is held too.
3. Every Windows key that is not MetaLeft/MetaRight → E0 5B.
4. A key given a role whose modifier it does not already produce → that modifier's scan by side (Option → 00 38/E0 38, Control → 00 1D/E0 1D, Shift → 00 2A/00 36). Such a key shares its scan with the real modifier: indistinguishable to the OS and the premap (SH6004; sided triggers merge, releasing either releases the modifier). Fixed only on the M3 hook-level path.
5. Remapped keys whose target has no role → the target's scan.
6. Foreign entries for untouched keys are merged; a conflicting foreign entry refuses the apply with an explanation.
7. **Guardrails (SH9006):** refused only if no key produces Shift, a panic chord becomes unreachable, or a Cmd-role key would produce Win (possible only through a merged foreign entry). Removing the last Escape is allowed with `unsafe_ok = true`.

#### 4.7.3 Lifecycle

```mermaid
stateDiagram-v2
  [*] --> NotInstalled
  NotInstalled --> PendingReboot: scancode-map apply
  PendingReboot --> Active: Restart
  Active --> PendingReboot: demotion (impossible hardware scan)
  Active --> RemovalPending: scancode-map remove or uninstall
  RemovalPending --> NotInstalled: Restart
```

- `apply` (self-elevating CLI child) computes the map from the compiled keyboard profile, merges foreign entries, writes the journal **first** (`ScancodeMap { original, applied, applied_at, loaded }`, flushed; `loaded` is the map Windows uses until the Restart), then, when a new apply cycle starts (the journal records no applied value yet), the backup `%ProgramData%\samehands\machine\scancode-map-original.reg` (a regedit file, UTF-16 LE with BOM, that writes `original` back or deletes the value when there was none; a re-apply leaves it alone), then the registry value, then asks for a **Restart** (a Fast Startup *Shut down* may not reload it; K1 checks) and prints both ways back: `samehands scancode-map remove` (or `samehands uninstall`), or double-click the backup `.reg`, then Restart.
- **Active** when the journal's `applied_at` precedes the current boot, the registry value equals `applied`, and `state.json` records no demotion for this `boot_id`. Until the Restart the active map is `loaded`, so a changed map does not stop the shortcuts that work already.
- **Desired ≠ active** (user edited `windows_key`, roles, `cmd_scan` or remaps): the state stays Active, the engine runs with live roles (§4.6), SH6011 shows the new bytes and which keys wait for the Restart. The M3 hook-only path makes `windows_key` changes live.
- `remove` and `uninstall` restore `original` (or delete the value) and ask for a Restart. Without a journal that records an applied value, `remove` has no proof Same Hands wrote the current map: it then touches the value only when its entries equal the map Same Hands generates for the current configuration, and otherwise refuses, shows both maps and points to `scancode-map remove --force` and the backup `.reg`. `uninstall` runs `remove` only when the journal records an applied map.
- Without Same Hands' binaries: `restore-keyboard.cmd` (installed next to the binaries, §7.3) imports the backup `.reg`, falls back to the journal's original, and leaves a map alone when neither exists, printing the manual `reg delete` command. The step-by-step recovery is in the [guide](guide.md#if-the-keyboard-misbehaves).

#### 4.7.4 Runtime demotion (D6)

If the hook sees a **hardware** scan that the active map says cannot occur (E0 5B from Left Cmd after a Shut down, or a map Windows did not load):

1. **T1, same callback:** hard release; sticky pause reason `restart_required` (full pass-through, panic chord still first); the event is swallowed and its key marked stale, so that press produces nothing (no Start, no Win+key). From the next press on, Left Cmd is the plain Windows key, as without samehands.
2. **Event:** `EngineEvent::BelowHookDemoted { scan }`.
3. **T0:** shell `Inactive(RestartRequired)`, tray badge, one balloon "The keyboard map is not active. Use Restart (not Shut down) to turn Same Hands on."; `state.json` records `demoted { boot_id, scan }` so a worker restart in the same boot does not flip-flop.
4. **T5:** recompile with `map_state = PendingReboot`: identity premap, live roles from no map (Left Cmd's applied role is Win), gate `RestartRequired`, published with the normal `SetConfig`.

A driver injecting below the hook (it looks like hardware) can cause a false demotion; that is fail-safe (pass-through) and visible. K1 records how G HUB's virtual keyboard behaves.

#### 4.7.5 Cmd+L / Win+L under the default map

| Physical chord | Hook sees | Result |
|---|---|---|
| Left ⌘L | Right Ctrl + L | `nav.address_bar` (Ctrl+L). No lock: no key produces E0 5B |
| ⇧⌘L, ⌥⌘L, ⌃⌘L | Right Ctrl (+ Shift / lazy Alt / Left Ctrl) + L | reachable; no reserved-chord diagnostic for Left-Cmd chords while the map is active |
| Right ⌘L | RWin + L (hardware) | locks the PC: correct for a Windows key. Windows acts before any hook, so a `win+l` binding is refused (SH6002) unless `DisableLockWorkstation` is set (then reachable, SH6001) |
| Right ⌘ tap | RWin down/up | Start opens, unless `tap:win` is bound (then the up is masked and the binding runs) |
| ⌥⌘⌦ (either Option) | Right Ctrl + Alt + Delete | the secure attention sequence: unreachable like ⌃⌥⌦; the compiler derives both from the map (SH6002) |
| ⌃⌘Q | Left Ctrl + Right Ctrl + Q | `system.lock_screen` → `LockWorkStation()` after all keys are up; Quick Assist (Win+Ctrl+Q) cannot fire |
| `windows_key = "none"`, after the Restart | both Cmd → Right Ctrl | no Windows key at all; Search/Start only through an optional launcher chord (SH9007 info) |
| `windows_key = "none"`, before the Restart | Right Cmd still RWin | Right Cmd keeps its applied Win role: Right ⌘L still locks; SH6011 says so |

**Caveats of the map.** It applies to **all** keyboards and users: the G HUB virtual keyboard and any keyboard plugged in later (with `keyboard = "apple"`, a PC keyboard's Left Win becomes Cmd, Right Win stays Win, and its Right Ctrl also reads as Cmd; `keyboard = "pc"` is for that keyboard, and with its own layout it takes the same map, so both kinds work side by side). In remote sessions (group `remote`, raw) the remote sees Left Cmd as Right Ctrl and Right Cmd as Win. **VirtualBox:** its default Host key is Right Ctrl, which Left Cmd now produces (⌘R resets the VM, ⌘Q opens the power-off dialog, ⌘H sends ACPI shutdown). VirtualBox is not installed here, but `setup` and `check` read `GUI/Input/HostKeyCombination` from `VirtualBox.xml` and raise SH6014 when it is 163 or unset; the fix is choosing another Host key in VirtualBox.

#### 4.7.6 Gate K1 and the hook-only fallback (M3)

K1 (M0) verifies the map over USB and Bluetooth Classic, Restart vs Fast Startup, the demotion path, Right Ctrl acceptance in Chrome/VS Code/WT/Office/Explorer, injected Win chords, Right Cmd as native RWin, G HUB, and removal. **If K1 fails, the hook-only path moves into M1:** Cmd becomes Lazy (physical LWin swallowed, `Materialize(LCtrl)` on unbound keys, shared-VK ownership rule, Start masking, on-demand `WH_MOUSE_LL` for Cmd+click; K16), `windows_key` becomes live, and **PolicyToggle** (K15) holds Win+L: `HKCU\…\Policies\System\DisableLockWorkstation = 1` while Active, written by the elevated worker (the key is read-only for the user's filtered token), journal-before-write (`LockPolicy { hive, original }` in `%ProgramData%\samehands\<SID>\journal.json`), restore on pause, exit, `WM_ENDSESSION` and keyboard-profile change, supervisor restore on worker exit, startup reconcile, uninstall restore, refusal under Group Policy; the lock action toggles (restore → `LockWorkStation()` → wait ≤ 3 s for `WTS_SESSION_LOCK` → set again). Those restore paths then become M1 exit criteria. Otherwise this path ships in M3 for users who decline the map (`below_hook = "off"`).

### 4.8 Lookup: compiled keymap, bindings, fallbacks

Per context (`ContextId`, 0 = global) the compiler emits one `ContextTable` with precedence already flattened (app → its groups by priority → global):

- `pos_rows[KEY_COUNT]` (physical key → row) and `host_rows[256]` (layout VK → row); `rows[row][64]` indexed by the unsided held `RoleSet`, each cell a `BindingIdx` into a shared pool whose entries chain side alternatives (`SideReq`); `fallback[64]`; `taps[12]` (`tap:<role>` per role and side); `mode` (`Active | Raw | Off`) and `flags`.

**Lookup per non-modifier key-down** (O(1), no allocation): (1) RAW context → `Native` for every event, modifiers included (UNHOOK contexts never reach the engine: the hook is removed); (2) `rows[pos_rows[key]][r]`, then `rows[host_rows[vk]][r]`, walking side alternatives; first match wins; (3) no match → `fallback[r]`; (4) a `ContextCell` whose generation differs from the config generation → context 0, ids bounds-checked; (5) lone taps (down and up with nothing between, within `tap_timeout_ms` = 500) look up `taps[2 * role + side]`.

**Latching.** A binding is latched at press time with its exact release ops, so a config swap or focus change while a key is held never orphans a key-up. The engine never generates autorepeat: native keys repeat natively; tap-style bindings replay once per OS repeat (`Repeat::Native`) unless `Repeat::Once` (quit, lock, launch).

**The binding vocabulary** (everything the hook path can execute):

| `Binding` | Meaning |
|---|---|
| `Empty` | no binding: the context fallback applies |
| `Native` | pass the physical events (Identity, or passthrough with every held role Native) |
| `Materialize { mods }` | passthrough while a lazy role is held: press the lazy roles' host modifiers, re-inject the key |
| `Swallow` | block |
| `Remap(key)` | hold-style 1:1, released on the trigger's own up (F17 → VolumeDown) |
| `Keys { ≤ 4 strokes, repeat }` | taps through `emit_chord` with exact modifiers |
| `Text { ≤ 16 UTF-16 units }` | typed with no modifier visible; `\n` = Enter tap, `\t` = Tab tap |
| `Held(session)` | held-modifier session (⌘Tab, ⌘Space) |
| `Action { call, repeat, fire_on }` | `Call` on T3; the only variant with `fire_on` (`Press` or `ReleaseAll` with a 1 s watchdog) |
| `Script { script, repeat }` | long or waiting macros, and every `release_all` chord/seq/text impl; sent as `Arc<Script>` to the injector (no `Call`) |
| `Unsupported { notice, physical }` | degraded: notify + swallow (default) or pass |

**Identity rule (D15).** A binding lowers to `Native` only if the host-visible physical chord after the map equals the output chord **and** every role in the trigger has Native policy on the host. ⌘Space on Windows is physically Right Ctrl+Space, so it can never be Identity: it is always `Held(win_space)`.

**Passthrough rule P.** Everything meaning "the OS sees exactly the physical chord" (`"passthrough"`, `unsupported = "passthrough"`, `Physical::Pass`, slot policies `translate`/`passthrough`) lowers to `Native` only when every held role is Native; with a lazy role held (Option) it lowers to `Materialize` with the lazy roles' host modifiers. Example: Right ⌘ (Win) + ⌥ + K unbound reaches Windows as Win+Alt+K, never Win+K.

**Fallbacks (D20).** `fallback[64]` per context, compiled from `[profile.unbound]` and group/app overrides. Slot selection, in order: a RoleSet holding Control and Cmd → `ambiguous` (default `block`); holding Win → `win` (default `passthrough`; only `passthrough`/`block`); one non-Shift role R → R's slot (`cmd`, `opt`, `ctrl`, `fn`; default `translate`); several → the most restrictive. Empty and Shift-only RoleSets are always `Native` (typing). Result: `translate`/`passthrough` → `Native` (all held roles native) or `Materialize { lazy mods }`; `{ materialize = "windows:<mods>" }` → `Materialize { mods, suppress }`; `block` → `Swallow`; `notify` (ambiguous only) → `Notify(call)`. In terminals the default `cmd = "block"` swallows unlisted Cmd chords (D17).

### 4.9 `emit_chord`, suppress/restore, text and scripts

`emit_chord` is the single place that makes the OS see exactly `stroke.mods + stroke.key`: visible = native-held ∪ materialized ∪ session hold − suppressed (over `os_key`); release extras (Mask first if an Alt/Win is alone since its down), press missing, tap, release in reverse, restore native-held keys (marking `needs_mask` for Alt, Win and Shift). With native Cmd this *is* suppress/restore: Right Ctrl up, output, Right Ctrl down. Restored keys go into the slot ledger; when their physical up later passes natively, T1 pushes `LedgerClear` so T2 frees the slot. **After a `Keys` binding that ends in a Win chord nothing is restored:** Win+V, Win+. and Win+Shift+S open a panel that takes the next keys, and restored keys going up again would close it; the keys stay suppressed until another key needs them (⌘+click right after such a shortcut, with ⌘ never released, is therefore a plain click). **Esc is for what is in front** (a menu, a panel, a dialog), so one rule decides it, with no list of menus: it goes out alone, with every held modifier released for the moment, (a) when the held ⌘, ⌥ or ⌃ has already been used with another key since the last modifier went down, or (b) when ⌘ or ⌥ is held and no row claims the chord. Pressed with fresh keys, a row wins (⌥⌘⎋ Task Manager, ⌃⎋ Start, the user's own), and Control and Shift alone keep Windows' own. In a held session (⌘Tab, ⌘Space) Esc ends it and never reaches the window behind. The Windows key is left alone: Windows closes its panels itself while it is held, and Win+Esc leaves Magnifier.

**Text and scripts never inherit held modifiers (D21, normative).** With Cmd native, Right Ctrl (Cmd) and Left Ctrl (Control) are already down at the OS when a Cmd chord fires, so typing as-is would turn "Best regards,\nAlex" into Ctrl+B, Ctrl+E … and Ctrl+Enter (which *sends* the message in Outlook, Teams and Slack). Therefore `Text`, `ScriptStep::Text` and every `RunScript` run with `suppress_held_modifiers`:

1. Before the first output, every OS-visible modifier is released (native-held role keys, materialized ones, any session hold), with the mask rule for Alt/Win/Shift ups.
2. Text is typed with visible modifiers = ∅: characters as `KEYEVENTF_UNICODE`, `\n` as a VK_RETURN tap, `\t` as a VK_TAB tap (never U+000A). `Tap` steps get exactly their own modifiers.
3. From the first chunk to the last, the script counts as one pending batch for the echo barrier: other physical events wait in the fixed replay buffer (`REPLAY_CAP` = 128) and replay in order; physical ups of suppressed keys are absorbed. Waits are capped (`macro_max_wait_ms` 1000 per step, `macro_max_duration_ms` 3000 total; SH3016 disables a macro over the cap). On replay-buffer overflow the script aborts with the cleanup below, buffered events replay in order, `EngineEvent::Overflow` is reported.
4. After the last step, each suppressed key **still physically held** is restored (ledger slot, `needs_mask`); keys released meanwhile stay up; keys a script left down are released. A chunk that does not arrive within its declared wait + 1 s aborts the script with the same cleanup.

Hook-path capacities: `Keys` ≤ 4 strokes, `Text` ≤ 16 UTF-16 units (`\n`/`\t` count two), no waits; anything larger compiles to `Script`. T3 splits a script at its waits and sends each chunk as `EngineCommand::InjectScript`; **T1** lowers every step (each `Tap` through `emit_chord`) without allocating and hands the buffer back to T3. User macro limits: `macro_max_steps` 64, `macro_max_text` 4096.

### 4.10 Held sessions (D22)

Held sessions are data (`data/catalog/sessions.toml`, user-editable; users may add their own with any `hold`, e.g. a held-Ctrl Ctrl+Tab session):

```rust
pub struct SessionSpec {
    pub hold: Mods,              // LALT (alt_tab), LMETA (win_space), LCTRL (a user session) ...
    pub start: Stroke,           // Tab | Space; native Shift held makes it Shift+Tab / Win+Shift+Space
    pub keys: ArrayVec<(KeyRef, SessionKey), 12>,   // Tap | TapAndEnd | End | Pass
    pub release_owner: bool,     // release the trigger's OS-visible modifier first (Right Ctrl: no Ctrl+Alt+Tab)
    pub mask_bare_shift: bool,   // vkE8 after a bare Shift tap inside the session (Left Alt+Shift hotkey)
    pub max_duration_ms: u32,    // 30_000 default, then release
    pub other_key: OtherKey,     // M1: EndThenDispatch
}
```

| Session | hold / start | keys | Notes |
|---|---|---|---|
| `alt_tab` (⌘Tab, ⇧⌘Tab) | Alt / Tab | Tab → Tab, \` → Shift+Tab, arrows pass, Esc taps Escape and ends, Enter ends | approximate: Windows switches windows, not apps |
| `win_space` (⌘Space, ⇧⌘Space) | Win / Space | Space → Space | ⌘Space then C ends the session first, so it never becomes Win+C (Copilot) |

Lifecycle: begin on the first trigger key (release a materialized fallback; if `release_owner`, release the owner's OS-visible key and mark its later physical up stale); `Down(hold)`; tap `start`. While the owner roles stay down, listed keys act per `keys`; native Shift reverses with no special code; any other key ends the session, then is dispatched normally (⌘Tab then Q commits, then sends ⌘Q to the newly focused app). Owner up → `Up(hold)` commits. Focus changes during a session are expected and do not soft-release. Hard release, timeout or panic end it with `Up(hold)`. A `tap:` binding to a session runs one cycle at once (`"tap:ropt" = "input.switch_language"` = one Win+Space).

### 4.11 Masking (Start menu, menu bar, IME)

Windows opens Start when Win is released alone and activates the menu bar when Alt is released alone; Microsoft Pinyin toggles Chinese/English on a lone Shift; Windows' default input-language hotkeys fire on a bare Left Alt+Shift or Ctrl+Shift. The engine emits a **Mask** (vkE8 down/up, `[engine.windows] mask_vk`, unassigned per Microsoft's VK table; vk07 is the Game Bar key and is rejected) immediately before an OS-visible key-up when no non-modifier key went down at the OS since the modifiers involved went down, in exactly these cases:

| # | Case | Knob |
|---|---|---|
| 1 | an Alt or Win up that the engine **injects** (synthetic, restored, recovery, hard release), Windows-key-role keys included | `mask_engine_releases` (default true; off → SH9010) |
| 2 | a native up of a key the engine restored (`needs_mask`: Alt, Win, Shift); a native Option up when `option = "native"` and `option_tap = "none"` | same |
| 3 | the first injected Shift up of a hard release while the Shift was bare | same |
| 4 | a bare Shift+Alt or Shift+Ctrl chord whose Alt/Ctrl belongs to a Same Hands role (Cmd = Right Ctrl, Option, Control), e.g. an aborted ⇧⌘ | `mask_bare_modifier_release` (default true; off → SH9009 if the input hotkeys are on) |
| 5 | a bare Shift press/release while a lazy role is held | same |
| 6 | **consumed chords:** the native up of a Windows-key-role key, or of a lone Shift, after the engine consumed a key-down in between (`Swallow`, an `Action` such as `"win+m" = "window.minimize"`, a `Script`, `Unsupported`/`Notify`, a lazy Option that never materialized, a tap binding) | same |

Never masked: the native up of a **physical lone tap** of a Windows-key-role key with no `tap:win` binding (a lone Right ⌘ tap must open Start), and a physical lone Shift with no other modifier held (Pinyin's deliberate toggle). The panic chord's own Mask tap (§8.1) is not a mask case and is never disabled. `mask_vk` outside the allow-list in `data/hosts/windows.toml` is accepted with SH9011.

### 4.12 Injector, marker and echo barrier

**Marker** in `dwExtraInfo` (64-bit; 32-bit Windows is unsupported):

```text
bits 63..48  0x4B55 (fixed tag)
bits 47..40  flags: REINJECT=0x01 MASK=0x02 RECOVERY=0x04
bits 39..32  instance nonce (random per worker start, never 0; supervisor recovery uses 0)
bits 31..0   sequence number (wrapping)
```

Any event with our tag passes immediately; only the current nonce advances the barrier, so echoes from a crashed instance are harmless. Mouse ops (M3) skip sequence numbers whose low 32 bits fall in 0xFF515700–0xFF5157FF (the pen/touch signature apps test).

**Injector (T2).** Each key op becomes a `KEYBDINPUT` with **both** `wVk` and `wScan` (some apps, e.g. Windows Terminal, drop scan 0), `KEYEVENTF_EXTENDEDKEY` for E0 keys, `time = 0`, the marker. Scan-code-only injection is never used (the scan code mapper could remap it). Layout outputs (`KeyRef::Host(vk)`, e.g. Ctrl+Z) take their scan from `MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC_EX, hkl)` of the foreground HKL, so AZERTY never turns Ctrl+Z into Ctrl+W; positional outputs take the table scan and map to a VK. One `SendInput` per contiguous run of key ops (efficiency only). An `Action` op flushes the keys before it, then forwards the `ActionRequest` to T3 ("release modifiers, then call the API"). After each call T2 publishes `injected_through` and any dropped range (UIPI failures are silent).

**Echo barrier (T1).** When the engine returns `Native`: if `echo_through == emitted_through` (or the injector reported the range dropped), pass natively; otherwise swallow the event and append `Reinject`, so it is injected *behind* the pending batch (FIFO ring, serial injection). The barrier never blocks. Lost echoes (consumed by a hook ahead of us, UIPI, secure desktop) are written off after `max(echo_timeout_min_ms = 50, 4 × rolling p99)`; late echoes are ignored by equality comparison. Exactness rests on Raymond Chen's description of the raw input thread (each event delivered before the next is taken from the queue), not on API documentation; **K2** verifies order at a test window, including with a second hook installed before ours.

### 4.13 Context tracking and context modes (D24, D28)

`AppFacts` is the only foreground-facts type, produced by T4 on every foreground change: `hwnd`, `pid`, `exe_path` (`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`, which works against High-IL processes from the reference PC's Medium token too), lower-case `exe_name`, `window_class`, `elevated` (`TokenElevation`), `fullscreen` (`None | Borderless | Exclusive`), `hkl` (injector cache only, never matched). `focus_class` (the class name of the control with the keyboard) is empty but for the apps a matcher asks it of. M2 adds AUMID, package family, product, opt-in title, `app_key`; M3 adds focus kind and IME state.

- **Terminals inside other apps.** VS Code, Cursor, Orca, Claude and ChatGPT draw their terminal in the same window as everything else, so only the control with the keyboard tells them apart: xterm.js's text field, class `xterm-helper-textarea`. A helper thread of T4 (`focus.rs`) reads that one class name through UI Automation, when such an app comes to the front, on its focus events and when Control or Command goes down; the hook thread never waits for it. Measured in Cursor 3.27: 4 to 8 ms, the first answer about 200 ms. Until it answers, a window counts as what it was when it was last in front. A change inside a window swaps the context without `FocusChanged`: keys that are held stay held. No other app is asked, none at all with Windows shortcuts, and nothing else about the control is read.
- **Adding a terminal.** The settings app's Terminals page asks the user to click into it. Until they answer, a thread (`front.rs`) reads the window in front every 150 ms: its program file, its class, and the class name of the control with the keyboard, plus whether that control belongs to a web page (its UI Automation framework). `Library::spot` decides from these alone, without a list of apps: an xterm.js text field is a terminal; another control with a type of its own is a part the user has to confirm; and where the control says nothing more than the window does (JetBrains, Zed) only the whole window can be added, after a warning. Names some toolkits make up at every start (`Afx:00400000:…`) do not count. Browsers, which are the shipped ones and those that have registered with Windows, and remote desktops are not asked at all.

- The resolver (compiled with the keymap) maps facts to `ContextView { id, flags, generation }`, packed into `ContextCell: AtomicU64 = generation:32 | flags:16 | id:16`, written by T4, read by T1. `generation` is the **config** generation only; foreground changes reach T1 as `Control::FocusChanged`, sent on every `EVENT_SYSTEM_FOREGROUND` even when the view is unchanged (soft release of materialized/remap outputs).
- **Missed changes.** The event is not enough: it can arrive while `GetForegroundWindow` still names the old window, and then Windows may send none when the new one does come to the front (seen on Windows Server 2025 with File Explorer, where ⌘D then reached it as Ctrl+D, which deletes). So T1 compares `GetForegroundWindow` with the window the rules are for at every key that goes down, and T4 resolves again if they differ. The keys that are down stay down. In mode `off` T1 sees no keys, so T4 looks once a second.
- Matchers in M1: `exe` (basename), `class` (top-level class), `path` (glob), `focus_class` (with one of the others). App ids are kebab-case and identical across OSes (`windows-terminal`, `chrome`, `vscode`, `explorer`, `desktop`, `taskbar`, `mstsc`, `virtualbox` …); groups are plural (`terminals`, `browsers`, `editors`, `file-managers`, `shell-surfaces`, `remote`, `games`). Formats in [config-spec.md](config-spec.md); contents in [profiles/mac-on-windows.md](profiles/mac-on-windows.md).
- **Context modes** are per-context engine flags, never shell run states: `raw` (`[group.remote]`: mstsc, msrdc, vmconnect, VirtualBox, VMware, Parsec, AnyDesk, RustDesk, Moonlight) passes hardware events untranslated, and leaving it triggers a proactive rehook (RDP clients install their own hooks); `off` (`[group.games]`, user-listed by app id or `[group.games.match]`) makes T1 hard-release and **unhook** while a member is in front, and rehook when it leaves. Game heuristics (QUNS_BUSY, monitor coverage, ABN_FULLSCREENAPP) are M3 (K21). Anti-cheat may object to an elevated hooking process even while unhooked: a documented risk.
- One "foreground unobservable" signal (`Control::DesktopLeft/DesktopReturned`); visibility resync for a Medium-IL engine is M3.

### 4.14 Configuration swap (D23)

T5 publishes `Arc<EngineConfig { generation, below_hook, keyboard, keymap, resolver, engine, safety }>` with one `Control::SetConfig`. The engine applies it **immediately**: bindings are latched with their exact release ops, so a swap is safe at any moment. A change of the keyboard hash (live roles, policies, premap) forces a hard release. T4 re-resolves the foreground with the new resolver and republishes the cell with the new generation; until then T1 treats a mismatched generation as context 0. Replaced bundles are dropped on T7. The engine acks with `EngineEvent::ConfigApplied { generation }`. No quiescent point, no `ArcSwap` on the hook path.

### 4.15 Latency budget

| Item | Budget | Enforced / measured by |
|---|---|---|
| Hook callback | **p99 ≤ 50 µs** | QPC at entry/exit; `EngineHealth.p99_us`; M1 exit criterion 8 |
| Added end-to-end latency | **p99 < 1 ms** on the reference PC, including under `cargo build -j32` | K2 harness |
| Sustained slow callbacks | p99 > 5 ms for 10 s → diagnostic | T6 |
| Single callback | > 100 ms → proactive rehook (Windows may already have removed the hook) | T6 |
| OS hard limit | `LowLevelHooksTimeout` ≤ 1000 ms, then silent removal | Windows; we never change the value |
| Hook-thread responsiveness | ping every 500 ms; 10 checks in a row without a new pong (5 s) → exit 3 (supervisor recovers) | T6 |
| Lost-echo write-off | `max(50 ms, 4 × rolling p99 echo latency)` | T1 |
| Stuck-key recovery after a kill | ≤ 200 ms, 20/20 runs | K4 |
| Config edit → applied | ≤ 1 s (about 250 ms debounce + compile) | M1 exit criterion 7 |
| Lone-tap window | `tap_timeout_ms` = 500 (0 = no limit) | `[keyboard.<id>.policy]` |
| Scheduling | TIME_CRITICAL hook thread, ABOVE_NORMAL process, EcoQoS off, task Priority 4 (default 7 = BELOW_NORMAL) | startup, task XML |

### 4.16 Watchdog, hard release and crash recovery

**Watchdog (T6), no injected canary.** (1) *Liveness:* WM_INPUT counts (`hDevice ≠ 0`) from the single Raw Input registration vs hook callback counts; every 500 ms, `raw_delta ≥ 2 && hook_delta == 0` → rehook. Injected heartbeat keys are forbidden (they reset the idle timer and would defeat idle lock, screen saver and sleep). (2) *Responsiveness:* ping/pong as above. Silence is counted in the watcher's own looks (here and for the heartbeat below), never read off the clock: the clock goes on while the PC sleeps or the program is held, so after waking it shows hours of silence with nothing wrong. (3) *Latency:* as above. (4) *Proactive rehook* on resume, unlock, return from the secure desktop, leaving a RAW or UNHOOK context, tray "Reset keyboard"; no periodic rehook (avoids order fights with other tools). Rehook = install the new hook, then remove the old one (no gap), then `Control::HookReinstalled` (hard release). (5) *Idle audit* (1 s): with nothing held, an empty ledger and no session, a modifier `GetAsyncKeyState` reports down twice in a row is released with a RECOVERY up if Same Hands pressed it last; otherwise only `ForeignStuckKey` is reported. (6) While deliberately unhooked (`games`), rule 1 and the latency rehook are suspended; ping/pong keeps running. With native Cmd under the map, a silently removed hook degrades to Cmd = Ctrl rather than raw Win.

**Hard-release triggers.**

| Trigger | Detected by | Kind |
|---|---|---|
| Foreground change outside a session | `EVENT_SYSTEM_FOREGROUND` → `Control::FocusChanged` | soft: release materialized/remap outputs; roles stay held but dormant |
| Session lock/unlock, console disconnect, remote connect | WTS notifications | hard; owed key-ups on return only for keys still down |
| Secure desktop (UAC, Ctrl+Alt+Del) | `EVENT_SYSTEM_DESKTOPSWITCH` + `OpenInputDesktop` poll | hard, owed key-ups |
| Logoff/shutdown | `WM_QUERYENDSESSION` / `WM_ENDSESSION` | hard, then clean exit |
| Suspend/resume | `PBT_APMSUSPEND` / `PBT_APMRESUMEAUTOMATIC` | hard on suspend; resync and rehook on resume |
| Keyboard removed while state is held | `WM_INPUT_DEVICE_CHANGE` `GIDC_REMOVAL` | hard, only if something is held (G HUB re-enumeration must not drop chords) |
| Rehook, pause, exit, keyboard-hash change, panic, demotion | T6, tray, `SetConfig`, T1 | hard |
| Worker crash or wedge | supervisor, T6 | supervisor releases the slot ledger |

*Hard release:* emit `Up` for every key the OS sees down (synthetic **and** native; modifiers last; one Mask before the first injected Alt, Win or bare Shift up), end any session or script, clear roles and latched keys, mark every physically held key stale so its physical up is swallowed. A stale key still held re-announces itself by autorepeat.

**Supervisor slot ledger (GuardianBlock).** A 4 KiB anonymous mapping created by the supervisor and passed to the worker as an inherited handle: `{ magic "SAMEHANDS", version, worker_pid, heartbeat_ms, state, held: [AtomicU64; 32] }`, each slot `{ vk, scan, flags (EXTENDEDKEY), gen }`. **Synthetic keys only:** T2 writes a slot *before* `SendInput(down)` and clears it *after* `SendInput(up)`; `LedgerClear` from T1 clears restored keys whose up passed natively. Natively passed keys are never mirrored (releasing them after a crash would release keys the user still holds). On abnormal worker exit, or 10 waits of 1 s in a row without a new heartbeat (minidump first, then kill), the supervisor sends key-ups for every non-empty slot (identical vk/scan/flags + KEYUP, RECOVERY flag, nonce 0), a vkE8 Mask before any Alt/Win up, and once more after 500 ms; then restarts the worker with backoff 1/5/30 s; after **3 crashes in 120 s** it stays stopped, shows a message box ("keyboard is back to normal") and exits 0 so the task's RestartOnFailure does not relaunch. If the supervisor dies, the worker shuts down cleanly. No kill-on-job-close (a hard kill would skip the release).

**Releases that Windows refuses.** While the secure desktop is in front (a UAC prompt, the lock screen), `SendInput` takes nothing. T2 looks at how many events went out; a key whose up did not stays in the ledger and is **owed**: T2 sends its up again every time it wakes, until Windows takes it or the key moves again.

### 4.17 Coexistence with other input tools

The newest low-level hook is called first; whoever is first sees physical input and everyone after sees its output.

| Tool (the reference PC) | Problem | Same Hands' response |
|---|---|---|
| **PowerToys Keyboard Manager 0.94** (enabled: LWin→LCtrl, F17–F19, Alt+Backspace/arrows, Ctrl+Space→Win+Space, Ctrl+;, Ctrl+Shift+4, Ctrl+Shift+S, Ctrl+Alt+V, dead LWin rows) | under the map, Left Cmd sends VK 163 and Right Cmd VK 92, so the LWin→LCtrl row goes dead; KBM's shortcut rows are keyed on **Left Ctrl** (162), so they fire from the **physical Control key** (⌃Space → Win+Space collides with E11); F17–F19 and Alt rows would double-process; a Windows key moved to a non-Meta key (target E0 5B = VK 91) would revive every LWin row | `coexist.rs` detects the process, `settings.json` `enabled["Keyboard Manager"]` and the active config's rows; while enabled with any rows the engine runs in **Shadow** (logs what it would do, passes everything); `[engine.windows] powertoys_kbm = "active"` forces Active (tray Degraded). M1: the user disables KBM manually; the starter `samehands.toml` carries the habits (D14). M4: importer and automatic disable with consent. KBM is off during K1 and K3 |
| AutoHotkey 2.0.19 (installed) | ahead of us it hides physical keys; behind us its hotkeys see our output | name-based warning (no API lists LL hooks) |
| Logitech G HUB (virtual keyboard 046D:C232) | macros arrive as hardware input and the map applies to them too (a macro's LWin becomes Right Ctrl → Cmd) | documented; macros should send translated chords or F13–F24; K1 records behaviour |
| kanata, keymapper, Kinto, Interception driver | same class of conflict | detect and warn |
| Microsoft Pinyin | lone Shift toggles Chinese/English, Ctrl+. punctuation, Ctrl+Space IME toggle | mask cases 4–6; ⌘. is bound explicitly (A21); ⌃Space is E11; setup may turn off Pinyin hotkeys |
| Windows input-language hotkeys (defaults active: `HKCU\Keyboard Layout\Toggle` absent) | a bare Left Alt+Shift or Ctrl+Shift switches language/layout | masks (cases 4–5), SH6012, setup offers to turn them off (journaled, undoable) |

### 4.18 Elevation and UIPI

- **M1: an elevated worker** from a logon task (RunLevel HighestAvailable, binaries in Program Files). Hooks and `SendInput` then reach elevated windows (Windows Terminal and PowerToys run at High IL on the reference PC); a Medium-IL hook receives *nothing* while an elevated window is in front.
- Elevation does **not** reach the secure desktop (UAC, Ctrl+Alt+Del, lock and login screens); only the below-hook map helps there.
- An elevated process cannot show toasts (notices are balloons and TaskDialogs, D26), and anything it launched would run elevated (so M1 launches nothing; M2 launches through Explorer's `IShellDispatch2::ShellExecute`, K19).
- **uiAccess** (signed, Program Files, `uiAccess="true"`, Medium+ IL without an elevated task) is an M3 decision (K20); it needs a trusted signature (self-signed for personal builds, §9.4).

### 4.19 Core types (reference)

```rust
// samehands-core (no OS calls; wasm32-buildable)
pub struct KeyInput { pub key: Key /* physical, after premap */, pub os_key: Key /* what Windows sees */,
                      pub host_vk: u8, pub dir: Dir, pub repeat: bool, pub t_us: u64, pub origin: EventOrigin }
pub enum Normalized { OwnEcho { seq: u32 }, Phantom, Impossible { scan: u16 }, Event(KeyInput) }
pub struct BelowHookFacts { pub premap: Premap, pub impossible: [u64; 8] /* 512-bit scan set */, pub gate: Gate }
pub enum Gate { Open, RestartRequired }
pub struct KeyboardProfile { pub id: SmolStr, pub role_of: [u8; KEY_COUNT] /* live roles, with side */,
                             pub policy: [RolePolicy; 6], pub physical_layout: PhysicalLayout,
                             pub tap_timeout_ms: u16, pub hash: u64 }
pub enum RolePolicy { Native, Lazy { materialize: Mods } }
pub enum Fallback { Native, Materialize { mods: Mods, suppress: RoleSet }, Swallow, Notify(CallIdx) }
pub enum Physical { Swallow, Pass, Materialize(Mods) }

pub enum RunMode { Active, Shadow, Paused { reasons: PauseReasons /* USER | RESTART_REQUIRED */ } }
pub enum Control { SetConfig(Arc<EngineConfig>), SetRunMode(RunMode), FocusChanged,
                   SessionLocked, SessionUnlocked, DesktopLeft, DesktopReturned, Suspending, Resumed,
                   DeviceRemoved, HookReinstalled, EndSession, Panic(PanicPress), Timer(TimerId),
                   LayoutChanged(u64), Demote { scan: u16 } }
pub enum OutOp { Down(KeyRef), Up(KeyRef), Mask, Reinject, Unicode(u16), Action(CallIdx),
                 ArmTimer { id: TimerId, at_us: u64 }, LedgerClear(Key) }
pub enum EngineEvent { ConfigApplied { generation: u32 }, ModeChanged(RunMode), ContextModeChanged(ContextMode),
                       StuckKeyRecovered { key: Key, ours: bool }, UnmappedChord { roles: RoleSet, class: KeyClass },
                       BelowHookDemoted { scan: u16 }, Overflow, Poisoned, Latency { p50_us: u32, p99_us: u32 } }
impl Engine {
    pub fn new(cfg: Arc<EngineConfig>, caps: HostCaps) -> Self;
    pub fn on_key(&mut self, ev: KeyInput, ctx: ContextView, out: &mut OutBuf) -> Disposition; // Native | Handled
    pub fn on_control(&mut self, c: Control, out: &mut OutBuf);
    pub fn drain_events(&mut self) -> impl Iterator<Item = EngineEvent> + '_;
}

// samehands-win: the facade the daemon codes against
pub fn start(cfg: EngineStartConfig /* config, GuardianBlock, trace sink, ActionSink, run mode */)
    -> Result<EngineHandle, StartError>;
impl EngineHandle {
    pub fn swap_config(&self, cfg: Arc<EngineConfig>);
    pub fn set_run_mode(&self, m: RunMode);
    pub fn reset(&self, why: ResetReason);          // hard release + rehook
    pub fn inject_script(&self, s: KeyScript);      // split at waits into ScriptChunks
    pub fn health(&self) -> EngineHealth;           // hook_installed, last_callback_qpc, raw_vs_hook_suspected_dead,
                                                    // ping_ok, reinstall_count, trace_drops, p99_us
    pub fn events(&self) -> crossbeam_channel::Receiver<EngineEvent>;
    pub fn stop(self);                              // hard release, drain ring, unhook
}
```

Tests drive `normalize` + `Engine` with physical W3C codes through a map fixture (`[map=default] v MetaLeft v KeyC ^ KeyC ^ MetaLeft => =RCtrl↓ =C↓ =C↑ =RCtrl↑`).

---

## 5. Process model and file locations

### 5.1 Processes (D11)

```text
Task Scheduler: \samehands\samehandsd   (logon trigger, user SID, InteractiveToken, RunLevel HighestAvailable,
                                       Priority 4, ExecutionTimeLimit PT0S, MultipleInstancesPolicy IgnoreNew)
  └─ "C:\Program Files\samehands\samehandsd.exe" --autostart     SUPERVISOR (High): no hook, no UI, no config parsing
       └─ samehandsd.exe --worker --shm 0x.. --parent 0x..      WORKER (High): hook + engine + tray + config watcher
samehands.exe                                                    CLI (Medium, offline; admin commands self-elevate)
```

- The supervisor creates the GuardianBlock, an unnamed mapping, and passes it to the worker as an inherited handle, then waits on `[worker, shutdown event]`. (Planned: `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, so that nothing else can be inherited by accident.)
- **The settings window from the tray.** A left click, Enter or "Open Same Hands" brings `samehands-settings.exe` to the front or starts it. The worker is elevated and the window must not be: it is created with Explorer as its parent process (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`), so it gets the user's normal rights. This is the only program the worker starts.
- **No IPC in M1.** Pause, resume, reset and quit are tray items; reload is automatic. The only cross-process signal is a named **shutdown event** of the user's session, set by the elevated `install`/`uninstall` child (a kernel event, no protocol, no data).
- **M2 adds** the named pipe (SDDL `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12018b;;;<LogonSID>)S:(ML;;NW;;;ME)`: clients cannot create server instances; `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`; clients verify the server image), `record`, live CLI commands and `samehands-settings.exe` (Medium, egui).

### 5.2 Single instance

A named mutex of the user's session (`Local\samehandsd-supervisor-<user>`). A second launch exits 0 (no IPC in M1, so it shows nothing). A program of the same user could create the name first and so keep Same Hands from starting; it gains nothing else by it. Planned: a private namespace whose boundary carries the user SID and the daemon's integrity label, which closes that too.

### 5.3 Logon task and install path

Registered with Windows' own `schtasks.exe` from generated, tested XML: logon trigger for the user SID, `InteractiveToken`, `HighestAvailable`, `IgnoreNew`, no battery stop, `ExecutionTimeLimit PT0S` (default would kill it after 72 h), `Priority 4` (`NORMAL_PRIORITY_CLASS`), `RestartOnFailure` (PT1M, 3), action `"C:\Program Files\samehands\samehandsd.exe" --autostart`. One UAC prompt at install, none at logon.

**A Highest task pointing at a user-writable binary is a silent UAC bypass.** `install` always copies to `C:\Program Files\samehands\` and registers only that path. The folder comes from the registry of the machine, never from `%ProgramFiles%`: a variable of that name in the user's environment also reaches the elevated process. (Planned: an `AccessCheck` with the user's filtered token against the exe and its parent folders, for a Program Files that somebody opened up.) PowerToys' own task on the reference PC points into `%LOCALAPPDATA%`, the weakness we avoid.

**The account.** The elevated child learns the SID of the account that asked (`--elevated-for`). With a standard account it is an administrator who types a password, and the child runs as that administrator: the task would start Same Hands for the wrong person. `install` and `turn-on` then refuse before they change anything.

**What the child says** goes into `%ProgramData%\samehands\last-command.txt`, which only administrators can write, under a number that the parent gave it. The parent never names a file: another program could turn that name into any file on the computer.

### 5.4 File locations (D12)

| Path | Written by | Contents | ACL |
|---|---|---|---|
| `C:\Program Files\samehands\` | elevated CLI (`install`) | `samehandsd.exe`, `samehands.exe`, licences, notices | admin-only write |
| `%ProgramData%\samehands\` | elevated CLI | root | owner Administrators; **protected** DACL: SYSTEM + Administrators full, user read; ownership taken if pre-created (ProgramData lets users create subfolders) |
| `%ProgramData%\samehands\machine\journal.json` | elevated CLI (`install`, `scancode-map`) | closed-enum `SystemChange` journal: `ScancodeMap { original, applied, applied_at, loaded }` (M4 adds `PowerToysKbm`; M3's `LockPolicy` lives in the worker's own `%ProgramData%\samehands\<user>\journal.json`, §4.7.6) | admin write, user read |
| `%ProgramData%\samehands\last-command.txt` | elevated CLI | what the last command that ran as administrator said, for the process that asked | admin write, user read |
| `%ProgramData%\samehands\<user>\logs\` | worker | daily logs, 7 kept, redacted | admin write, read by that user only |
| `%ProgramData%\samehands\<user>\state.json` | worker | run state, map-state cache, demotions per boot | the same |
| `%ProgramData%\samehands\<user>\last-good\` | worker | copies of the last applied config files | the same |
| `%APPDATA%\samehands\` (config root) | the user; `setup` writes a starter `samehands.toml` if absent | `samehands.toml`, `machines/<name>.toml` | user |
| `%LOCALAPPDATA%\samehands\machine.toml` | CLI (Medium) | `machine_id`, `overlay`, `config_root` | user |
| `%LOCALAPPDATA%\samehands\setup-journal.json` | CLI (Medium; as administrator only when it is run in such a terminal) | original HKCU values changed by `setup` (input-language hotkeys), for undo | user |

**The write rule.** The elevated worker writes **only** under `%ProgramData%\samehands\<user>\`. Anything in user folders is written only by Medium processes, unless the user runs `setup` or `uninstall` in a terminal opened as administrator. Config root lookup: `--config <dir>` > `SAMEHANDS_CONFIG_DIR` > `config_root` in `machine.toml` > `%APPDATA%\samehands\`. The keyboard and shortcut-profile selection lives in the shared files (`samehands.toml` or `machines/<name>.toml`), never in local state. The user's own folders come from environment variables inside `samehands-win` (no `dirs`/`etcetera`); `%ProgramData%` and Program Files, which elevated processes trust, come from the registry of the machine. M2 adds `local/resolved/`, `history/`, `trust.toml`; M5 adds `machines/<name>.host.toml` (all written by Medium processes).

### 5.5 Hardened config reads (M1)

The High worker reads user files under rules that keep a junction or symlink from turning it into a disclosure tool: each file (and `machines\`) is first opened with `FILE_FLAG_OPEN_REPARSE_POINT`; a **name-surrogate** reparse tag (symlink, junction, mount point, WSL symlink), more than one hard link, or a size over 1 MiB is refused (SH2008). Non-surrogate tags are accepted, notably OneDrive's cloud-file tags (`(tag & ~0xF000) == 0x9000001A`) and WOF/dedup; such a file is read through a second normal open (so the cloud filter can hydrate it). (Planned: the owner must be the user or Administrators, and the file id of the second open must match.) Fix-its: point `config_root` or `SAMEHANDS_CONFIG_DIR` at the real directory instead of symlinking files; keep a OneDrive config folder "Always keep on this device" (K6). Diagnostics shown anywhere carry file name, line, column and our own message, never file text. Reads impersonating a Medium token are M3.

### 5.6 Run states (D36)

| Layer | States |
|---|---|
| Engine `RunMode` | `Active`, `Shadow` (log, pass everything), `Paused { user, restart_required }`; the panic chord's second press toggles only `user` |
| Shell run state | the engine's modes plus `Inactive(RestartRequired \| SetupIncomplete \| BelowHookOff)` and `Faulted` |
| Context mode | `active`, `raw`, `off` per context (never changes the shell run state) |

### 5.7 Notices (D26)

Elevated processes cannot show toasts. Non-blocking notices (degraded action, unmapped-chord bursts, restart needed, demotion) are `NIF_INFO` balloons on the daemon's tray icon, rate-limited by `[settings] degraded_notice = "once" | "always" | "never"`; blocking prompts (crash loop) use a message box. K6 checks balloons from a High process. Toasts may come from the Medium settings app (M2).

---

## 6. Action backend

### 6.1 Mechanism order

Each action is realized by the first mechanism that gives the Mac result deterministically: (1) **native** (the physical chord already is the native chord: Identity, nothing injected); (2) **a documented Win32 call** (lock, minimize, maximize, close); (3) **a documented shell hotkey** where no API exists (Win+Shift+S, Win+Ctrl+→, Win+Tab, Win+V; Microsoft guarantees shell-hotkey injection only for accessibility apps, so each is regression-tested, K1/K7); (4) **operations on the front app's windows**: in M1 the stateless `Call::App` operations (quit, close all, hide, hide others, minimize all, cycle windows; §6.2, §6.3), which only post `WM_SYSCOMMAND`, change the z-order and ask for an activation; the composite M2 jobs (§6.5) add per-app exit commands, prompt detection and restoring hidden windows; (5) **own UI** (app switcher, region capture to file: later). Every deviation from Mac behaviour carries a `fidelity` (`exact`, `close`, `approximate`; an impl that declares none is `exact`). `samehands explain` prints the fidelity of the impl that realizes the winning action at the end of its `impl` line (`impl       app.quit -> catalog impl.windows   fidelity close`; through an `unsupported` fallback, the least faithful link); a row that sends a chord, blocks or passes through, and an `unsupported` policy, has none. The settings UI shows it later. Data-safety rules: no `TerminateProcess`, no permanent delete and no Empty Recycle Bin in any default binding. M1's `quit_app` posts `SC_CLOSE` to every window of the front app at once, front window last: each app keeps its save prompts and nothing is terminated, but a prompt in one window does not stop the others from closing (stopping at the first prompt is a property of the M2 `QuitApp` job, §6.5), and a console window is never closed. No silent failures where Same Hands can check: UIPI gives no error from `SendInput`, so the backend checks integrity first, and unrealizable actions notify. The `Call::App` operations and `Syscommand` do not notify: a refused activation or a failed post is only logged.

### 6.2 The M1 `Call` set (D34)

```rust
pub enum Call {                 // samehands-core::binding; the only runtime action type, executed on T3
    Lock,                       // LockWorkStation(); fire_on = ReleaseAll
    Syscommand(SysCmd),         // PostMessageW(WM_SYSCOMMAND) to GetAncestor(fg, GA_ROOTOWNER):
                                //   Minimize | MaximizeToggle (IsZoomed ? SC_RESTORE : SC_MAXIMIZE) | Close
    EnsureNumLock,              // GetKeyState(VK_NUMLOCK); if off, one injected Num Lock tap
    SameHands(SameHandsOp),       // PauseToggle | Reload | ResetKeyboard | ShowStatus (posted to T0)
    Sleep,                      // no builtin produces it: `sleep` exists only if K7 fails (D29); T3 only logs it
    App(AppOp),                 // the front app's windows (samehands-win::winops), stateless (UD9, D39):
                                //   Quit | CloseWindows: SC_CLOSE to each, front one last (never a console)
                                //   Hide | MinimizeWindows: SC_MINIMIZE to each; HideOthers: to every other app's
                                //   CycleWindows { reverse }: z-order ring of the app's open windows (K8 checks)
}
```

Notices and scripts are not calls: an `unsupported = "notify"` impl lowers to `Binding::Unsupported` (the tray balloon, rate-limited), and `seq` and `text` impls lower to `Binding::Script`, which travels as `Arc<Script>` to the injector. T3 (`samehands-win::actions`) receives each `Call` over a channel and runs it to completion before the next one.

**Builtin names.** `Call::BUILTINS` in `samehands-core::binding` is the one list of the names an impl may write as `builtin = "<name>"`: `lock`, `syscommand` (`args.command` = `minimize` | `maximize_toggle` | `fullscreen_toggle` | `close`), `ensure_num_lock`, `samehands` (`args.op` = `pause_toggle` | `reload` | `reset_keyboard` | `show_status`), and the `App` operations `quit_app`, `close_app_windows`, `hide_app`, `hide_others`, `minimize_app_windows` and `cycle_app_windows` (`args.reverse`), and `task_manager`. `Call::works_on` says which system has it. Each entry also records whether user and machine files may name it; every M1 builtin may. `Call::from_builtin` lowers a name and its `args`; a name that is not in the table does not lower. `notify`, `run_script` and `sleep` are not builtins in this build (SH3012 says what to write instead: `unsupported = "notify"`, `seq` or `text`, `chord = "sleep"`). The compiler checks the builtin of every impl in every file, bound or not, for every OS and every scoped impl, and reports SH3012 (an error) for an unknown name, a reserved name in a user or machine file, or wrong `args`. That runs in `samehands check`, at every start and reload of the daemon, and in CI through the built-in data tests. Unit tests check that every table entry lowers to a call of its own and that no other name lowers; data tests walk every `builtin` in the raw built-in TOML files (every OS, every scoped impl) and lower it with `Call::from_builtin`, lower every builtin with every `args` value through the compiler, and check that a typo in an unbound action fails.

**The front app.** `winops` decides it from the root owner of the foreground window. The candidates are the top-level windows in z-order that are visible, not cloaked (other virtual desktops, suspended UWP frames), not tool windows, unowned, activatable (no `WS_EX_NOACTIVATE`, unless `WS_EX_APPWINDOW`: the taskbar's rule), titled, not the desktop or a taskbar, and not Same Hands' own. The app is:

- normally, the candidates whose exe path (case-insensitive) and AppUserModelID (AUMID, the taskbar's app id) both equal the root's. A window without an AUMID matches only windows without one, and an AUMID that cannot be read matches nothing. An installed web app (PWA) under `msedge.exe` or `chrome.exe` is therefore its own app while the browser's windows stay together, and browser profiles with their own taskbar id are separate apps, as on the taskbar. Console windows never join another window's app;
- for File Explorer, Finder: with a folder window (`CabinetWClass`) in front, every folder window with its AUMID, so ⌘\` cycles them, ⌘H and ⌥⌘M minimize them and ⌥⌘W closes them; ⌘Q does nothing (Finder has no Quit; row X19 blocks it as well). Any other `explorer.exe` window (the desktop, a taskbar, copy progress, conflict, Properties or Run dialogs) and the shell's own surfaces (Start, Search, the notification center and quick settings, the touch keyboard, emoji panel and clipboard history, the lock screen) are no app: only ⌥⌘H acts there;
- for UWP frames (`ApplicationFrameHost.exe`), the frames with the root's AUMID, or the root alone when it has none;
- the root window alone for exes that host unrelated windows (`SHARED_HOSTS`: MMC, `rundll32`, `dllhost`, `msiexec`, the `dwm` ghost windows of hung apps, the console hosts, Java, Python, PowerShell, the script hosts, `mshta`, HTML Help, WebView2), for an exe or AUMID that cannot be read, and for a console window, which ⌘Q and ⌥⌘W never close (closing a console ends its programs without a prompt).

⌘\` cycles the app's open windows that are neither minimized nor always on top (`WS_EX_TOPMOST`: Windows keeps them in a z-order band above the rest, and a Mac has no always-on-top document windows). ⌥⌘H minimizes the other apps' windows, never the window in front and never an always-on-top one. Logs carry the op, the front exe name, how the app was delimited and window counts, never a window title, class or AUMID.

**Allowed Win32 calls on T3 in M1:** `LockWorkStation`; `GetForegroundWindow`, `GetAncestor`, `IsZoomed`, `PostMessageW(WM_SYSCOMMAND, SC_MINIMIZE | SC_MAXIMIZE | SC_RESTORE | SC_CLOSE)`; `GetKeyState(VK_NUMLOCK)`; posting to T0; one injected Num Lock tap; for `App`: `EnumWindows` and read-only window queries (`GetAncestor`, `GetWindow`, `GetLastActivePopup`, `GetWindowThreadProcessId`, `GetWindowLongPtrW`, `GetClassNameW`, `IsWindowVisible`, `IsWindowEnabled`, `IsIconic`, `IsHungAppWindow`, the title *length*, `DWMWA_CLOAKED`, `QueryFullProcessImageNameW`, the AUMID through `SHGetPropertyStoreForWindow`, for which T3 joins COM's multithreaded apartment at start), `PostMessageW(WM_SYSCOMMAND, SC_CLOSE | SC_MINIMIZE)`, `SetWindowPos` with `SWP_ASYNCWINDOWPOS`, `ShowWindowAsync(SW_RESTORE)`, one empty mouse event, `SetForegroundWindow` and one paired `AttachThreadInput` (T3 creates its message queue at start). **Not allowed in M1:** ShellExecute, CreateProcess, activating other COM servers, registry writes, `TerminateProcess`, `SetSuspendState` (unless K7 fails).

**Waiting on other apps' threads.** The queries are answered without the window's thread. `PostMessageW`, `ShowWindowAsync` and `SetWindowPos` with `SWP_ASYNCWINDOWPOS` hand the request to the window's thread and return; the z-order changes are made only while T3 is attached to no other thread's input, where that flag still posts. Windows lets only a program that has just had or made input choose the window in front, and ⌘\`'s key was swallowed; so T3 first sends one mouse event without movement or button, which counts as input. `SetForegroundWindow` from T3, which owns no windows and is attached to nothing, switches the foreground and posts the activation to the app's thread: nonzero means Windows accepted it, and the app completes it on its own thread. There is one wait, in ⌘\` alone. When Windows refuses the activation (zero: the foreground lock), the cycle raises the target with an asynchronous `SetWindowPos`, attaches T3 to the input of the window in front and asks again. While attached, the switch deactivates that window synchronously, so T3 waits until that window's thread (and the target's, when it shares that input) handles the activation messages. The retry runs only when `IsHungAppWindow` reports neither that window nor the target hung, which Windows reports after about 5 s without handled messages. A thread that has been busy for less than that, or stops responding in between, therefore holds T3 until it handles messages again or exits, and the calls queued behind it (⌃⌘Q, ⌘Q, ⌘M, the Same Hands ops) run late, each against whatever window is in front when it runs. T3 detaches on every path, and a refused retry is logged, not notified.

### 6.3 How M1 actions are realized (selection)

| Action (default trigger) | Windows realization in M1 | Fidelity |
|---|---|---|
| editing, document, tab, text-navigation ids (⌘C, ⌘S, ⌘←, ⌥⌫ …) | native chords (`Native` or `Keys`); terminal-safe scoped impls in `terminals` | exact (⌘⌫ = Shift+Home, Backspace: approximate) |
| `app.switcher` (⌘Tab) | session `alt_tab` | approximate (windows, not apps) |
| `input.switch_language` (⌘Space, ⇧⌘Space, ⌃⌥Space) | session `win_space`; reverse = Win+Shift+Space; previous (⌃Space) = Win+Ctrl+Space | exact for two input sources |
| `system.lock_screen` (⌃⌘Q) | `Call::Lock` after all keys are up | exact |
| `window.minimize` (⌘M) | `Call::Syscommand(Minimize)` on the front window | exact |
| `app.hide` (⌘H), `app.hide_others` (⌥⌘H), `app.minimize_all_windows` (⌥⌘M) | `Call::App(Hide / HideOthers / MinimizeWindows)`: `SC_MINIMIZE` to every window of the front app (⌥⌘H: of every other app, always-on-top windows and the window in front spared) | close for ⌘H and ⌥⌘H (minimized, not hidden); ⌥⌘M exact |
| `window.cycle_app_windows` (⌘\`, ⇧⌘\`) | `Call::App(CycleWindows)`: the current window goes behind the app's other open windows (minimized and always-on-top ones are not in the ring) and the next one comes forward | exact as declared (the impls set no `fidelity`); the activation still needs K8 |
| `window.toggle_fullscreen` (⌃⌘F), `window.zoom` | `Syscommand(MaximizeToggle)`; F11 in browsers, Explorer, VS Code, WT | approximate |
| `app.quit` (⌘Q), `window.close_all_of_app` (⌥⌘W) | `Call::App(Quit / CloseWindows)`: `SC_CLOSE` to every window of the front app, the front one last (save prompts stay; nothing is terminated; console windows are never closed); in Firefox ⌘Q is Ctrl+Shift+Q, Firefox's own Quit (a scoped impl); ⌘Q is **blocked** in Explorer, desktop and taskbar (`protect` rows), and `quit_app` does nothing there | ⌘Q close (tray apps keep running; Chromium browsers and VS Code then restore only the last window); ⌘Q in Firefox and ⌥⌘W exact |
| `window.snap_left/right` (starter ⌥⌘←/→) | Win+Left / Win+Right | exact |
| screenshots ⇧⌘3, ⌃⇧⌘3, ⇧⌘4, ⌃⇧⌘4, ⇧⌘5 | Win+PrtScn; Win+PrtScn; Win+Shift+S; Win+Shift+S; Win+Shift+R (D30) | close to approximate |
| desktops ⌃↑, ⌃↓, ⌃←/→, ⌘F3 | Win+Tab; Win+Tab; Win+Ctrl+Left/Right; Win+D | close |
| `input.emoji_picker` (⌃⌘Space, starter ⌘;) / `clipboard.history` (starter ⌥⌘V) | Win+. / Win+V | close / exact |
| `system.force_quit` (⌥⌘⎋) | Ctrl+Shift+Esc (Task Manager) | approximate |
| `system.sleep` (starter F19) | VK_SLEEP tap **after F19 is released** (`Binding::Script` with `fire_on = ReleaseAll`); builtin `sleep` only if K7 fails (D29) | exact |
| `media.volume_down/up` (starter F17/F18) | `Remap(VolumeDown/VolumeUp)` (OS flyout, Windows step size) | close |
| `keypad.clear` (keypad clear = Num Lock) | swallow + `ensure_num_lock` | exact |
| `launcher.open` | Win+S; **unbound** on Windows by default (UD3; the real Windows key opens Start/Search) | close |
| user text and macros | `Text` (≤ 16 units) or `Script` (sent to the injector), modifiers suppressed | exact |

The Fidelity column is what the catalog declares, which is what `samehands explain` prints (§6.1). The full row list per app is in [profiles/mac-on-windows.md](profiles/mac-on-windows.md); the action-id registry and its stability policy (ids are public API, renames become aliases) are in [config-spec.md](config-spec.md).

### 6.4 Unsupported actions

No implementation on a host → the action's `unsupported` policy: `notify` (default: block the chord, balloon once per session), `block`, `passthrough` (rule P), or a fallback action id (one level). A portable macro whose nested step is unsupported in the current context is swallowed as a whole, never run halfway.

### 6.5 Later jobs (M2 and beyond)

| Job / call | Milestone | Design |
|---|---|---|
| `QuitApp` (⌘Q app-wide) | M1 stateless `quit_app` (§6.3); the job in M2 | app exit command where known (e.g. Chrome's own exit), else `SC_CLOSE` to every switchable window of the app (all virtual desktops), one at a time; stop at the first prompt (a new window from a target process, or a disabled target) or timeout; never `TerminateProcess`; tray apps that survive with no windows count as done; skip hung windows ("use Force Quit"); per-app `quit_strategy` |
| `HideApp`, `HideOthers`, `ShowAll` | M1 stateless `hide_app`, `hide_others` (minimize only); the job and `ShowAll` in M2 | minimize-based (crash-safe): record the app's windows and placements, `SW_SHOWMINNOACTIVE` for non-front members, `SW_MINIMIZE` for the front one; restore the set when any member is re-activated; `[settings] hide_mode = "minimize"` (true hide opt-in later) |
| `CycleAppWindows` (⌘\`) | M1 (`cycle_app_windows`, z-order based, no ring state; K8 confirms the activation) | the app's open windows on the current desktop in z-order; forward sends the current one behind the others; activation under foreground-lock rules (`SetForegroundWindow`, `AttachThreadInput` retry) |
| `MinimizeAppWindows`, `CloseAppWindows` | M1 stateless (`minimize_app_windows`, `close_app_windows`); the job form in M2 | as above, without prompts-as-stop for minimize |
| `Launch`, `Open(Uri)`, `Run` | M2 | through Explorer's `IShellDispatch2::ShellExecute` from the daemon (unelevated token, K19) via the `UnelevatedLauncher`; per-machine trust store (SH3010); never elevated |
| `Capture` | M2 (optional) | own GDI/DXGI capture with Mac-style names and folder; region overlay later |
| `SelectInputSource` | M2 | TSF `ActivateProfile(TF_IPPMF_FORSESSION)`, else `WM_INPUTLANGCHANGEREQUEST` to the focus window, else N × Win+Space |
| `Sleep`, `DisplayOff`, `OpenTaskManager` | M2 | `SetSuspendState` with `SE_SHUTDOWN`; `SC_MONITORPOWER` through our own window 500 ms after keys are up; Task Manager by API |
| App identity (`app_key`) | M2 | PWA window AUMID, package AUMID, UWP CoreWindow process, normalized exe path; `group_with_parent` for multi-process apps |
| `LockViaPolicy` | M3 | PolicyToggle path (§4.7.6) |

---

## 7. App shell

### 7.1 Tray (M1)

`tray-icon` 0.26.1 + `muda` on T0 (no winit). Dev builds use no icon GUID (GUID registrations are bound to the binary path); installed builds use a GUID derived from the install path.

```text
Same Hands — Active · Mac shortcuts · keyboard: apple       (status row; tooltip ≤ 127 chars)
──────────
Open Same Hands               (the settings window; a left click on the icon does the same)
──────────
Pause / Resume
Pause for 15 minutes
Reset keyboard              (= panic chord press 1: hard release + rehook)
Reload config
Copy diagnostics            (redacted records to the clipboard)
──────────
Quit
```

| Icon state | Meaning |
|---|---|
| Active | translating |
| Shadow | PowerToys KBM enabled (or forced); logging only |
| Paused | user pause (tray or panic chord press 2) |
| Inactive | `RestartRequired` (map not active, SH6013 or demotion), `SetupIncomplete`, `BelowHookOff` |
| Degraded (amber) | running, but something is off: KBM forced Active, `DisableLockWorkstation` set (SH6010), hook reinstalled repeatedly |
| Error (red) | config invalid, running last-good (first diagnostic in the tooltip) |
| Faulted | engine poisoned; keyboard passes through unmodified |

Light/dark variants follow `SystemUsesLightTheme`. Profile selection is not a tray item: it lives in the shared config, which only the user (or, from M2, Medium tools) writes.

### 7.2 CLI (`samehands.exe`, clap 4.6)

| Command (M1) | Elevation | Behaviour |
|---|---|---|
| `check [--assume-map active\|none]` | no | load, validate and compile offline with HostFacts read from the registry and journal; all diagnostics with file:line:col; exit 0 / 1 (errors) |
| `explain <chord> [--app <id>]` | no | physical keys → live roles → winning binding (origin file:line, replaced rows) → lowered binding → what Windows sees |
| `data dump <dir>` | no | writes every built-in default as TOML in the user schema |
| `setup` | per step | first run (§7.4) |
| `install` / `uninstall` | self-elevates | §5.3, §7.3; `uninstall` signals the shutdown event, restores the journaled Scancode Map original when the journal records an applied map, removes the task, the binaries and the restore scripts, asks for a Restart; `--purge` also removes `%ProgramData%\samehands\<user>` |
| `scancode-map status\|apply\|remove [--force]` | apply/remove self-elevate | map state, desired vs active bytes, live roles; apply writes the journal, the backup `.reg` and the map, then asks for a Restart; remove restores the journaled original, refusing a map Same Hands has no record of writing unless `--force` (§4.7.3) |
| `status` | no | daemon, logon task, keyboard map, map backup (`scancode-map-original.reg` or none yet), restore tool (`restore-keyboard.cmd` or not installed), PowerToys Keyboard Manager, configuration |
| `config path` | no | prints the resolved config root and files |

Self-elevating commands re-launch with `ShellExecuteExW("runas")`; the Medium parent waits and maps the exit code; the elevated child never writes to a path the Medium parent chose. **M2 adds** the canonical surface: `config validate` (alias `check`), `bind`/`unbind … [--os]`, `record [--native]`, `review`, `trust`, `apps list|identify|link`, `map --preview`, `actions list`, `explain --host macos`, `status`/`pause`/`resume` over IPC. **M4 adds** `doctor [--json] [--fix ID]` and `import powertoys`.

### 7.3 Install, autostart and uninstall

`samehands install` (elevated): stop a running daemon (shutdown event), copy binaries to Program Files (§5.3) together with `restore-keyboard.cmd` and `restore-keyboard.ps1` (embedded in `samehands.exe`, so they work after the binaries are gone or broken; install ends by naming `restore-keyboard.cmd`), create or re-own `%ProgramData%\samehands\` with the protected DACL, register the logon task, start it. If the switch in the app wrote the keyboard map just before and the installation fails, it takes the map back. `uninstall` puts back the map and the input-language hotkeys and removes the task, the Start menu entry and the programs; `samehands.exe` itself, which is running, goes with the restart. A portable run (`samehandsd --foreground`, elevated or degraded non-elevated) exists for development only. MSI and winget are M4 (§9.5).

### 7.4 Setup (M1) and doctor (M4) checks

**`samehands setup` (M1, terminal prompts):** detect the keyboard and propose `apple`; ask which key is the Windows key (default Right Cmd; `none`, another key or several are written as `windows_key`, UD5); report conflicts (PowerToys KBM must be disabled manually in PowerToys Settings; other hook tools); check VirtualBox's Host key (SH6014); offer to turn off the Windows input-language hotkeys (and, later, Microsoft Pinyin's Ctrl+. and Ctrl+Shift+F), recording originals in `setup-journal.json`; write the starter `samehands.toml` if absent (its four extras per D14; a commented launcher row; panic chord); `install`; `scancode-map apply` and ask for a Restart; print three self-test chords. Until setup completes the tray shows `Inactive(SetupIncomplete)`.

**`samehands doctor` (M4)** runs every check below as `Finding { id, severity, title, detail, fix }`; fixes need per-fix confirmation. In M1 the same facts surface through setup, `check` diagnostics and engine startup.

| Check | How | M1 surface | The reference PC (2026-10-10) |
|---|---|---|---|
| PowerToys Keyboard Manager | process `PowerToys.KeyboardManagerEngine.exe` (Toolhelp32); `%LOCALAPPDATA%\Microsoft\PowerToys\settings.json` `enabled["Keyboard Manager"]`; active config rows | engine starts in Shadow; setup tells the user to disable it. With Windows shortcuts only if it changes a key that the map moves: many people with a Mac keyboard have the same swap there, and two swaps are none | running, enabled, elevated; 4 key remaps, 16 shortcut rows |
| Other hook tools | process names `AutoHotkey*`, `kanata*`, `keymapper*`, `kmonad*`, `espanso*`, `logioptionsplus_agent`; PE ProductName "AutoHotkey"; Interception (`keyboard` in the keyboard class UpperFilters) | setup and `check` warnings (name-based; no API lists LL hooks) | AutoHotkey 2.0.19 installed, not running; no Interception |
| Scancode Map state | decode the registry value with our own key table (SharpKeys' MS-PL table is not copied); compare with journal, boot time, `state.json`, desired map | `scancode-map status`; SH6011 (desired ≠ active), SH6013 (no Cmd realized); tray `Inactive(RestartRequired)` | no map today |
| Input-language hotkeys | `HKCU\Keyboard Layout\Toggle` (`Language Hotkey`, `Layout Hotkey`, `Hotkey`) | SH6012; setup offers value 3 (none) + `SPI_SETLANGTOGGLE`, journaled | key absent: Left Alt+Shift and Ctrl+Shift active |
| Apple keyboard detection | `GetRawInputDeviceList` + `RIDI_DEVICENAME`, matched against `[keyboard.apple] detect` (USB `VID_05AC&PID_026C`; Bluetooth Classic `VID&0001004C_PID&026C`, vendor 0x004C) | setup proposes `apple` (the map applies to every keyboard regardless) | USB 05AC:026C present; BT Classic 004C:026C paired; BLE 05AC:022C ("Free3-R") is a separate device; G HUB virtual keyboard 046D:C232 |
| Apple drivers | Boot Camp KeyMagic filter, Magic Utilities | SH6003 (Fn invisible) | none: Fn and media keys invisible, F13–F19 usable |
| VirtualBox Host key | `GUI/Input/HostKeyCombination` in `VirtualBox.xml` | SH6014 in setup and `check` | not installed |
| Lock policy | `DisableLockWorkstation` in HKCU and HKLM `…\Policies\System` | SH6010; `HostFacts.lock_disabled` (makes `win+…+l` reachable) | not set; `Policies` is read-only for the user's token |
| Install and task health | AccessCheck of the install path; task exists, enabled, command, RunLevel, Priority, PT0S, LastTaskResult; `%ProgramData%\samehands` owner and DACL | `install` refuses insecure paths | — |
| Hook timeout | `HKCU\Control Panel\Desktop\LowLevelHooksTimeout` (warn below 300 ms) | doctor (M4) | unset |
| PrtScn and clipboard settings | `PrintScreenKeyForSnippingEnabled`; `EnableClipboardHistory` | doctor info (S02, U04) | PrtScn value unset (Win11 default: region snipping) |
| Config health | compile; sync-conflict copies, git markers, OneDrive placeholders (M5: multi-machine) | `check`, tray Error badge | — |

### 7.5 Hot reload and error surface

T0's watcher (directory, not file: editors save by rename) → about 250 ms debounce → T5 reads, parses (all syntax errors at once), validates and compiles. Success: `SetConfig`, copy to `last-good\`, clear the error state. Failure: a file with a syntax error keeps its last-good copy; type errors drop only the entry; settings-like tables fail per key (D32); the tray shows the Error badge with the first diagnostic (`samehands.toml:12:1 unknown action "edt.copy" (did you mean "edit.copy"?)`); the full list is in `samehands check`. An optional `requires = ">=x.y"` gates files written for a newer build (SH2006).

### 7.6 Logging

`tracing` + `tracing-appender` (lossy, non-blocking, daily JSON lines, 7 files) on T7; `SAMEHANDS_LOG` filter (default `info`). T1 never calls `tracing`; it pushes fixed-size `TraceRecord`s into a ring. The file layer drops target `Same Hands::keys` regardless of the filter (§8.5).

---

## 8. Safety and privacy

### 8.1 The M1 safety set (D25)

| Mechanism | Summary |
|---|---|
| **Panic chord** | default `[["ShiftLeft", "ShiftRight", "Escape"]]`, checked **first** in the callback on raw physical state (after the premap, so a remapped key keeps its physical name), in every run mode including Shadow and Paused. Escape is swallowed and replaced by a Mask tap, so Pinyin's lone-Shift toggle cannot fire. Press 1: hard release + rehook. Press 2 within 3 s (`window_ms`): toggle user pause. Every proper prefix must be harmless (no binding on a prefix). Configurable (1–4 keys; a single dedicated key such as F16 is allowed with SH9012; a single essential or modifier key is refused); removable only with `allow_no_panic_chord = true`, warned at every start |
| **Hard-release triggers** | §4.16 |
| **Supervisor slot ledger** | synthetic keys only; masked recovery key-ups; crash-loop stop (§4.16); K4 kill drill |
| **Watchdog** | passive Raw Input vs hook counts, ping/pong, latency, proactive rehooks, idle audit; no injected canary (§4.16) |
| **Scancode Map journal and undo** | journal before registry, plus a backup `.reg` written at the start of each apply cycle; `remove`/`uninstall` restore the original; `remove` refuses a map Same Hands has no record of writing unless `--force`; demotion to pass-through when the map is not loaded (§4.7) |
| **Recovery without Same Hands** | `C:\Program Files\samehands\restore-keyboard.cmd` (double-click; runs `restore-keyboard.ps1`, elevates through UAC): signals the daemon's stop event, ends and deletes the logon task `\samehands\samehandsd`, force-stops any `samehandsd` left after 5 s, imports the backup `.reg` (else the journal's original), restores the input-language hotkeys from `setup-journal.json`, logs to `%ProgramData%\samehands\restore-<time>.log` and asks for a Restart; it never touches the configuration. Exit 0 done, 1 in part, 2 map not restored. The emergency table is in the [guide](guide.md#if-the-keyboard-misbehaves) |
| **No lock-policy writes** | M1 never writes `DisableLockWorkstation` (D7) |
| **Guardrails** | SH9001–SH9012: panic chord present and reachable; generated map keeps Shift and never gives Cmd a Win scan; `unsafe_ok` acknowledgement for essential keys (§2.4) |
| **Privacy at creation** | §8.5 |

### 8.2 Invariants (property-tested)

The engine-relevant ones: every key the OS saw go down gets exactly one up (QA-I1); the OS-visible set is always `native_held ∪ materialized ∪ session.hold − suppressed` (QA-I2); **QA-I3′** no Win reaches the OS from a Cmd-role key while Active (also over random desired/active map pairs and random demotions); **QA-I3b′** no engine-made lone Alt; **QA-I3c** no engine-made lone Shift tap (IME-safe), while a physical lone Shift still reaches the OS; **QA-I3d′** no engine-made Alt+Shift or Ctrl+Shift press-and-release without an intervening key; `on_*` never panics or overflows `OutBuf` for any interleaving; output depends only on input; a native up is never passed while the engine still needs that OS key; **QA-I15** during engine-made text and script steps the OS-visible modifier set is exactly the step's own.

### 8.3 Manual recovery

If Same Hands is gone and the keyboard misbehaves: Left Cmd acting as Ctrl is the map (`reg delete "HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layout" /v "Scancode Map" /f` in an elevated prompt, then **Restart**); a stuck modifier is cleared by pressing and releasing it; the logon task is `\samehands\samehandsd` in Task Scheduler. The [guide](guide.md#if-the-keyboard-misbehaves) carries these steps.

### 8.4 Security rules for an elevated input process

- Binaries only in Program Files, and the task starts only those (§5.3).
- Elevated programs take the folders that they trust from the registry of the machine, not from the environment (only the user's own folders come from there, §5.4), run Windows' own tools by their full path, and load only the PowerShell modules that came with it.
- The worker writes only under `%ProgramData%\samehands\<user>\` (protected DACL, ownership taken if pre-created); user folders are written by Medium processes (§5.4, with one exception).
- Config is untrusted input: hardened reads (§5.5), per-entry spanned parsing in safe Rust, 1 MiB cap, property-tested; diagnostics never echo file text.
- No config-driven execution in M1 (no launch/open/run). A shortcut can type text and press keys, though, also into an elevated window, so a settings file from somebody else deserves the care of a script. From M2 every launch goes through Explorer (unelevated) and needs per-machine trust.
- The GuardianBlock is an unnamed mapping that only the worker gets.
- `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` first; no plugins, no DLLs from user paths.
- Closed-enum journal entries only, so a tampered journal can only toggle known settings.
- No crash reporter and no dumps of our own.
- From M2 the IPC rule: never give a client keystrokes it could not capture itself (viewer and recorder redact or refuse for windows above the client's integrity level).

### 8.5 Privacy

- **Never log typed text.** One `TraceRecord` type, built on the hook thread, stores text-class keys (no modifier, Shift only, Option only, AltGr) as a class (`Letter`, `Digit`, `Symbol`, `Space`); chords with Cmd/Control/Win or named keys are logged as chord shapes. Core key types have a redacting `Debug` and no `Display`. The file layer drops target `Same Hands::keys` regardless of `SAMEHANDS_LOG`.
- The in-memory flight recorder holds only redacted records, so dumps contain no typed text from it. Shadow-mode "would emit" logs use the same type.
- Export only on request: tray "Copy diagnostics" (redacted records to the clipboard). Nothing is uploaded.
- The settings app's Feedback page opens a new issue on GitHub in the user's browser. The link holds what the user wrote and one line about the computer (version, state, system, keyboard, shortcuts), which the page shows before. On Windows a link can have at most 2,081 characters, so a longer text goes to the clipboard.
- **No telemetry, no networking in the daemon**, proved in layers: per-binary dependency rule in `xtask graph`, cargo-deny bans (`reqwest`, `hyper`, `ureq`, `rustls`, `native-tls`, `openssl-sys`, `curl` …), and a PE import audit of `samehandsd.exe` (M4). A future update check lives in `samehands-update`, used only by the CLI and settings app.

---

## 9. Open-source readiness

### 9.1 Licence and provenance (D2)

- **Licence:** `MIT OR Apache-2.0` for code and built-in data (`LICENSE-MIT`, `LICENSE-APACHE`; workspace `license = "MIT OR Apache-2.0"`, `publish = false`).
- **Reference / test oracle only, never copied:** Kinto (GPL-2.0), Toshy (GPL-3.0), keymapper (GPL-3.0), kasparek-net (no licence), kanata (LGPL-3.0), SharpKeys tables (MS-PL).
- **May be borrowed from with attribution in `THIRD_PARTY_NOTICES`:** Karabiner KE-complex_modifications (Unlicense), PowerToys (MIT), ShortcutMapper (MIT), MacModeRemapper, Keyhac 2, KMonad, WinMacKeys, AltAppSwitcher (MIT), xoofx (Unlicense).
- **Data provenance:** every built-in row carries `source` URLs on an allow-listed domain (Apple: apple.com including support.apple.com and developer.apple.com; Microsoft: microsoft.com including support.microsoft.com and learn.microsoft.com; and an enumerated vendor list: support.google.com/chrome, code.visualstudio.com, wezterm.org, alacritty.org, mintty.github.io, support.mozilla.org, jetbrains.com, manual.raycast.com, virtualbox.org); titles and notes are our own wording. A check for this in CI (`cargo xtask provenance`) is planned; until then, reviews look at it. Facts are not copyrightable, prose is.
- **Third-party notices:** `scripts/package.ps1` writes `THIRD_PARTY_NOTICES.txt` from the dependency graph and puts it into the download. Planned: `cargo-auditable`, which embeds the dependency list in each binary.

### 9.2 Dependency policy (one `deny.toml`)

| Area | Policy |
|---|---|
| Licences allowed | MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0, Zlib, Unlicense, CC0-1.0, BSL-1.0 |
| Denied | the GPL family (GPL, LGPL, AGPL) and anything not allowed; MPL-2.0 only by a reviewed per-crate exception (none planned) |
| Targets evaluated | `[graph] targets = ["x86_64-pc-windows-msvc", "wasm32-unknown-unknown"]` only, so tray-icon's Linux-only `libappindicator` → `dirs` → `option-ext` (MPL-2.0) chain cannot fail the check; the workspace also uses tray-icon with `default-features = false` |
| Bans | networking crates in the daemon (also per binary in `xtask graph`); `wildcards = "deny"` with `allow-wildcard-paths` for private path deps; multiple versions warn (several `windows-sys` copies are expected) |
| Sources | crates.io only (unknown registries and git sources denied); exact version pins in `[workspace.dependencies]` |

`cargo xtask ci` runs fmt, clippy (`-D warnings`), the tests, a wasm32 build of core + config, `graph` (only `samehands-win` depends on `windows*`; core and config have no OS dependencies; no networking crates) and `docs-toml` (every fenced `toml` block in `docs/` loads through `samehands-config` without errors). Planned: cargo-deny with the policy above, a drift check of the key table, `catalog-lint` (no `all`-scope action can type a control character in a terminal; tests cover the built-in ones today) and `provenance`.

### 9.3 Repository documents

[README](../README.md), [CONTRIBUTING](../CONTRIBUTING.md) (how to build, how to test without touching the keyboard, clean-room rules), [SECURITY](../SECURITY.md) (what Same Hands does with the keys, every lasting change and how it is undone, private reports), [CODE_OF_CONDUCT](../CODE_OF_CONDUCT.md), [CHANGELOG](../CHANGELOG.md), both licences, and forms for issues and pull requests in `.github/`.

### 9.4 Code signing options (K24, M4)

| Option | Cost / eligibility | Publisher shown | Fit |
|---|---|---|---|
| Self-signed, trusted on the reference PC | free; non-exportable (TPM-backed) key; cert in LocalMachine Root (admin, explicit consent); documented removal | your CN, trusted only here | personal uiAccess phase (M3 decision) |
| Azure Artifact Signing | individuals must be in the US or Canada; Basic $9.99/month (5,000 signatures); short-lived certs, always RFC 3161 timestamps; CI via OIDC | your legal name | first public releases, if eligible |
| SignPath Foundation | free for OSS with an OSI licence for all components; needs an existing release and reputation; manual approval per release | "SignPath Foundation" | after v1 has users |
| MSIX / Store | uiAccess is a restricted capability; separate pipeline; no elevated logon-task equivalent | your publisher | deferred, not ruled out |

Unsigned or freshly signed hook + `SendInput` + elevated-autostart binaries may be flagged by Defender (keymapper's unsigned exe was flagged); releases are never packed or obfuscated and are submitted to Microsoft's WDSI portal. SmartScreen reputation builds per signing identity.

### 9.5 Installers and distribution

- **M1 (personal):** `samehands install` from `target\release` (§7.3).
- **M4 (OSS v1):** per-machine MSI built with **WiX v7** from our own `.wxs` (custom actions register/unregister the task and revert the journal); v7 requires explicit acceptance of the Open Source Maintenance Fee EULA (fee only above US$10k/yr revenue), a maintainer decision. Inno Setup 7 is the fallback.
- **winget:** `InstallerType: wix`, `Scope: machine`, submitted with `microsoft/winget-create`. winget is the update channel; there is never a silent auto-install of an elevated hook binary; an optional "notify me" check lives only in the settings app.
- **Release CI (M4):** tag-triggered; `cargo auditable build --release`; sign; zip + MSI; `SHA256SUMS`; GitHub artifact attestations; draft release behind a protected environment; winget PR. All actions pinned by commit SHA with `permissions: contents: read`.
- **macOS (M5+):** notarized `.app`, Homebrew cask, `SMAppService` login item.

### 9.6 Toolchain (D31)

`rust-toolchain.toml` pins Rust **1.99.0** (rustfmt, clippy; targets `x86_64-pc-windows-msvc` and `wasm32-unknown-unknown`); workspace edition 2024, `rust-version = "1.99"` (an application, no MSRV promise), `panic = "unwind"` in every profile; MSVC through **Visual Studio Build Tools 2026** (`Microsoft.VisualStudio.BuildTools` 18.x, VCTools workload) and rustup 1.29.1 (`Rustlang.Rustup`), both via winget. The exact install commands (which check first, since they may already be installed) are in `scripts/bootstrap.ps1`. CI: a private GitHub Actions Windows job running `cargo xtask ci` from M0.

---

## 10. Decision log

Each line states the decision; the reasoning is in the referenced section. "UD" = a decision of the project's first user.

| Id | Decision | Where |
|---|---|---|
| D1 | Own engine in Rust; keymapper, Kinto, Toshy, kanata are not wrapped (UD1). M0 front-loads spikes K1–K7 before engine code | §1.2 |
| D2 | Licence `MIT OR Apache-2.0`; no GPL-family dependency or copied data; reference-only and borrowable lists; one `deny.toml`; provenance-checked data | §9.1–9.2 |
| D3 | An active below-hook Scancode Map is an M1 prerequisite, **generated** from the keyboard profile; default one entry, Left Cmd E0 5B → Right Ctrl E0 1D; Restart to apply; live roles until then; K1 gates it | §4.7 |
| D4 | A real Windows key remains (UD5): `windows_key` (default `"MetaRight"`, an array, or `"none"`) gets the `win` role, native passthrough; `win+…` and `tap:win` bindable; a Win+…+L binding is refused unless `DisableLockWorkstation` is set | §4.6, §4.7.5 |
| D5 | Role policies derived per host: Cmd native (as Right Ctrl), Option native (`lazy` selectable), Control/Shift native, Win passthrough, Fn invisible; Active refused only when no Cmd-role key is realized (SH6013) | §4.6 |
| D6 | The inverse map is applied once, in the normalizer premap, from ground truth carried in `EngineConfig`; runtime demotion to pass-through on an impossible hardware scan | §4.5, §4.7.4 |
| D7 | No lock-policy writes in M1; `system.lock_screen` calls `LockWorkStation()`; PolicyToggle is M3 (hook-only path), or M1 if K1 fails | §4.7.6 |
| D8 | One compile pipeline; all lowering at compile time into one `Binding` vocabulary; runtime = table lookups plus `Call`s | §2.2, §4.8 |
| D9 | One TOML schema for built-in data and user files; CI loads every file under `data/` | config-spec |
| D10 | M1 config layer: spanned loading and diagnostics, logical-role triggers, semantic ids, catalog impls, scopes, `only`/`on.<os>`, precedence, sessions, hot reload, `check`/`explain`/`data dump`; translator, schema tooling, writes, trust M2 | config-spec |
| D11 | Two binaries: `samehandsd.exe` (supervisor + worker + tray, elevated logon task) and `samehands.exe` (offline CLI); no IPC in M1, and no launches except the settings window (as the user, not elevated) | §5.1 |
| D12 | The elevated worker writes only under `%ProgramData%\samehands\<user>\`; user folders are written by Medium processes; config root `%APPDATA%\samehands\`; hardened High-token reads | §5.4–5.5 |
| D13 | Full user control (UD6): every behaviour is a default in the same schema; only the listed guardrails are fixed | §2.4 |
| D14 | Extra shortcuts (UD7): ⇧⌘S = Save As; ⇧⌘V, ⌥⌘V and ⌥⌘←/→ are rows of the starter file that anyone can delete; ⌃⌘Space emoji; ⇧⌘4 = Win+Shift+S | §6.3 |
| D15 | UD3 encoding: ⌘Space = `launcher.open` with `on.windows` → `input.switch_language` (held Win+Space; Shift reverses); launcher unbound on Windows; Identity rule; passthrough rule P | §4.8 |
| D16 | Cross-OS storage: author once, derived forms never stored, `on.<os>` only on consent, no chained translation, no "Primary" modifier | §2.4 |
| D17 | Terminals: unlisted Cmd chords swallowed; `group:terminals` scoped safe impls (⌘C → Ctrl+Insert, ⌘V → Shift+Insert, others blocked) for every known terminal, those inside other apps too; Windows Terminal + PSReadLine in full; ⌘Z blocked in terminals | profiles |
| D18 | Key identity: one generated table from Chromium's BSD-3 data plus an overlay, CI-checked against Microsoft's table; layout matching for letters/digits | §4.5 |
| D19 | Roles carry sides; lookups are unsided (`RoleSet` index + `SideSet`) | §4.6 |
| D20 | Fallbacks are a 64-entry per-context table indexed by the held RoleSet, compiled from `[profile.unbound]` | §4.8 |
| D21 | Hook-path capacities (`Keys` ≤ 4, `Text` ≤ 16 units); longer outputs run as scripts via T3; text and scripts suppress every held modifier; `\n` = Enter tap | §4.9 |
| D22 | Held sessions are data (`alt_tab`, `win_space`, user-defined) | §4.10 |
| D23 | One atomic `Arc<EngineConfig>` bundle per `SetConfig`, applied immediately; focus changes signalled separately | §4.14 |
| D24 | One context struct (`AppFacts`), one context thread, one hidden window, one Raw Input registration | §4.13 |
| D25 | M1 safety set: panic chord, hard release, slot ledger, watchdog without canary, map journal/undo, privacy, no lock-policy writes | §8.1 |
| D26 | Notices: balloons and TaskDialogs from the elevated daemon; toasts only from a Medium app (M2) | §5.7 |
| D27 | PowerToys KBM: Shadow while enabled; manual disable in M1; importer and auto-disable M4; KBM off during K1/K3 | §4.17 |
| D28 | Games: group `games` mode `off` (unhook); remote: group `remote` mode `raw`; VirtualBox Host-key caveat | §4.13 |
| D29 | F17/F18 = volume remaps; F19 = VK_SLEEP sent after release; builtin sleep only if K7 fails | §6.3 |
| D30 | Screenshots by Snipping Tool keystrokes in M1; own capture M2 or later | §6.3 |
| D31 | Toolchain: Rust 1.99.0, edition 2024, `panic = "unwind"`, VS Build Tools 2026 | §9.6 |
| D32 | Fail-closed diagnostics: syntax error rejects a file (last-good kept), type error drops an entry, unknown keys in bindings disable the entry; settings-like tables fail per key; `version = 1`, optional `requires` | §7.5 |
| D33 | Tests owned by the quality plan: stream DSL, hand-written expected CSV, invariants QA-I1…QA-I15 | §8 |
| D34 | One action-id registry (`data/catalog/actions/*.toml`); ids are public API (aliases for renames); `builtin` names come from one table (`Call::BUILTINS`), and the builtin of every impl, bound or not, is checked (SH3012) | §6.2 |
| D35 | Precedence: what the user set wins; a user global binding beats every built-in row except `protect` rows | config-spec |
| D36 | Run modes: engine `Active \| Shadow \| Paused { user, restart_required }`; shell adds `Inactive(…)` and `Faulted`; context modes `active \| raw \| off` | §5.6 |
| D37 | Explorer and desktop/taskbar ⌘D and ⌘Q are built-in `block` rows with `protect = true` | §6.3 |
| D38 | Every configuration is valid input for every milestone: M2–M5 keys (`on.macos`, `send = "macos:…"`, `impl.macos`, `menu`, `launch` …) are parsed and preserved in M1, so nothing migrates | §2.4 |
| D39 | Mac alignment (UD9): the app window operations (⌘Q, ⌥⌘W, ⌘H, ⌥⌘H, ⌥⌘M, ⌘\`) are stateless M1 `Call::App` builtins on the front app (exe + AUMID; File Explorer as Finder); the Emacs Control rows ship in M1 (the deleting ones and B18 off), with a literal Control in group `literal-control`; Finder conventions, ⌘, in browsers | §6.2, §6.3 |

---

## 11. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| **K1 fails** (map not applied over Bluetooth, injected Win chords break, Right Ctrl mishandled by apps) | the hook-only path (lazy Cmd, PolicyToggle, mouse hook) moves into M1: more code, a security-flagged registry value (`DisableLockWorkstation`, Splunk T1112), keymapper #301 phantom Win | K1 runs first in M0; the hook-only design is already specified (§4.7.6) |
| **Stuck or leaked modifiers** (the top reason users abandon remappers) | lost trust, Ctrl+letter accidents | latching, re-derived visible state, echo barrier, hard-release triggers, slot ledger, idle audit, panic chord; proptests over random interleavings; K4 kill drill; 14-day exit criterion |
| **Echo-barrier assumption** (rests on Raymond Chen's description of the raw input thread) | app-level reordering under foreign hooks | K2 verifies order at a test window, including with a hook installed before ours; adaptive lost-echo write-off |
| **The map is global and reboot-bound** | affects G HUB's virtual keyboard and any other keyboard (its Right Ctrl reads as Cmd); Fast Startup shutdowns may not apply it; remote sessions see Right Ctrl | demotion to pass-through with a "Restart, not Shut down" balloon; journal and undo; README recovery steps |
| **VirtualBox Host key = Right Ctrl** | ⌘R/⌘Q/⌘H act on the VM | SH6014 in setup and check; user docs |
| **IME and input-language interplay** (Pinyin lone Shift, Ctrl+., Ctrl+Space; Left Alt+Shift and Ctrl+Shift hotkeys) | accidental language or mode switches | mask cases 4–6; explicit ⌘. binding; setup offers to turn hotkeys off; K3 with Pinyin in Chinese mode |
| **Elevated process attack surface** (reads a user-writable config, writes state) | local privilege escalation or disclosure bugs | Program Files + AccessCheck, ProgramData ownership and DACL, write rule, hardened reads, no launches in M1, closed-enum journal, private namespace, safe-Rust parser fuzzed |
| **Antivirus / SmartScreen** flags an unsigned elevated hook binary | blocked installs, scary warnings | never pack; WDSI submissions; signing in M4 (K24) |
| **Hook-order fights** with tools that install hooks later (KBM, AutoHotkey, RDP clients) | intermittent double remapping or loss | Shadow while KBM is enabled; name-based detection; proactive rehook after remote contexts; no periodic rehook |
| **Shell-hotkey injection** is guaranteed only for accessibility apps | a Windows update could ignore injected Win+Shift+S etc. | K1/K7 regression checks; API fallbacks where they exist |
| **Approximations surprise** (⌘Q/⌘H act on every window of the front app; ⌘Q in Chrome, Edge, Brave or VS Code makes the next start restore only the last window; ⌘⌫ in Explorer's address bar) | wrong windows closed or minimized; windows not restored | the app is the exe **and** its AUMID, so a PWA or a browser profile with its own taskbar id is its own app; consoles and shared hosts are never treated as one app, and consoles are never closed; `explain` prints the impl's fidelity; save prompts kept (`SC_CLOSE`, never terminate); Firefox gets its own Quit (Ctrl+Shift+Q); the M2 `QuitApp` job uses the apps' own exit |
| **Terminals that are not recognised** (JetBrains, Zed, a terminal in a web page) | ⌘C with no selection may send SIGINT there | documented gap, also on the settings app's Terminals page; those built on xterm.js can be added there with a click into them |
| **Anti-cheat** objects to an elevated hooking process even while unhooked | game bans in the worst case | `games` mode `off`; tray Pause; documented |
| **windows-rs churn** (0.100 support crates published; `windows`/`windows-sys` may follow) | API renames | exact pins; all FFI inside `samehands-win` |
| **Privacy classification** on non-US layouts or IME composition | characters in logs | class-only records; tests across layouts including Pinyin; dumps never bundled |
| **Scope of an own engine** (UD1) | schedule | spike-first M0, narrow M1 row set, one keyboard profile, no GUI until M2 |

---

## 12. Glossary

| Term | Meaning |
|---|---|
| Role | logical modifier: Cmd, Option, Control, Shift, Fn, Win (the Windows-key role) |
| Live role / applied role | the role a key has *now*: its desired role if the active map already realizes it, else the role implied by what it produces under the active map |
| Below-hook map | the generated Scancode Map; acts before any hook, at boot |
| Premap | the normalizer's inverse of the *active* map: `os_key` back to the physical key |
| `key` / `os_key` | the physical key the user pressed / the key Windows believes is down |
| Native / Lazy | a role whose key reaches the OS as its own modifier / a role whose key is swallowed until a chord resolves |
| Identity | a binding whose output equals the physical chord with only Native roles: the events pass untouched |
| Rule P | passthrough with a lazy role held re-creates the lazy modifier (`Materialize`) |
| Slot policy | what an unbound chord does per role slot (`translate`, `passthrough`, `block`, `materialize`) |
| Suppress/restore | release a held native modifier, emit the output, press it again (only if still held) |
| Mask | vkE8 down/up before a bare Alt/Win/Shift release so no Start, menu bar or IME toggle fires |
| Session | a held-modifier emulation (held Alt for ⌘Tab, held Win for ⌘Space) |
| Echo barrier | a physical event passes natively only after all earlier injected events have echoed back |
| Demotion | switching to pass-through when the hook sees a hardware scan the active map rules out |
| HostFacts | the facts the compiler takes from the host: active map, map state, lock policy |
| Shadow | run mode that logs what Same Hands would do and passes everything |
