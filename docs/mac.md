# Working on the Mac version

Windows shortcuts on a Mac. This is a template: all of it is written, it compiles, and what needs no Mac is tested. **Nobody has run it on a Mac yet.** This page is for whoever does that first.

## Do not lock yourself out

Same Hands puts an *event tap* between the keyboard and everything else, the mouse buttons too. So before you start it:

- **Never take its permission away while it runs.** Developers report that macOS can then stop taking any key or click until you force a restart ([forum](https://developer.apple.com/forums/thread/844416)). Turn Same Hands off first.
- **Have a second way in.** Turn on Remote Login and keep an ssh session open. `pkill samehandsd` gives the keyboard back.
- **Begin with a time limit.** `samehandsd --for 60` ends by itself after a minute.

Both Shift keys and Esc let go of every key. Twice within three seconds pauses Same Hands, and twice more resumes it.

## Build it

With Apple's command line tools and [rustup](https://rustup.rs):

```sh
cargo test --workspace
packaging/mac/build-app.sh                        # makes "target/package/Same Hands.app"
cd "target/package/Same Hands.app/Contents/MacOS" # samehandsd, samehands and the window
```

macOS remembers a permission by the signature of the app. Without a certificate every build is another app and has to be allowed again; `tccutil reset Accessibility io.github.samehands` clears the old entry. A certificate of your own avoids that: Keychain Access > Certificate Assistant > Create a Certificate, *Self-Signed Root* for *Code Signing*, then `packaging/mac/build-app.sh "its name"`.

The permission is System Settings > Privacy & Security > Accessibility. On macOS 27.3 and newer, developers report that it moved to *System & App Protection Override*, that macOS no longer asks, and that only *Override System Protections* gives an app the keys ([forum](https://developer.apple.com/forums/thread/860768)). A program started in a terminal uses the permission of the terminal.

**No Mac at hand?** The job `mac` in `.github/workflows/ci.yml` does all this on a Mac at GitHub and runs the self-test, step 1 below. The shell there [has the permission](https://raw.githubusercontent.com/actions/runner-images/main/images/macos/scripts/build/configure-tccdb-macos.sh); whether our program gets it from the shell is still open.

## What to check, in this order

Each line needs the ones before it.

| | Do this | It should | If not, look at |
|---|---|---|---|
| 1 | `./samehandsd --self-test` | say `ok` six times. It presses keys that do not exist and catches them again before an app gets them | `sys.rs`: the tap, posting, the flags |
| 2 | `./samehandsd --for 60`, then in TextEdit: Ctrl+C, Ctrl+V, Home, End, Ctrl+→, Shift+Home, a held letter, fast typing | do what Windows does | `Program::is_key` in `worker.rs`: we take events with sender 0 for those of a keyboard |
| 3 | Alt+Tab, held and with Shift; the Windows key alone; Win+Tab; Win+Ctrl+←; Win+D; Win+Shift+S; Win+L | switch apps, open the search, Mission Control, the next space, the desktop, a screenshot, the lock screen | macOS may look for its own shortcuts before our events come by: then `CGEventPost` instead of the answer of the tap |
| 4 | In Terminal, `sleep 100` and Ctrl+C; then Ctrl+Shift+C on selected text | stop it; copy | `watch_front`: is the app in front known in time? |
| 5 | Ctrl+click, Ctrl+wheel, Shift+click | be ⌘-click, zoom, select | `mouse` in `translate.rs` |
| 6 | Copy the app to Applications, open it, *Open Settings…*, allow it | say *On* a second later, without a restart | `setup.rs`. Which name is on the list, *Same Hands* or *samehandsd*? If it is the second, the engine needs a small app of its own inside ours |
| 7 | Log out and in; a new build with the same certificate | still be on | the launch agent in `setup.rs` |
| 8 | In the window: change a shortcut by pressing it | show the keys as Windows writes them (Ctrl+Shift+K), and no other app reacts. Saved, they work | `record.rs` |
| 9 | Password fields, the lock screen, sleep, another user, a second keyboard | leave no key down, and work afterwards | `Held::missed` in `event.rs`; other programs get no keys during secure input |
| 10 | Caps Lock; a Chinese or Japanese input method; a keyboard from Japan or Europe | type as before | `event.rs`, `KEYBOARD` in `sys.rs` |
| 11 | A Windows keyboard with `keyboard = "pc"`; Mac shortcuts on a Mac with it | put the keys in their places | `Places` in `samehands-core` |
| 12 | With ssh open: take the permission away while it runs | give the keyboard back within a second | `see_to_the_tap` in `worker.rs` |

Who has no hands on that Mac can let a program press the keys. The engine ignores those, except with `--any-source`:

```sh
./samehandsd --for 60 --any-source &
osascript -e 'tell application "System Events" to key code 8 using control down'   # Ctrl+C
```

`samehands status` says how it is, `samehands explain ctrl+c --bundle com.apple.Terminal` which rule wins, and the log is `~/Library/Logs/samehands.log`. The settings are in `~/Library/Application Support/samehands`.

## What is where

| File in `crates/samehands-mac/src` | |
|---|---|
| `sys.rs` | everything that calls macOS, and all `unsafe` code. Compiled only for a Mac, tested by nobody |
| `worker.rs` | the engine program: permission, tap, settings, the app in front |
| `selftest.rs` | step 1 above |
| `event.rs`, `translate.rs`, `hands.rs`, `line.rs` | what becomes of a key. Pure, with tests that run everywhere: `cargo test -p samehands-mac` |
| `record.rs` | the shortcut recorder of the window |
| `setup.rs`, `status.rs`, `paths.rs` | on and off, what the engine tells the window, the folders |

The shortcuts are in `data/profiles/win.toml`, and what each action is on a Mac in `data/catalog/actions`. `crates/samehands-testkit/tests/mac.rs` says what should come out.

From another system you can check that it still compiles, and look at the window with a pretend Mac behind it:

```sh
rustup target add aarch64-apple-darwin
cargo clippy --target aarch64-apple-darwin -p samehands-mac -p samehands-daemon -p samehands-cli -p samehands-settings
cargo run -p samehands-settings --example demo -- --system macos
```

## What is missing

- **Tiling windows** (Win+← and →, Win+↑). A program cannot press Fn+Control+← for it: that switches spaces instead ([forum](https://developer.apple.com/forums/thread/766200)). It needs the Accessibility API, which can move windows.
- **Play, next and previous** as a shortcut's result; volume and mute work as keys.
- **Your own changes** to the Mac's shortcuts in System Settings. Same Hands sends the ones a new Mac has.
- **Caps Lock as another key.** macOS only tells that it went on or off, so `CapsLock = "Escape"` in the settings does nothing. The Mac can do it itself: System Settings > Keyboard > Keyboard Shortcuts > Modifier Keys.
- **Terminals inside other apps**, such as the one in VS Code. Nothing tells them from the rest of the window yet.
- **A menu bar icon**, and a signed and notarized download.

## Read before you change the tap

- [Event tap callbacks](https://developer.apple.com/documentation/coregraphics/cgeventtapcallback) and [posting from inside one](https://developer.apple.com/documentation/coregraphics/cgevent/tappostevent(_:)): what is posted there comes *before* the event that is being answered, and only later taps see it.
- [Which program gets the permission](https://developer.apple.com/forums/thread/758554): programs belong in an app, and helpers are started by launchd or `NSWorkspace`.
- [Signing for development](https://raw.githubusercontent.com/jackielii/skhd.zig/main/docs/CODE_SIGNING.md), from another keyboard tool with the same question.
