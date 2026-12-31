# Same Hands on Ubuntu

For Ubuntu 24.04 to 26.04 with its own desktop, GNOME.

This version is new:

- It is tested in virtual machines, not on a real computer yet. Please tell us how it goes, on the **Feedback** page of the app or in an [issue](../../../issues).
- Its security is not fully checked yet. If other people have an account on your computer, wait until it is.

## Install

You need a 64-bit Intel or AMD PC. Download the `.deb` file from [Releases](../../../releases), then, in the folder it is in:

```sh
sudo apt install ./samehands_*_amd64.deb
```

Open **Same Hands**, turn it on, then log out and in once.

## If you cannot type

- **Both Shift keys and Esc** let go of every key. Twice within three seconds pauses Same Hands, and twice more resumes it.
- With the mouse: the hand at the top of the screen, then **Pause** or **Quit**.
- On a text console Same Hands does not touch the keyboard. Ctrl+Alt+F3 always leads to one, with the keys that have these names on them (on some keyboards with Fn). Sign in there and run `samehands turn-off`.

If Ctrl or another of these keys seems to stay down, press it once more, or both Shift keys and Esc. The desktop of Ubuntu 24.04 can miss that such a key came up, with and without Same Hands. In our tests 26.04 did not.

## If the shortcuts stop working

After a crash, GNOME turns off every extension you added, the one of Same Hands too. A notice tells you; open Same Hands and start it again. In a terminal: `samehands start`.

## What the shortcuts do

What an app knows itself, such as ⌘C or ⌘F, arrives as its own Ctrl shortcut. The rest belongs to the desktop:

| Mac shortcut | On Ubuntu |
|---|---|
| ⌘Space, ⌃↑ | the overview, where you can type to search |
| ⌘Tab, ⌘\` | the next app, the next window of this app |
| ⌃←, ⌃→ | the workspace on the left, on the right |
| ⌘F3 | the desktop |
| ⌘Q, ⌘H, ⌘M | quit the app, hide it, minimize the window |
| ⌃⌘F | full screen |
| ⌥⌘Esc | the system monitor, to end an app |
| ⇧⌘3 | a picture of the screen |
| ⇧⌘4, ⇧⌘5 | the screenshot tool |
| ⌃Space | the next keyboard language |
| ⌃⌘Space | emoji: type a word, then Space |
| Right ⌘ | the Super key |

The **Shortcuts** page lists all of them. There you can also change them.

## Several keyboards

Once you have typed on more than one, the **Setup** page lists them. Same Hands leaves alone each one you untick: it does not read it, and every key works as without Same Hands. Two keyboards of the same model go together.

## In a terminal

| Command | |
|---|---|
| `samehands status` | whether it works, and what is missing |
| `samehands turn-on`, `samehands turn-off` | the switch in the window |
| `samehands start`, `samehands stop` | the engine, until the next sign-in |
| `samehands check` | errors in the settings, with file and line |
| `samehands explain cmd+c --app firefox` | what a shortcut does there, and why |

Your settings are in `~/.config/samehands`. What the engine did is in `journalctl --user -u samehands`.

## What it can see

The engine reads the keyboard, so it is careful with it. Your other programs do not get the right to; that does not stop malicious software that already runs under your account. The engine keeps no keys, sends nothing and never goes online. It works only while your own desktop is on the screen. It only remembers which keyboards you have typed on, for the list in the window. The extension in the desktop tells it which app is in front: the app's name and process, no titles.

## What is different from Windows

- Only GNOME works, with Wayland or X11. On another desktop Same Hands says so and leaves the keyboard alone.
- In VS Code and Cursor, ⌘C sends Ctrl+Insert everywhere, because their terminal is not a window of its own. ⌘V sends Ctrl+V.
- On a computer that is set up for two people at once, each with a screen and a keyboard, Same Hands leaves all keyboards alone.
- A shortcut cannot type text: a virtual keyboard has keys, not letters.

As on Windows, shortcuts go by the places of the keys on a US keyboard: on a French one, ⌘A is where ⌘Q is on a US one.

## Remove

```sh
samehands turn-off
sudo apt remove samehands
```
