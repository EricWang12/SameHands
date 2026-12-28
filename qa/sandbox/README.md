# Windows Sandbox test kit

Same Hands changes how the keyboard works: it writes a Scancode Map under `HKLM`, registers an elevated logon task, installs to `C:\Program Files\samehands` and turns Windows' input-language hotkeys off. A mistake there can leave a PC with a keyboard that misbehaves. This kit runs all of that, and every way back to a normal keyboard, inside **Windows Sandbox**: a disposable copy of Windows that is discarded when it closes. Your PC is never touched.

One run builds the real binaries, starts a sandbox, installs Same Hands there, drives real keystrokes through the real Windows input stack, uninstalls, restores and checks that the sandbox ends exactly where it started. You get a pass/fail list with evidence for every step.

## Files

| File | Runs on | What it does |
|---|---|---|
| `run-sandbox-tests.ps1` | your PC | builds, stages, writes the `.wsb` configuration, starts the sandbox, waits, prints the summary |
| `inside.ps1` | the sandbox only | runs the checks, writes the results, shuts the sandbox down |
| `check-kit.ps1` | anywhere | static self-check of the kit (parser, encoding, unit tests of the helpers, a dry run); safe on your PC |
| `.stage/` | generated, git-ignored | the binaries and scripts the sandbox sees, read-only |
| `results/<yyyyMMdd-HHmmss>/` | generated, git-ignored | one folder per run |

The checks also run on GitHub for every pull request (the job `install` in `.github/workflows/ci.yml`), without a sandbox: the computer there is made for one job and deleted after it.

## Safety interlocks

