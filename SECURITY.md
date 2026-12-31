# Security

Same Hands sees every key you press, and on Windows it runs with administrator rights. That deserves a clear answer to two questions: what does it do with them, and where do you report a problem?

## Report a problem

Please report it in private: on GitHub, open the **Security** tab and choose [**Report a vulnerability**](../../security/advisories/new). Do not open a public issue.

Tell us the version, what an attacker could do, and the steps to get there. Only the newest version gets fixes.

## What it does with your keys

- It looks at each key to decide which shortcut it belongs to, and forgets it.
- Logs hold shortcuts and kinds of keys ("a letter"), never the text you type.
- It never goes online. No program of Same Hands has code to go online, and a check on every change refuses the usual libraries for it. On Ubuntu it talks to the desktop over D-Bus, inside the computer.
- The buttons on the Feedback page open GitHub in your browser. The link holds what you wrote and the line below it, so GitHub gets them then; everybody can read them once you send them there.
- To tell a terminal from the editor around it, it asks an app on Windows for the type of the field that has the keyboard, never for its text. On Ubuntu, its extension in the desktop tells it which app is in front: the name and the process, no titles.

## What it changes on your computer

On Windows:

| Change | Undone by |
|---|---|
| The programs, in `C:\Program Files\samehands` | removing it |
| A task that starts it when you sign in, with administrator rights | switching it off, or removing it |
| A keyboard map in Windows (`Scancode Map` in the registry); one that was there before is kept and comes back | switching it off, then a restart |
| An entry in the Start menu | removing it |
| Your settings, in `%APPDATA%\samehands` | you: they are kept |
| Logs and a few small files of its own, in `%ProgramData%\samehands` and `%LOCALAPPDATA%\samehands` | `--purge` deletes the logs; you can delete the rest |
| Windows' hotkeys for switching the input language, only if you run `samehands setup --disable-input-hotkeys` | `samehands setup --undo` |

On Ubuntu:

| Change | Undone by |
|---|---|
| The package: the programs, a service, and an extension for the desktop | removing it |
| Its engine has the group `input`, so it can read keyboards and you do not have to join that group; the group can also make a virtual keyboard (`/dev/uinput`) | removing it |
| The service and the extension are on, for you alone | switching it off |
| Your settings, in `~/.config/samehands` | you: they are kept |
| Copies of settings that worked, and a list of the keyboards you have typed on, in `~/.local/state/samehands` | you: they are kept |

How to switch it off, remove it, or get the keyboard back without Same Hands is in the guides for [Windows](docs/guide.md#if-the-keyboard-misbehaves) and [Ubuntu](docs/linux.md#if-you-cannot-type).

## What protects it

- The programs are in folders that only an administrator can change, so nothing else can slip in and borrow their rights. Its programs ask Windows where these folders are, and trust no variable that another program could have set.
- The engine's logs and its copies of your settings can be read by you and by administrators, not by other accounts on the computer.
- The settings file cannot start programs by itself. But a shortcut can type text and press keys, in any window, also one that runs as administrator. Treat a settings file from somebody else like a script: read it first.
- The window you see runs with your normal rights. Only the part that handles the keys, and installing, run as administrator.
- On Ubuntu only the installation needs an administrator. The engine has your rights and that one group, which it uses only to open keyboards and to make its own. It hands keys to no other program, except to the window while it is in front and records a shortcut.
- On Ubuntu the engine works only while your own desktop is on the screen. It is built so that other accounts that are signed in, at the computer or over the network, get none of your keys and type nothing for you.
- One known limit there: if somebody else was at the same screen before you and is still signed in, their account could keep the keyboard from working until you restart the computer.
- This protection between accounts on Ubuntu is new and not fully checked: nobody has tried to break it on purpose yet. If other people have an account on your computer, wait until somebody has.
- None of this protects you from malicious software that already runs under your own account.

The details are in [the design](docs/design.md#8-safety-and-privacy) and, for Ubuntu, in [One app, three systems](docs/platforms.md#ubuntu).

The programs are not signed yet. Each release comes with a SHA-256 checksum for the download.
