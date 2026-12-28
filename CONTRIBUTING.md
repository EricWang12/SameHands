# Contributing

Bug reports, ideas and pull requests are welcome. For something big, such as work towards the Mac or Ubuntu version, please open an [issue](../../issues) first, so that we agree on the way before you spend time on it.

A security problem goes through [SECURITY.md](SECURITY.md), not through a public issue.

## Build it

On Windows 11 you need Rust (the version is in `rust-toolchain.toml`) and the Visual Studio Build Tools with the C++ workload. `scripts/bootstrap.ps1` checks for them. On Ubuntu 24.04 or newer: `sudo apt install build-essential rustup`. For the Mac there is [a page of its own](docs/mac.md).

```powershell
cargo build
```

Run every check that CI runs:

```powershell
cargo xtask ci
```

## Try it without touching your keyboard

- **The window:** this opens it with a pretend PC. No button changes Windows.

  ```powershell
  cargo run -p samehands-settings --example demo
  ```

  `-- --system linux` or `-- --system macos` shows it as it is there.

- **The shortcuts:** the tests in `crates/samehands-testkit/tests` press pretend keys and compare what Windows would receive.
- **Everything, for real:** the [sandbox kit](qa/sandbox/README.md) installs Same Hands in a disposable Windows, presses real keys and tries every way back. The [test machines](qa/ubuntu/README.md) do the same with Ubuntu.

Please do not test changes to installing, removing or the keyboard map on your own PC first. A mistake there can leave you without a working keyboard.

## Where things are

| Folder | What is in it |
|---|---|
| `data/` | the shortcuts, apps and keyboards, as TOML |
| `crates/samehands-core` | decides what a key press becomes; knows no operating system |
| `crates/samehands-config` | reads the settings and the built-in data |
| `crates/samehands-win`, `-linux`, `-mac` | one for each system: nothing else talks to it, and only these are shipped with `unsafe` code |
| `crates/samehands-host` | what the programs share on all three |
| `crates/samehands-daemon`, `-cli`, `-settings` | the three programs |
| `crates/samehands-testkit`, `-e2e` | tools for tests |
| `docs/` | the [guide](docs/guide.md), the [design](docs/design.md), [what differs between the systems](docs/platforms.md) and the [settings file](docs/config-spec.md) |
| `scripts/`, `packaging/`, `qa/` | packing a release, getting the keyboard back, tests in a real Windows and a real Ubuntu |

## Change or add a shortcut

1. Mac shortcuts are in `data/profiles/mac.toml`, one line each. What an action does on each system, and in which apps it differs, is in `data/catalog/actions/`. What is written for Windows counts on Ubuntu too, [unless it needs the Windows key](docs/platforms.md#one-rule-for-the-data).
2. Give the line a `source`: a page by Apple, Microsoft or the maker of the app that documents the shortcut.
3. Add a test in `crates/samehands-testkit/tests` that presses the keys.
4. Update the row in [docs/profiles/mac-on-windows.md](docs/profiles/mac-on-windows.md).

If something is wrong in many apps, look for one rule that fixes all of them before adding a rule per app.

## Rules

- **Do not copy from projects under the GPL** or without a license, such as Kinto, Toshy, keymapper or kanata: no code, no tables, no settings files.
- **Nothing goes online,** and typed text never reaches a log. `cargo xtask graph` refuses networking crates.
- **`unsafe` stays in `samehands-win`, `-linux` and `-mac`** (and in the test driver), each block with a `SAFETY` comment.
- **Tests come with the change.** A fixed bug gets a test that failed before.
- Changes that users notice get a line in [CHANGELOG.md](CHANGELOG.md).

## License

Same Hands is under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as the user prefers. Unless you say otherwise, what you contribute is under the same two licenses, without further terms.

Please be kind: the [code of conduct](CODE_OF_CONDUCT.md) applies everywhere in this project.