- **Nothing runs on your PC except the build.** `run-sandbox-tests.ps1` runs `cargo`, writes under `qa\sandbox\` and starts Windows Sandbox. It never writes the registry, never creates tasks, never installs anything and never enables Windows features; it only prints how to turn Windows Sandbox on. It refuses to run inside the sandbox.
- **`inside.ps1` refuses to run on a computer that is kept.** It checks that both `%USERNAME%` and the process token are `WDAGUtilityAccount` (the sandbox's account), or that the computer is one of GitHub Actions (`runneradmin`, `GITHUB_ACTIONS=true` and `RUNNER_ENVIRONMENT=github-hosted`), before it does anything, and exits 2 otherwise.
- **The end-to-end driver has its own lock.** `samehands-e2e.exe` refuses (exit 2) unless the same holds and `SAMEHANDS_E2E_SANDBOX=1`. `inside.ps1` sets that variable only in the environment of the driver's process.
- **The test daemon is never installed.** `samehandsd-e2e.exe` (samehandsd built with the `e2e` cargo feature, which treats tagged injected input as physical) is staged for the driver only. Check C11 fails if any `*e2e*` file lands in Program Files, and checks that the installed `samehandsd.exe` is byte-identical to the normal release build.
- **The sandbox is locked down.** Networking, vGPU, audio and video input, clipboard and printer redirection are disabled. The stage is mapped read-only; only the run's results folder is writable.
- **Nothing persists.** At the end `inside.ps1` shuts the sandbox down, which discards it (unless `-KeepOpen`). Closing the sandbox window at any time does the same.

## Turn on Windows Sandbox (once)

Windows Sandbox needs Windows 11 Pro, Enterprise or Education (the reference PC runs Windows 11 Pro) and virtualization enabled in the firmware.

1. Settings ▸ System ▸ Optional features ▸ **More Windows features** ▸ tick **Windows Sandbox** ▸ OK, or, in an elevated PowerShell:
   ```powershell
   Enable-WindowsOptionalFeature -Online -FeatureName Containers-DisposableClientVM -All
   ```
2. **Restart** (Start ▸ Power ▸ Restart).

Until then `run-sandbox-tests.ps1` prints these steps and exits 3. It never turns the feature on for you.

## Run it

From the repository root, in PowerShell 7 or Windows PowerShell 5.1:

```powershell
.\qa\sandbox\run-sandbox-tests.ps1             # build, test, close the sandbox
.\qa\sandbox\run-sandbox-tests.ps1 -KeepOpen   # leave the sandbox open afterwards for manual tests
.\qa\sandbox\run-sandbox-tests.ps1 -SkipBuild  # reuse the last build
.\qa\sandbox\check-kit.ps1                     # static self-check, safe on your PC
```

If PowerShell refuses to run scripts, start it for this one run with `pwsh -ExecutionPolicy Bypass -File .\qa\sandbox\run-sandbox-tests.ps1` (or `powershell -ExecutionPolicy Bypass -File …`).

A run takes about 10 to 20 minutes: the first build several minutes, the sandbox about a minute to start, the checks a few minutes, the end-to-end driver the rest. While it runs, **do not type or click inside the sandbox window**: the driver sends input to its own windows there. Your PC's keyboard is unaffected; the sandbox only receives keys while its window has focus.

| Parameter | Default | Meaning |
|---|---|---|
| `-TimeoutMinutes` | 30 | overall limit, from launch to `done.json` |
| `-StartTimeoutMinutes` | 10 | how long the sandbox may take to start `inside.ps1` |
| `-StallMinutes` | 5 | give up when `inside.ps1`'s heartbeat stops changing (the sandbox was closed or hangs) |
| `-E2ETimeoutMinutes` | 15 | limit for the end-to-end driver inside the sandbox |
| `-MemoryInMB` | 4096 | memory for the sandbox |
| `-KeepOpen` | off | do not shut the sandbox down at the end |
| `-SkipBuild` | off | stage the binaries already in `target\release` and `target\e2e\release` |
| `-DryRun` | off | build nothing, stage nothing, start nothing: write and validate the `.wsb` and print the plan (works without Windows Sandbox) |
| `-ResultsRoot` | `qa\sandbox\results` | where the per-run folders go |

The build runs, from the repository root (so `rust-toolchain.toml` picks Rust 1.99.0):

```powershell
cargo build --release -p samehands-cli -p samehands-daemon
cargo build --release -p samehands-daemon --features e2e --target-dir target/e2e
cargo build --release -p samehands-e2e --target-dir target/e2e
```

and stages `bin\samehands.exe`, `bin\samehandsd.exe` (from `target\release`), `bin\samehandsd-e2e.exe`, `bin\samehands-e2e.exe` (from `target\e2e\release`), `scripts\restore-keyboard.ps1` and `.cmd`, `expected\starter.toml`, `inside.ps1` and a `manifest.json` with the SHA-256 of every file and the commit. `inside.ps1` copies the stage to `C:\samehands-run` in the sandbox and verifies every hash before it starts.

### Exit codes of `run-sandbox-tests.ps1`

| Code | Meaning |
|---|---|
| 0 | every check passed |
| 1 | at least one check failed, or the run was aborted (see the summary) |
| 2 | refused (run inside the sandbox), or a build or staging error |
| 3 | Windows Sandbox is not available (instructions printed) |
| 4 | the sandbox did not start, stopped responding, or timed out |

## Read the results

Each run gets `qa\sandbox\results\<yyyyMMdd-HHmmss>\`:

| File | Contents |
|---|---|
| `summary.md` | start here: verdict, failed checks with their evidence, a table of every check, then the evidence of every kit check |
| `summary.json` | the same, machine-readable: `result`, `passed`, `failed`, `skipped`, `aborted`, `e2e`, `checks[]` with `suite`, `id`, `name`, `status`, `ok`, `seconds`, `evidence[]` |
| `done.json` | written last; its presence means the run finished (`ok`, counts, `aborted`) |
| `progress.log` | one line per check as it completes (the host prints these live) |
| `inside.log` | the timeline: every command, its exit code and duration |
| `logs\NNN-<label>.out.txt`, `.err.txt` | the complete output of every command, numbered in the order they ran; `restore-*.log` from the restore script |
| `e2e\e2e-report.md`, `.json` | the end-to-end driver's own report |
| `state\<point>\` | copies of `%ProgramData%\samehands`, `%LOCALAPPDATA%\samehands` and `%APPDATA%\samehands` after the driver, before the purge and at the end (daemon logs, journals, configuration) |
| `samehands-sandbox.wsb` | the exact sandbox configuration used |
| `started.json`, `heartbeat.txt` | liveness signals for the host |

A check is `pass`, `fail` or `skip`. Every assertion inside a check is listed as `ok` or `FAIL` with the observed value, and every command shows its exit code and the first lines of its output. A `skip` says which earlier check it needed. If the sandbox does not start from a clean baseline (B01) or the stage is damaged (S00), the run aborts and everything else is skipped. If a cycle leaves the sandbox away from the baseline, an extra failed check `X-<next>` lists the differences and the kit forces the sandbox back to the baseline, so one failure does not cascade into every later check. The driver's checks are folded in as `E2E-001`, `E2E-002`, … with suite `e2e:<suite>`.

## What it covers

| Id | Check |
|---|---|
| S00 | the sandbox account, elevation, 64-bit PowerShell; the stage copied and every SHA-256 verified |
| B01 | baseline: no Scancode Map, no task `\samehands\samehandsd`, no `C:\Program Files\samehands`, no Same Hands process, no configuration or journal yet; records every value of `HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layout` and `HKCU\Keyboard Layout\Toggle` |
| C01 | built-in data only: `samehands check --assume-map active` exits 0, and plain `check` reports no error except SH6013 ("the Cmd keys are not active yet": the map only becomes active after a Restart, which a sandbox never gets) |
| C02 | `samehands explain` exits 0 (`cmd+c`; `opt+cmd+left` in Notepad; `cmd+q` in File Explorer) |
| C03, C04 | `setup` writes the starter (byte-identical to `crates\samehands-cli\src\starter.toml`) and nothing in the registry; a second `setup` leaves an edited file alone |
| C05 | the same two `check` runs as C01, with the starter |
| C06, C07 | `setup --disable-input-hotkeys` sets the three Toggle values to `3` and journals them; `setup --undo` restores every Toggle value exactly; a second undo changes nothing |
| C08 | `scancode-map apply` writes exactly `00000000 00000000 02000000 1DE05BE0 00000000` (REG_BINARY), `journal.json` (original null, applied = those bytes) and `scancode-map-original.reg` (UTF-16LE with BOM, CRLF, regedit header and key, `"Scancode Map"=-`), and mentions the `.reg` |
| C09 | `apply` again changes nothing and leaves the backup `.reg` alone |
| C10 | `scancode-map status` says the map waits for a Restart; `samehands status` exits 0 |
| C11 | `install` copies `samehands.exe`, `samehandsd.exe`, `restore-keyboard.ps1` and `.cmd` (CRLF) to Program Files, byte-identical to the stage, no e2e binary; registers the task (runs the installed daemon, highest privileges); samehandsd runs from Program Files within 10 s; the output points to `restore-keyboard.cmd` |
| C12–C14 | `stop` (samehandsd gone within 10 s, task kept), `start` (running again within 10 s), `stop` again |
| E01 | `samehands-e2e.exe run --bin C:\samehands-run\bin --out … --suite input,windows,safety,recovery`: exit 0, a report with passing checks and none failed, no Same Hands process left behind; every driver check folded in |
| U01 | `uninstall`: task and Program Files gone, no process, both registry keys exactly at the baseline, your configuration kept |
| U02 | `turn-on`, as the app does it, from a folder like the download, with `ProgramFiles`, `ProgramData`, `SystemDrive` and `USERNAME` pointing elsewhere: everything still goes to the right places, the Start menu opens the app, other accounts cannot read the logs. Then the installed `samehands.exe uninstall`: only that program is left, under another name, and Windows deletes it and the folder at the restart |
| U03 | `turn-on` when the installation cannot work: the map it wrote goes again and nothing waits for a restart. If another tool had written the same map before, that one stays |
| F01 | a foreign map (Caps Lock → Left Ctrl, `… 1D003A00 …`): `apply` writes both entries, journals and backs up the foreign bytes; `uninstall` restores them byte for byte |
| F02 | without a journal, `scancode-map remove` refuses (nonzero exit, points to `--force`) and leaves a foreign map alone; `remove --force` deletes it |
| R01 | `apply` + `install` + hotkeys off, then the installed `restore-keyboard.ps1 -NonInteractive -User … -LocalAppData …`: exit 0, samehandsd gone, task gone, map and Toggle values back at the baseline, a restore log written, told to Restart |
| R02 | `uninstall` after the restore script removes the files and leaves the registry at the baseline |
| G01 | `apply`, then `reg import` of the backup `.reg` (what double-clicking it does): back at the baseline |
| G02 | `uninstall --purge` after that keeps the registry at the baseline and removes `%ProgramData%\samehands\<user>` |
| Z01 | end state equals the baseline; lists what stays by design (your configuration, journals, logs) |

What the end-to-end driver covers (see `crates/samehands-e2e`): the golden key scenarios through the real hook and injector (`input`), ⌘\`, ⌘H, ⌥⌘H, ⌥⌘W and ⌘Q on real Notepad and File Explorer windows (`windows`; ⌥⌘M has no check yet), that ⌘⌦, ⌃D and ⌃K delete nothing in File Explorer while ⌘⌫ deletes exactly the selected file (`safety`), and that killing the worker during ⌘Tab leaves no key down while the supervisor restarts it, plus the panic chord (`recovery`).

## What it cannot cover

These stay hardware spikes **K1–K8** to run by hand on the reference PC:

- **The physical Apple keyboard** (05AC:026C). The sandbox sees a virtual keyboard, and the driver injects keys with `SendInput`, so the keyboard's own scan codes, F13–F19, the keypad and media keys are not exercised (K1, K7).
- **USB versus Bluetooth.** No real device reaches the sandbox (K1 steps 1–2).
- **The Scancode Map below the hook after a real Restart.** The sandbox cannot restart (that would discard it), so the map is never loaded by Windows there. The kit checks the bytes written, the journal, the backup and every restore path; the test daemon assumes the map is active (`--e2e-input`). Whether Windows really turns Left ⌘ into Right Ctrl, Fast Startup after Shut down, and the "Restart required" demotion stay K1 (steps 4, 8–11).
- **Microsoft Pinyin and input-language switching on your PC** (K3). The sandbox has the en-US layout only and no network to add languages; ⌘Space and the Toggle hotkeys are checked only as registry values.
- **Everything else that needs the reference PC:** the logon trigger itself (the sandbox never signs out and in), the tray and its balloons from the elevated task, UIPI with your elevated apps and Defender's view of the unsigned binaries (K6); latency on real hardware (K2); foreground rights for ⌘\` with your apps (K8); the kill drill with your real workload (K4, which the `recovery` suite approximates); PowerToys Keyboard Manager coexistence.

## Manual testing with `-KeepOpen`

With `-KeepOpen` the sandbox stays open after the checks, back at the baseline. The binaries are in `C:\samehands-run\bin` and the restore scripts in `C:\samehands-run\scripts`. In the sandbox's elevated PowerShell you can, for example:

```powershell
cd C:\samehands-run\bin
.\samehands.exe scancode-map apply
.\samehands.exe install
# try the tray, then the double-click path:
& 'C:\Program Files\samehands\restore-keyboard.cmd'
```

Closing the sandbox window discards everything.

## Troubleshooting

- **Exit 3:** turn Windows Sandbox on (above) and Restart.
- **Exit 4, "did not start":** virtualization may be off in the firmware, or another sandbox is open (Windows runs one at a time). Close it and run again.
- **Exit 4, "has not reported":** the sandbox window was closed or the guest hangs; `inside.log` in the results folder shows the last step.
- **Exit 2 while staging:** a file is missing, typically `samehands-e2e.exe` or `scripts\restore-keyboard.ps1` on a branch without them; the message lists the missing paths.
- **To rerun:** start a new run. `inside.ps1` expects a fresh sandbox (B01) and aborts in one that has already run the kit.
