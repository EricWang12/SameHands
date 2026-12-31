# Guide

This is the guide to the Windows version. [Ubuntu](linux.md) has a page of its own.

- [What the keys do](#what-the-keys-do)
- [Change a shortcut](#change-a-shortcut)
- [Feedback](#feedback)
- [If the keyboard misbehaves](#if-the-keyboard-misbehaves)
- [Turn it off or remove it](#turn-it-off-or-remove-it)
- [Known limits](#known-limits)
- [Commands](#commands)
- [Build and test](#build-and-test)

## What the keys do

The **Setup** page asks for your keyboard and for the shortcuts you are used to.

| Keyboard | Shortcuts | What Same Hands does |
|---|---|---|
| Mac | Mac | everything below |
| Mac | Windows | ⌥ becomes the Windows key and ⌘ becomes Alt, so Ctrl, Windows and Alt are where a Windows keyboard has them. The shortcuts are Windows' own. Or keep the Mac layout, where ⌘ is the Windows key: then there is nothing to do. |
| Windows | Mac | everything below. You choose the layout: the Mac one has ⌘ on left Alt and ⌥ on the left Windows key; the Windows one has ⌘ on the left Windows key and ⌥ on left Alt. The keys on the right stay as they are. |
| Windows | Windows | nothing: they work by themselves |

With Mac shortcuts on a Mac keyboard:

| Key | On Windows |
|---|---|
| Left ⌘ | Command. A ⌘ shortcut without a rule of its own reaches the app as its Ctrl shortcut, which is how Windows apps spell most of them. |
| Right ⌘ | the Windows key: Start on a tap, Win+E, Win+L … Another key, or none, can take this part (Setup page). |
| Option | Option in every shortcut: ⌥← by word, ⌥⌫ deletes a word. On its own it stays Alt. |
| Control | Control as on a Mac: ⌃A and ⌃E for the ends of a line, ⌃← and ⌃→ between desktops. In terminals it is a plain Control, so ⌃C, ⌃D and tmux's ⌃B arrive as they are. |
| Right ⌃ | the same as Left ⌘, unless you choose "Left side only" on the Setup page. |

### In a terminal

⌘C copies and ⌘V pastes. ⌘A selects all the text in Windows Terminal, Orca, Tabby and Hyper; the others have no key for it. A ⌘ shortcut that would arrive there as a control key does nothing: ⌘Z cannot suspend a program, ⌘D cannot log you out. The shortcuts of the app itself still work from its terminal, such as ⌘F and ⌘P in Cursor.

This holds for Windows Terminal, Command Prompt, PowerShell, Git Bash, PuTTY, WezTerm, Alacritty, Tabby, Hyper and Warp, for the terminals inside VS Code, Cursor, Windsurf, VSCodium, Orca, Claude and ChatGPT, and for whatever runs in them: SSH, tmux, WSL.

The **Terminals** page lists them, each with a switch: switched off, a terminal is an app like any other. To add one that is missing, choose **Add a terminal** and click into it. The page then says what it found, and you decide.

The terminal inside an app is a place of its own, such as "Cursor: terminal": rules you make for Cursor do not apply in it. To tell the two apart, Same Hands asks these apps for one thing, the type of the field that has the keyboard, and never for text.

The full list, app by app, is in [profiles/mac-on-windows.md](profiles/mac-on-windows.md).

Same Hands works in two layers. A keyboard map inside Windows turns Left ⌘ into Right Ctrl; that is what the one Restart is for. On top of it a small program in the tray (the hand icon) gives every shortcut its meaning. If that program is paused or gone, ⌘ is plain Ctrl, and never a stray Windows key.

## Change a shortcut

Open Same Hands from the Start menu or the tray icon, choose **Shortcuts**, click a row and press the new keys. Changes work within about a second, without a Restart. Only the keyboard choices on the **Setup** page need one.

The app writes `%APPDATA%\samehands\samehands.toml`. You can edit that file yourself; your comments stay. Examples are in [config-spec.md §13](config-spec.md#13-worked-examples).

If PowerToys Keyboard Manager is on, turn it off. Same Hands stays passive until you do, because two programs would change the same keys. (With Windows shortcuts it can stay on, unless it changes ⌥ or ⌘ itself. The app tells you.)

## Feedback

The **Feedback** page takes your words and opens GitHub in your browser, filled in; you send them there. A long text goes over the clipboard: paste it there. Did you fix a shortcut for yourself? Then please [share it with everybody](../CONTRIBUTING.md#the-quickest-way).

## If the keyboard misbehaves

| What you see | What to do |
|---|---|
| A key seems stuck | Press **both Shift keys + Esc**. Same Hands lets go of every key it holds. |
| Same Hands does something odd | Press **both Shift keys + Esc** twice within 3 seconds to pause it; the same again resumes. Pause and Quit are also in the tray menu. After Quit, open Same Hands and press **Start it again…** |
| It does not react | **Ctrl+Alt+Del** ▸ Task Manager ▸ Details ▸ end **both** `samehandsd.exe`. |
| You cannot type at all | With the mouse: File Explorer ▸ `C:\Program Files\samehands` ▸ double-click `restore-keyboard.cmd` ▸ **Yes**, then Restart. This works without Same Hands' own programs. The same file is in the download. |
| Even that fails | Start in Safe Mode (hold Shift while you click Restart, then Troubleshoot ▸ Advanced options ▸ Startup Settings ▸ Restart ▸ 4). In a terminal opened as administrator, run the command below, then restart normally. |

```powershell
reg delete "HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layout" /v "Scancode Map" /f
```

Always choose **Restart**, not Shut down: Windows can keep the old keyboard map through a shutdown.

Logs are in `%ProgramData%\samehands\<you>\logs`. They never contain what you type.

## Turn it off or remove it

- **Off:** flip the switch in the app and restart. The keyboard is as it was before; your shortcuts are kept.
- **Remove:** run this, then restart, which also deletes the last file. Your settings stay. `--purge` also deletes the logs.

```powershell
& "$env:ProgramFiles\samehands\samehands.exe" uninstall
```

## Known limits

- Same Hands runs on Windows 11, 64-bit Intel or AMD. Your account must be an administrator, and Windows' optional Administrator protection must be off. Otherwise installing stops, and the keyboard stays as it is.
- It is for one account on a PC. The keyboard map applies to all of them, but the shortcuts only work for the account that installed it last.
- Your choices count for every keyboard on the PC, because Windows says too late which one a key comes from. If you use a Mac and a Windows keyboard, "Mac keyboard" works for both: the left Windows key is ⌘ too. So does "Windows keyboard" with the Windows layout. Only on Ubuntu can you leave a keyboard out.
- With Windows shortcuts there are no shortcuts of your own yet, and terminals have nothing to set. Your Mac shortcuts and your list of terminals are kept for when you go back.
- Virtual machines: VirtualBox uses Right Ctrl as its own key, so ⌘Q or ⌘R can act on the machine. Choose another Host key there.
- Remote desktops get your keys unchanged, with ⌘ as Ctrl.
- ⌃D, ⌃H, ⌃K, ⌃O and ⌘⌦ are off, because Same Hands cannot yet tell a text field from a list of files, where they would delete things. To turn them on: `[rows] enable = ["C07", "C08", "C09", "C11", "B18"]`.
- Still as on Windows: ⌃Y, ⌃T, ⌃L, ⌘E and ⇧⌘Q; ⌥ with a letter (a menu, not å or –); ⌃-click, ⌥-click and ⌘-drag.
- Terminals in JetBrains apps, in Zed and in web pages do not work: ⌘C arrives there as Ctrl+C and can stop the program. Adding one does not help, because nothing tells it from the editor around it, and web pages are not looked into.
- In Windows Terminal, ⌘C with nothing selected types a `~` in bash. It stops nothing.
- An app with a terminal in it still takes a few ⌃ keys for itself, as on any Windows PC: ⌃P opens Cursor's file search.
- Layouts other than US English are not tested.

## Commands

`samehands.exe`, in `C:\Program Files\samehands`, does everything the app does. `--help` explains the rest.

| Command | |
|---|---|
| `samehands check` | checks your settings file |
| `samehands explain "opt+cmd+left" --app chrome` | what these keys do in an app, and why |
| `samehands status` | what is installed, running and mapped |
| `samehands turn-on`, `turn-off` | the switch in the app |
| `samehands data dump <folder>` | writes out all built-in shortcuts, to copy from |

## Build and test

You need Rust (the version is in `rust-toolchain.toml`) and the Visual Studio Build Tools with the C++ workload; `scripts/bootstrap.ps1` checks for them.

```powershell
cargo build --release
```

```powershell
cargo xtask ci
```

To try the window without installing anything, run `cargo run -p samehands-settings --example demo`. `scripts/package.ps1` makes the download. [qa/sandbox](../qa/sandbox/README.md) installs Same Hands in a disposable Windows Sandbox, presses real keys and tries every way back.
