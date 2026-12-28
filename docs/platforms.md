# One app, three systems

How Same Hands is split so that Windows, Ubuntu and the Mac share everything that does not have to differ. [How it works](design.md) describes the engine and the Windows version in detail; this page is about what changes on the other two.

## What is shared

```
key press ─► [backend] ─► engine ─► [backend] ─► the app in front
                            ▲
              settings + built-in data, compiled for this system
```

| Part | Windows | Ubuntu | Mac |
|---|---|---|---|
| Engine, settings file, shortcut list, window | shared | shared | shared |
| Reads the keyboard | low-level hook | evdev, grabbed | event tap |
| Sends keys | `SendInput` | a virtual keyboard (uinput) | the answer of the event tap |
| Puts ⌘ and ⌥ in their places | keyboard map in the registry, after a restart | in the program | in the program |
| Knows the app in front | window events | an extension of GNOME Shell | `NSWorkspace` |
| Quits, hides and minimizes apps | window messages | the same extension | the Mac's own shortcuts |
| Starts at sign-in | scheduled task | systemd user service | launch agent |
| Needs an administrator | to turn it on | to install the package | no; the user allows it in System Settings |

A backend is one crate: `samehands-win`, `samehands-linux`, `samehands-mac`. Only these three may call the operating system.

## Whose shortcuts are translated

Same Hands translates only when your shortcuts are not the computer's own:

| Your shortcuts | Windows | Ubuntu | Mac |
|---|---|---|---|
| Mac | translated | translated | only the places of the keys |
| Windows | only the places of the keys | only the places of the keys | translated |

Ubuntu's own shortcuts are close enough to Windows' that they count as the same ones.

## One rule for the data

An action says what it is on each system:

```toml
# kind: foreign
[action."tab.new".impl]
windows = { chord = "ctrl+t" }
macos   = { chord = "cmd+t" }
linux   = { chord = "ctrl+t" }     # not needed: see below
```

**A chord without the Windows key means the same on Windows and on Ubuntu.** So what is written for Windows counts on Ubuntu as well, unless Ubuntu has an entry of its own; the data says for Ubuntu only what is different there. The same goes for `send = "windows:ctrl+t"` and for things Same Hands does itself, such as minimizing. A chord *with* the Windows key never carries over, because the desktop gives these keys a meaning of their own, and nothing carries over from or to the Mac. (An action of your own that only names Ubuntu's keys works on Windows too.)

Ubuntu has a key that Windows has no word for: `tap:super` is the Super key pressed alone, which opens the overview. And it cannot do one thing: a virtual keyboard has keys but no letters, so rows that type text do nothing there.

The place still comes first: what an action does *in terminals* beats what it does everywhere, whichever system it was written for.

Apps are recognized by names that differ on every system, so `match` never carries over. An app without `match.linux` does not exist on Ubuntu.

## Ubuntu

**Reading and sending keys.** The engine takes the keyboards for itself (`EVIOCGRAB`) and types on a virtual one. That is below the desktop, so it works the same with Wayland and X11. If the engine stops for any reason, the kernel gives the keyboards back at once.

**Who may read the keyboard.** Reading `/dev/input` means being able to read everything that is typed. The usual advice, adding yourself to the group `input`, gives that to every program you run. Same Hands does not ask for it: only the engine program has the group (setgid), it uses it only to open keyboards, and it never hands out what it reads. The one exception is the window's shortcut recorder, and it gets keys only while it is the window in front.

**Several keyboards.** Each one is a device of its own, so the engine can leave one alone: it closes it and does not read it. The settings know a keyboard by the numbers of its maker and product, because one keyboard is often two devices with different names. The window lists only keyboards that a letter was typed on once; otherwise it would ask about mice, which often have a keyboard in them for their extra buttons.

**The app in front.** Wayland does not tell programs which window is in front. A small extension of ours in GNOME does: the app's name and its process, no titles. It also closes, hides and minimizes windows, which Wayland does not let other programs do either. It is the same extension in an X11 session. GNOME finds new extensions only when you sign in, so turning Same Hands on for the first time takes one sign-out.

Other desktops do not have such an extension; there Same Hands says so instead of guessing.

**How it was tried.** [Test machines](../qa/ubuntu/README.md) with a full Ubuntu 24.04 and 26.04 desktop, and a script that presses real keys on their keyboards.

**Other sessions.** Everybody with an account can start the engine, and it can open every keyboard. So the engine decides whose keyboards they are, and the user who starts it has no say in that:

- It asks the login service, on the computer's own bus and never on one that a variable names, whether the user's desktop is on the screen. A session over SSH is "active" too, but has no seat, so it does not count. If nobody can answer, the keyboards are somebody else's.
- Before it uses or types a key, it asks the kernel which console is on the screen. That does not depend on a message arriving: a user can stop single threads of their own programs.
- The app in front comes from GNOME on the user's own bus, so it only protects users from their own programs. While GNOME asks for a password itself, no app is in front.

What stays possible: a user can freeze their own engine while it has the keyboards, and only a restart or an administrator takes them back.

The tests cover normal use, with two people signed in at once. Nobody has tried to get around this on purpose yet.

## Mac

The Mac version is a template: it compiles, and nobody has run it on a Mac yet. [Working on the Mac version](mac.md) says what is there and what to check first.
