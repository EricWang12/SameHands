<p align="center"><img src="assets/icon.svg" width="112" alt="The Same Hands icon: a hand on a keyboard, half orange and half blue"></p>
<h1 align="center">Same Hands</h1>
<p align="center"><b>Your shortcuts, on every computer.</b><br>Built for people with more than one OS.<br>Free and open source. For Windows 11 and Ubuntu; the Mac comes next.</p>
<p align="center"><a href="https://same-hands.com"><b>same-hands.com</b></a> · <a href="#install">Install</a> · <a href="docs/guide.md">Guide</a> · <a href="docs/profiles/mac-on-windows.md">Every shortcut</a> · <a href="#feedback">Feedback</a> · <a href="CONTRIBUTING.md">Contributing</a></p>
<p align="center"><a href="https://github.com/EricWang12/SameHands/actions/workflows/ci.yml"><img src="https://github.com/EricWang12/SameHands/actions/workflows/ci.yml/badge.svg" alt="Checks"></a> <a href="https://github.com/EricWang12/SameHands/releases/latest"><img src="https://img.shields.io/github/v/release/EricWang12/SameHands" alt="Latest release"></a> <a href="#more"><img src="https://img.shields.io/badge/license-MIT%20or%20Apache%202.0-blue" alt="License: MIT or Apache 2.0"></a></p>

<p align="center"><img src="assets/teaser.webp" width="800" alt="Teaser: your hands know one way, every computer has its own. Mac shortcuts on a Windows PC: ⌘Tab switches apps, ⇧⌘4 takes a screenshot and ⌘Q quits."><br><a href="assets/teaser.mp4">Watch it with sound</a></p>

Your hands know one set of shortcuts. Every operating system has its own. Same Hands lets you keep yours: say which keyboard you have and which shortcuts you are used to, and the computer follows.

It is not a key remapper: it brings the whole shortcut experience with you.

<p align="center"><img src="assets/setup.png" width="720" alt="The Setup page: a Mac or a Windows keyboard, Mac or Windows shortcuts, and this computer: Windows 11, Mac or Linux"></p>

## Where it works

| Computer | Status |
|---|---|
| **Windows 11** | Ready: Mac shortcuts on a Mac or a Windows keyboard, and Windows shortcuts on a Mac keyboard |
| **Ubuntu 24.04 to 26.04** | New: the same, in Ubuntu's own desktop (GNOME). Tested in virtual machines, not on a real computer yet |
| **Mac** | Written, but nobody has run it on a Mac yet |

## On Windows today

- **The shortcuts you know.** Over 100 Mac shortcuts work right away: copy and paste, switching apps, quitting, screenshots, moving through text.
- **The right thing in each app.** Terminals, browsers, File Explorer and VS Code have rules of their own. In most terminals, ⌘C copies and does not stop the program.
- **Your own keys.** Click a shortcut and press the keys you want. The change works at once.
- **Still a Windows PC.** On a Mac keyboard, the right ⌘ key is the Windows key.

<p align="center"><img src="assets/shortcuts.png" width="720" alt="The Shortcuts page: a list of shortcuts, each with its Mac keys and what Windows receives"></p>

### Why not just swap ⌘ and Ctrl?

A swap fixes ⌘C and breaks much of the rest, because Mac and Windows shortcuts differ in more than one key. Same Hands looks at the whole shortcut and at the app in front of you.

| You press | With ⌘ and Ctrl swapped | With Same Hands |
|---|---|---|
| ⌘Tab | goes to the next tab | switches apps |
| ⌘← | goes back one word | goes to the start of the line |
| ⌘Q | does nothing in most apps | quits the app |
| ⌘H | opens find and replace | hides the app |
| ⇧⌘4 | does nothing in most apps | takes a screenshot of an area |
| ⌃C in a terminal | no longer stops the program | stops the program |
| ⌘C in a terminal, nothing selected | stops the program | stops nothing |

## Install

You need Windows 11 on a 64-bit Intel or AMD PC.

1. Download the zip from [same-hands.com](https://same-hands.com) or [Releases](../../releases) and unzip it.
2. Open `samehands-settings.exe`, flip the switch and allow the administrator prompt.
3. Restart once.

The programs are not signed yet, so Windows may show a warning. Choose **More info**, then **Run anyway**.

On Ubuntu, [install the package](docs/linux.md), then log out and in once. Its security is not fully checked yet: if other people have an account on your computer, wait until it is.

## Is it safe to try?

- **It is private.** Same Hands never goes online and never records what you type.
- **You can go back.** Flip the switch off and restart, and the keyboard is as it was.
- **A stuck key is easy to fix.** Press both Shift keys and Esc, and Same Hands lets go of every key.
- **You can get out without typing.** If the keyboard stops working, double-click `restore-keyboard.cmd` with the mouse and restart.
- **Why it asks for an administrator.** It adds a keyboard map to Windows, and it also has to work in windows that run as administrator. [SECURITY.md](SECURITY.md) lists everything it changes.

This is an early version. It is tested most with a Mac keyboard, Mac shortcuts and the US English layout; Windows keyboards are newer and less tested. The [known limits](docs/guide.md#known-limits) are written down.

## Feedback

- **Something is wrong or missing?** Write it on the Feedback page of the app, or open an [issue](../../issues/new/choose).
- **Even better: fix it yourself.** Pull requests are very welcome, small ones too. A shortcut is often just one line in a text file, and [the quickest way](CONTRIBUTING.md#the-quickest-way) needs only a browser.
- **Do you like Same Hands?** Then please give it a star ⭐ at the top of this page. It helps others find it.

## More

Looking for one shortcut? [Mac, Windows and Ubuntu, side by side](https://same-hands.com/shortcuts/).

Everything else is in the [documentation](docs/README.md), and what is new in the [changelog](CHANGELOG.md).

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you prefer.
