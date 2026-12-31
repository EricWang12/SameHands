#!/usr/bin/env python3
"""Presses keys on the keyboard of a test machine, from outside, as hands would, and looks at what comes of
it in the desktop there.

    check.py noble              all checks
    check.py noble apps lock    these
    check.py noble -k           go on after a failure
    SEED=123 check.py noble any_keys    the same keys again as in the run that named this number
"""
import contextlib
import json
import os
import random
import re
import socket
import subprocess
import sys
import time
import urllib.parse

HERE = os.path.dirname(os.path.abspath(__file__))
VMS = os.environ.get("SAMEHANDS_VMS", os.path.expanduser("~/samehands-vms"))
QCODES = {
    "cmd": "meta_l", "rcmd": "meta_r", "opt": "alt", "ropt": "alt_r", "ctrl": "ctrl", "shift": "shift",
    "rshift": "shift_r", "space": "spc", "return": "ret", "escape": "esc", "`": "grave_accent", "-": "minus",
    "=": "equal", ".": "dot", ",": "comma", "/": "slash", "[": "bracket_left", "]": "bracket_right",
    ";": "semicolon", "'": "apostrophe", "\\": "backslash", "pageup": "pgup", "pagedown": "pgdn",
}
MODIFIERS = ("Control_", "Alt_", "Shift_", "Super_", "Meta_", "ISO_Level3")
# A key that means nothing to anybody: when it arrives, everything before it has.
MARK = "scroll_lock"
OURS = "samehands@samehands.github.io"


class Failed(Exception):
    pass


class Skipped(Exception):
    pass


class Machine:
    """A test machine and the desktop of one user there."""

    def __init__(self, name, user="tester", same=None):
        self.name, self.user = name, user
        # The keys come from the keyboard of this screen. Without one, they come from the newest that has none.
        self.screen = None
        if same:  # QEMU listens to one at a time.
            self.qmp = same.qmp
        else:
            s = socket.socket(socket.AF_UNIX)
            s.connect(f"{VMS}/{name}/qmp.sock")
            self.qmp = s.makefile("rw")
            self.qmp.readline()
            self.hardware("qmp_capabilities")
        with open(f"{HERE}/agent.py", encoding="utf-8") as f:
            agent = f.read()
        self.vm("ssh", f"cat > /tmp/agent-{user}.py", input=agent)
        self.agent = subprocess.Popen([f"{HERE}/vm.sh", "ssh", name, f"python3 -u /tmp/agent-{user}.py"],
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=self.env())
        self.first = self.programs()

    def env(self):
        return os.environ | {"SAMEHANDS_USER": self.user}

    def vm(self, command, *args, **kw):
        kw = {"input": ""} | kw
        return subprocess.run([f"{HERE}/vm.sh", command, self.name, *args], text=True, check=True,
                              capture_output=True, env=self.env(), **kw).stdout

    def hardware(self, command, **args):
        self.qmp.write(json.dumps({"execute": command, "arguments": args}) + "\n")
        self.qmp.flush()
        while True:
            r = json.loads(self.qmp.readline())
            if "return" in r:
                return r["return"]
            if "error" in r:
                raise Failed(f"{command}: {r['error']['desc']}")

    def ask(self, **q):
        self.agent.stdin.write(json.dumps(q) + "\n")
        self.agent.stdin.flush()
        r = json.loads(self.agent.stdout.readline())
        if "error" in r:
            raise Failed(f"{q}: {r['error']}")
        return r["ok"]

    def shell(self, js):
        """What GNOME Shell says to this."""
        r = self.ask(eval=js)
        if isinstance(r, dict) and "error" in r:
            raise Failed(f"{js}: {r['error']}")
        return r

    def run(self, *command):
        code, out, err = self.ask(run=command)
        if code:
            raise Failed(f"{command}: {err.strip()}")
        return out.strip()

    def key(self, name, down):
        key = {"type": "qcode", "data": QCODES.get(name, name)}
        screen = {"device": self.screen} if self.screen else {}
        self.hardware("input-send-event", events=[{"type": "key", "data": {"down": down, "key": key}}], **screen)
        time.sleep(0.012)

    def tap(self, chord):
        keys = [k or "+" for k in chord.split("+")]
        for k in keys:
            self.key(k, True)
        for k in reversed(keys):
            self.key(k, False)

    def picture(self, path):
        self.hardware("screendump", filename=path, format="png")

    def window(self, name):
        """A new window that calls itself `name`, in front, and tells what arrives in it."""
        old = self.shell("global.get_window_actors().map(a => a.meta_window.get_id())")
        self.ask(window=name)
        front = f"(w => w?.get_wm_class()?.toLowerCase() === '{name.lower()}' && !{old}.includes(w.get_id()))"
        # It takes long while the machine has something else to do.
        until(lambda: self.shell(f"{front}(global.display.focus_window)"), f"the new window {name} is in front", 15)
        time.sleep(0.15)
        self.ask(keys=True)

    def front(self):
        return self.shell("(() => { const w = global.display.focus_window; return [w?.get_wm_class() ?? '', w?.minimized ?? false]; })()")

    def arrives(self, chord=None):
        """What the window in front gets: the keys, with what is held."""
        if chord:
            self.tap(chord)
        down = [k[2:] for k in self.until_the_mark(chord) if k.startswith("v+")]
        return " ".join(k for k in down if not k.split("+")[-1].startswith((*MODIFIERS, "Scroll_Lock")))

    def believes(self):
        """The modifiers that the window in front takes for held."""
        return self.until_the_mark("nothing")[-1].split("+")[1:-1]

    def until_the_mark(self, chord):
        self.tap(MARK)
        got, end = [], time.monotonic() + 3
        while not (got and got[-1].startswith("^") and got[-1].endswith("+Scroll_Lock")):
            if time.monotonic() > end:
                raise Failed(f"{chord}: the window lost the keyboard; it got {got}")
            got += self.ask(keys=True, wait=0.5)
        return got

    def says(self, *texts, seconds=6):
        """The window of Same Hands says all of this, whole or as a part."""
        until(lambda: all(any(t in s for s in self.ask(texts=True)) for t in texts), f"the window says {texts}", seconds)

    def press(self, name):
        until(lambda: self.ask(press=name), f"there is a button {name}")

    def programs(self):
        """What the desktop has started: each program has a scope of its own."""
        units = self.run("systemctl", "--user", "list-units", "--type=scope", "--plain", "--no-legend")
        return {line.split()[0] for line in units.splitlines()}

    def close(self):
        """No window is left, also none of a program that the keys have opened. The browser needs seconds for its
        first one, so it is ended even if none is there yet."""
        self.ask(close=True)
        if opened := self.programs() - self.first:
            with contextlib.suppress(Failed):  # It has ended by itself.
                self.run("systemctl", "--user", "kill", "--signal=KILL", *opened)
        self.run("sh", "-c", "pkill -x samehands-setti; true")
        self.shell("global.display.list_all_windows().filter(w => !w.skip_taskbar).forEach(w => w.kill()); null")
        until(lambda: self.shell("global.get_window_actors().filter(a => !a.meta_window.skip_taskbar).length") == 0,
              "no windows are left")


def until(good, what, seconds=4.0):
    end = time.monotonic() + seconds
    while True:
        r = good()
        if r:
            return r
        if time.monotonic() > end:
            raise Failed(f"never: {what} (it is {r!r})")
        time.sleep(0.05)


def icons(m):
    """The windows of Ubuntu's desktop icons."""
    return m.shell("global.display.list_all_windows().filter(w => w.title?.startsWith('Desktop Icons')).map(w => w.get_id())")


def icons_are_back(m, front, old=()):
    """Ubuntu starts its desktop icons again, and their new window takes the keyboard from whoever types at that
    moment, for up to 60 ms, with and without Same Hands."""
    until(lambda: set(icons(m)) - set(old), "the icons on the desktop are back")
    time.sleep(0.5)
    until(lambda: m.front()[0] == front, "the window is in front again")
    m.ask(keys=True)


@contextlib.contextmanager
def our_extension_goes(m):
    """GNOME then starts the extensions again that are behind ours in its list. After a login, the desktop icons are
    one of them."""
    order = "Main.extensionManager._extensionOrder"
    before, old, front = m.shell(order), icons(m), m.front()[0]
    yield
    until(lambda: OURS not in m.shell(order), "our extension is off")
    if before.index(OURS) < before.index("ding@rastersoft.com"):
        icons_are_back(m, front, old)


def table(m, rows):
    wrong = []
    for chord, want in rows:
        got = m.arrives(chord)
        if got != want:
            wrong.append(f"{chord}: {got or 'nothing'}, not {want or 'nothing'}")
    if wrong:
        raise Failed("\n    ".join(wrong))


def check_apps(m):
    """An ordinary app gets what it calls copy, paste and so on."""
    m.window("org.gnome.TextEditor")
    table(m, [
        ("a", "a"), ("shift+a", "Shift+A"), ("opt+e", "Alt+e"),
        ("cmd+c", "Ctrl+c"), ("cmd+v", "Ctrl+v"), ("cmd+x", "Ctrl+x"), ("cmd+a", "Ctrl+a"), ("cmd+z", "Ctrl+z"),
        ("shift+cmd+z", "Ctrl+Shift+Z"), ("cmd+s", "Ctrl+s"), ("cmd+w", "Ctrl+w"), ("cmd+t", "Ctrl+t"),
        ("shift+cmd+v", "Ctrl+Shift+V"), ("cmd+f", "Ctrl+f"), ("cmd+g", "Ctrl+g"),
        ("cmd+left", "Home"), ("cmd+right", "End"), ("shift+cmd+left", "Shift+Home"),
        ("cmd+up", "Ctrl+Home"), ("cmd+down", "Ctrl+End"),
        ("opt+left", "Ctrl+Left"), ("opt+right", "Ctrl+Right"), ("shift+opt+left", "Ctrl+Shift+Left"),
        ("opt+backspace", "Ctrl+BackSpace"), ("cmd+backspace", "Shift+Home BackSpace"),
        ("ctrl+a", "Home"), ("ctrl+e", "End"), ("ctrl+f", "Right"), ("ctrl+b", "Left"),
        ("ctrl+n", "Down"), ("ctrl+p", "Up"), ("cmd+.", "Escape"),
    ])


def check_terminals(m):
    """⌘C copies in a terminal, and Ctrl+C stays what it is there."""
    for app in ("org.gnome.Terminal", "org.gnome.Ptyxis"):
        m.window(app)
        table(m, [
            ("cmd+c", "Ctrl+Insert"), ("cmd+v", "Ctrl+Shift+V"), ("cmd+t", "Ctrl+Shift+T"),
            ("cmd+n", "Ctrl+Shift+N"), ("cmd+w", "Ctrl+Shift+W"), ("cmd+f", "Ctrl+Shift+F"), ("cmd+1", "Alt+1"),
            ("cmd+z", ""), ("cmd+k", ""), ("shift+cmd+]", "Ctrl+Page_Down"), ("shift+cmd+[", "Ctrl+Page_Up"),
            ("ctrl+c", "Ctrl+c"), ("ctrl+z", "Ctrl+z"), ("ctrl+a", "Ctrl+a"), ("ctrl+b", "Ctrl+b"),
            ("ctrl+r", "Ctrl+r"), ("ctrl+l", "Ctrl+l"), ("opt+left", "Ctrl+Left"), ("cmd+right", "End"),
            ("opt+backspace", "Alt+BackSpace"), ("cmd+backspace", "Ctrl+u"),
        ])
        m.close()
    m.window("kitty")
    table(m, [("cmd+c", "Ctrl+Shift+C"), ("cmd+v", "Ctrl+Shift+V"), ("ctrl+c", "Ctrl+c")])


def check_other_apps(m):
    """Apps with their own ways."""
    m.window("firefox_firefox")
    table(m, [("cmd+1", "Alt+1"), ("cmd+l", "Ctrl+l"), ("cmd+y", "Ctrl+h"), ("cmd+left", "Home")])
    m.window("org.gnome.Nautilus")
    table(m, [("shift+cmd+g", "Ctrl+l"), ("cmd+up", "Alt+Up"), ("cmd+backspace", "Delete"), ("cmd+i", "Alt+Return")])
    m.window("code")
    table(m, [("cmd+c", "Ctrl+Insert"), ("cmd+v", "Ctrl+v"), ("cmd+g", "F3")])


def check_a_held_command(m):
    """⌘ stays down between two shortcuts."""
    m.window("org.gnome.TextEditor")
    for k in ("cmd", "a"):
        m.key(k, True)
    for k, down in (("a", False), ("c", True), ("c", False), ("left", True), ("left", False), ("v", True), ("v", False)):
        m.key(k, down)
    m.key("cmd", False)
    got = m.arrives("x")
    if got != "Ctrl+a Ctrl+c Home Ctrl+v x":
        raise Failed(got)


def check_repeat(m):
    """A held key repeats, also in a shortcut."""
    m.window("org.gnome.TextEditor")
    # GNOME 46 has little time for keys while it opens a window, with and without Same Hands.
    time.sleep(1)
    for keys, want in ((["b"], "b"), (["opt", "left"], "Ctrl+Left")):
        for k in keys:
            m.key(k, True)
        time.sleep(0.9)
        for k in reversed(keys):
            m.key(k, False)
        got = m.arrives().split()
        if set(got) != {want} or not 5 <= len(got) <= 25:
            raise Failed(f"{keys}: {got}")


SETTINGS = "~/.config/samehands"
OVERVIEW = "Main.overview.visible"
WORKSPACE = "global.workspace_manager.get_active_workspace_index()"


def check_overview(m):
    """⌘Space and ⌃↑ open the overview, and it stays."""
    m.window("org.gnome.TextEditor")
    for chord in ("cmd+space", "ctrl+up"):
        m.tap(chord)
        until(lambda: m.shell(OVERVIEW), f"{chord} opens the overview")
        time.sleep(0.4)
        if not m.shell(OVERVIEW):
            raise Failed(f"{chord}: the overview went away again")
        m.tap("escape")
        until(lambda: not m.shell(OVERVIEW), "Esc closes it")
    m.key("cmd", True)
    time.sleep(0.2)
    m.key("cmd", False)
    m.tap("cmd+c")
    time.sleep(0.4)
    if m.shell(OVERVIEW):
        raise Failed("⌘ alone opened the overview")
    # The right one is Super.
    m.tap("rcmd")
    until(lambda: m.shell(OVERVIEW), "the right ⌘ opens the overview")
    time.sleep(0.6)  # twice in a row is the grid of apps
    m.tap("rcmd")
    until(lambda: not m.shell(OVERVIEW), "and closes it")


def check_switchers(m):
    """⌘Tab goes through the apps, ⌘` through the windows of one."""
    for app in ("org.gnome.TextEditor", "firefox_firefox"):
        m.window(app)
    open_now = "Main.uiGroup.get_children().some(c => c.constructor.name === 'AppSwitcherPopup')"
    m.key("cmd", True)
    m.tap("tab")
    until(lambda: m.shell(open_now), "⌘Tab opens the switcher")
    time.sleep(0.3)
    if not m.shell(open_now):
        raise Failed("the switcher closed while ⌘ was down")
    m.key("cmd", False)
    until(lambda: m.front()[0] == "org.gnome.TextEditor", "⌘Tab goes to the other app")
    m.tap("cmd+tab")
    until(lambda: m.front()[0] == "firefox_firefox", "and back")
    m.window("firefox_firefox")
    first = m.shell("global.display.focus_window.get_id()")
    m.tap("cmd+`")
    until(lambda: m.shell("global.display.focus_window?.get_id() ?? 0") != first, "⌘` goes to the other window")
    if m.front()[0] != "firefox_firefox":
        raise Failed("⌘` left the app")
    # No key of a switcher may reach the windows.
    if m.arrives("x") != "x":
        raise Failed("a key is stuck")


def check_workspaces(m):
    """⌃→ and ⌃← go to the next desktop and back."""
    m.window("org.gnome.TextEditor")
    m.tap("ctrl+right")
    until(lambda: m.shell(WORKSPACE) == 1, "⌃→")
    m.tap("ctrl+left")
    until(lambda: m.shell(WORKSPACE) == 0, "⌃←")


def check_windows(m):
    """Minimize, full screen, hide, close, quit."""
    window = "global.display.get_tab_list(0, null).map(w => [w.get_wm_class(), w.minimized, w.is_fullscreen()])"
    m.window("org.gnome.TextEditor")
    m.tap("ctrl+cmd+f")
    until(lambda: m.shell(window) == [["org.gnome.TextEditor", False, True]], "⌃⌘F: full screen")
    m.tap("ctrl+cmd+f")
    until(lambda: m.shell(window) == [["org.gnome.TextEditor", False, False]], "and back")
    m.tap("cmd+m")
    until(lambda: m.shell(window) == [["org.gnome.TextEditor", True, False]], "⌘M: minimized")
    m.tap("cmd+tab")
    until(lambda: m.shell(window) == [["org.gnome.TextEditor", False, False]], "⌘Tab brings it back")
    m.window("firefox_firefox")
    m.tap("opt+cmd+h")
    until(lambda: sorted(m.shell(window)) == [["firefox_firefox", False, False], ["org.gnome.TextEditor", True, False]],
          "⌥⌘H hides the others")
    m.tap("cmd+h")
    until(lambda: all(w[1] for w in m.shell(window)), "⌘H hides the app")
    m.close()
    for _ in range(2):
        m.window("org.gnome.Calculator")
    m.window("org.gnome.TextEditor")
    m.tap("cmd+tab")
    until(lambda: m.front()[0] == "org.gnome.Calculator", "⌘Tab")
    m.tap("cmd+q")
    until(lambda: m.shell(window) == [["org.gnome.TextEditor", False, False]], "⌘Q quits the app with all its windows")


def check_desktop(m):
    """With no window in front, nothing breaks the desktop."""
    icons = "global.get_window_actors().filter(a => a.meta_window.get_wm_class() === 'gjs').length"
    before = m.shell(icons)
    for chord in ("cmd+q", "cmd+w", "cmd+m", "cmd+h", "ctrl+cmd+f"):
        m.tap(chord)
    time.sleep(0.5)
    if m.shell(icons) != before:
        raise Failed("the icons are gone")


def check_screenshots(m):
    """⇧⌘3 takes a picture, ⇧⌘4 and ⇧⌘5 open the tool."""
    m.window("org.gnome.TextEditor")
    for chord in ("shift+cmd+4", "shift+cmd+5"):
        m.tap(chord)
        until(lambda: m.shell("Main.screenshotUI.visible"), chord)
        time.sleep(0.3)
        m.tap("escape")
        until(lambda: not m.shell("Main.screenshotUI.visible"), "Esc closes it")
    count = lambda: int(m.run("sh", "-c", "ls ~/Pictures/Screenshots 2>/dev/null | wc -l"))
    before = count()
    m.tap("shift+cmd+3")
    until(lambda: count() == before + 1, "a new picture")


def unlock(m):
    time.sleep(1.0)
    for k in "tester":
        m.tap(k)
        time.sleep(0.15)
    m.tap("return")
    until(lambda: not m.shell("Main.sessionMode.isLocked"), "the password unlocks", 10)


def back_from_the_lock(m):
    """Shortcuts work again after the password."""
    unlock(m)
    icons_are_back(m, "org.gnome.TextEditor")
    table(m, [("cmd+left", "Home"), ("cmd+c", "Ctrl+c")])


def check_lock(m):
    """⌃⌘Q locks, and the password can be typed."""
    m.window("org.gnome.TextEditor")
    for _ in range(3):
        m.tap("ctrl+cmd+q")
        until(lambda: m.shell("Main.sessionMode.isLocked"), "⌃⌘Q locks", 8)
        back_from_the_lock(m)


def check_sleep(m):
    """The computer sleeps and wakes up. ⌘ is down when it falls asleep, and is let go while it sleeps."""
    if m.run("cat", "/sys/power/suspend_stats/success") != "0":
        raise Skipped("QEMU lets a machine sleep only once; start it again")
    m.window("org.gnome.TextEditor")
    m.key("cmd", True)
    m.run("sudo", "systemctl", "suspend")
    until(lambda: m.hardware("query-status")["status"] == "suspended", "it sleeps", 15)
    m.key("cmd", False)
    time.sleep(1)
    m.hardware("system_wakeup")
    until(lambda: m.hardware("query-status")["status"] == "running", "it wakes up")
    until(lambda: m.shell("Main.sessionMode.isLocked"), "it is locked", 8)
    time.sleep(1.5)
    back_from_the_lock(m)


def held(m):
    """The keys that are down on each keyboard, as the kernel sees it: {name and number: [codes]}."""
    look = """import fcntl, glob, json
out = {}
for path in glob.glob("/dev/input/event*"):
    with open(path, "rb") as f:
        name, keys = bytearray(256), bytearray(96)
        fcntl.ioctl(f, 0x81004506, name)  # EVIOCGNAME
        fcntl.ioctl(f, 0x80604518, keys)  # EVIOCGKEY
        out[name.split(b"\\0")[0].decode() + " " + path] = [i for i in range(768) if keys[i // 8] >> i % 8 & 1]
print(json.dumps({k: v for k, v in out.items() if "eyboard" in k or "Same Hands" in k}))"""
    return json.loads(m.run("sudo", "python3", "-c", look))


def check_second_keyboard(m):
    """A keyboard that is plugged in later works too, and one that is pulled out leaves no key down."""
    m.window("org.gnome.TextEditor")
    before = set(held(m))
    m.hardware("device_add", driver="usb-kbd", id="second")
    try:
        until(lambda: set(held(m)) - before, "there is a new keyboard")
        new = (set(held(m)) - before).pop()
        until(lambda: m.arrives("cmd+left") == "Home", "it does shortcuts")
        m.key("cmd", True)
        m.key("c", True)
        now = held(m)
        if len(now[new]) != 2:
            raise Failed(f"the keys came from another keyboard: {now}")
    finally:
        m.hardware("device_del", id="second")
    until(lambda: set(held(m)) == before, "it is gone")
    until(lambda: not any(held(m).values()), "every key is up")
    for k in ("cmd", "c"):
        m.key(k, False)
    m.arrives()
    table(m, [("a", "a"), ("cmd+left", "Home")])


def check_caps_lock(m):
    """Caps Lock makes capitals, and its light is on, on each keyboard."""
    m.window("org.gnome.TextEditor")
    for letter, light in (("A", "1"), ("a", "0")):
        m.tap("caps_lock")
        m.arrives()
        table(m, [("a", letter), ("opt+left", "Ctrl+Left")])
        until(lambda: m.run("sh", "-c", "cat /sys/class/leds/*::capslock/brightness | sort -u") == light,
              f"the light is {light}")


def nothing_is_down(m, after=""):
    stuck = {k: v for k, v in held(m).items() if v}
    if stuck:
        raise Failed(f"keys are down{after}: {stuck}")


def clean(m):
    """No key is down, and the windows know it. GNOME 46 may have missed it: see `check_a_key_that_stays`."""
    nothing_is_down(m)
    m.window("org.gnome.TextEditor")
    if on := m.believes():
        print(f"        GNOME missed that {'+'.join(on)} came up", flush=True)
        m.tap("cmd+opt+ctrl+shift+rcmd+ropt+rshift")
        if on := m.believes():
            raise Failed(f"{'+'.join(on)} stays on")


def check_a_key_that_stays(m):
    """GNOME 46 can miss that a modifier came up while the focus moved, with and without Same Hands: a key goes
    through the input method and may come back from there after its own release. The panic chord helps."""
    m.window("org.gnome.TextEditor")
    m.tap("cmd+space")
    until(lambda: m.shell("Main.overview.visible && !Main.overview.animationInProgress"), "⌘Space: the overview")
    m.tap("a")
    until(lambda: m.shell("global.stage.key_focus instanceof imports.gi.Clutter.Text"), "the search has the keyboard")
    time.sleep(0.5)
    # The input method is slow, as on a busy computer. The pauses are for the desktop: it has to get to the keys.
    m.run("pkill", "-STOP", "-x", "ibus-daemon")
    try:
        m.key("cmd", True)
        time.sleep(0.3)
        m.shell("Main.overview.hide(); null")
        until(lambda: not m.shell("Main.overview.visible"), "the overview is gone")
        time.sleep(0.3)
        m.key("cmd", False)
        time.sleep(0.3)
    finally:
        m.run("pkill", "-CONT", "-x", "ibus-daemon")
    time.sleep(0.5)
    m.window("org.gnome.TextEditor")
    if m.arrives("x") == "x":
        raise Skipped("this GNOME does not miss it")
    m.tap("shift+rshift+escape")
    time.sleep(0.3)
    m.ask(keys=True)
    table(m, [("x", "x"), ("cmd+c", "Ctrl+c")])
    m.shell(CLEAR)


def check_any_keys(m):
    """Whatever is pressed, in whatever order: no key stays down."""
    keys = ["cmd", "opt", "ctrl", "shift", "rcmd", "ropt", "rshift", "cmd", "opt", "ctrl", "shift", "a", "c", "v",
            "x", "z", "b", "k", "left", "right", "up", "down", "backspace", "tab", ".", "space"]
    for _ in range(6):
        seed = int(os.environ.get("SEED") or random.randrange(10**6))
        r, down = random.Random(seed), []
        m.window("org.gnome.TextEditor")
        for _ in range(80):
            k = r.choice(keys)
            m.key(k, k not in down)
            down.remove(k) if k in down else down.append(k)
        r.shuffle(down)
        for k in down:
            m.key(k, False)
        time.sleep(0.3)
        for again in (True, True, False):
            nothing_is_down(m, f" after {seed}")
            try:
                m.tap("escape")
                m.tap("escape")
                m.shell("Main.overview.hide(); global.workspace_manager.get_workspace_by_index(0).activate(0); null")
                m.close()
                clean(m)
                table(m, [("x", "x"), ("cmd+c", "Ctrl+c")])
                break
            except Failed as e:
                # They may have started a program, which comes to the front when it is ready.
                if not again or m.front()[0] == "org.gnome.TextEditor":
                    raise Failed(f"with {seed}: {e}")
                print(f"        once more: {m.front()[0] or 'nothing'} is in front", flush=True)
                time.sleep(3)


TOLD = "Main.messageTray.getSources().flatMap(s => s.notifications).map(n => n.title)"
CLEAR = "for (const s of Main.messageTray.getSources()) s.destroy(); null"


def check_notices(m):
    """A mistake in the settings is told once, and the settings from before stay."""
    m.window("org.gnome.TextEditor")
    m.shell(CLEAR)
    m.run("sh", "-c", f"rm -rf /tmp/kept; cp -a {SETTINGS} /tmp/kept; echo 'this is = no settings [' >> {SETTINGS}/samehands.toml")
    try:
        until(lambda: m.shell(TOLD) == ["Same Hands: configuration error"], "it tells")
        table(m, [("cmd+left", "Home"), ("cmd+c", "Ctrl+c")])
    finally:
        m.run("sh", "-c", f"rm -rf {SETTINGS}; mv /tmp/kept {SETTINGS}")
    time.sleep(0.8)
    m.shell(CLEAR)
    m.tap("shift+rshift+escape")
    until(lambda: m.shell(TOLD) == ["Same Hands"], "both Shift keys and Esc: it tells")
    m.shell(CLEAR)


def call(m, owner, path, method):
    path, name = f"/io/github/samehands/{path}", f"io.github.samehands.{path}"
    return m.run("gdbus", "call", "--session", "-d", owner, "-o", path, "-m", f"{name}.{method}")


def status(m):
    return re.findall(r"'([^']*)'", call(m, "io.github.samehands.Engine", "Engine", "Status"))


def check_extension(m):
    """GNOME turns extensions off and on again around the lock screen, several times in a row."""
    m.window("org.gnome.TextEditor")
    again = """(() => {
        const ours = Main.extensionManager.lookup("samehands@samehands.github.io").stateObj;
        for (let i = 0; i < 10; i++) { ours.disable(); ours.enable(); }
        imports.system.gc();
        return null;
    })()"""
    for _ in range(30):
        m.shell(again)
        for method in ("Front", "Keyboard", "Apps"):
            call(m, "org.gnome.Shell", "Shell", method)
    # It hears of the last ones a moment later.
    time.sleep(0.5)
    until(lambda: status(m) == ["active", ""], "the engine works on")
    table(m, [("cmd+left", "Home"), ("cmd+c", "Ctrl+c")])


def check_after_a_crash(m):
    """When GNOME has crashed, it turns every extension off. The engine says so, and starting it again helps."""
    m.run("samehands", "start")
    m.window("org.gnome.TextEditor")
    # The probe is an extension as well, and the desktop answers nothing without it.
    m.run("sh", "-c", """dbus-monitor "member='Notify'" > /tmp/told 2>&1 &
        sleep 0.3; gsettings set org.gnome.shell disable-user-extensions true""")
    try:
        until(lambda: status(m) == ["inactive", "shell"], "the extension is off")
        until(lambda: "Your shortcuts are off" in m.run("cat", "/tmp/told"), "the engine says so")
        time.sleep(0.5)
        m.ask(keys=True)
        table(m, [("opt+left", "Alt+Left")])
    finally:
        m.run("sh", "-c", "pkill -x dbus-monitor; samehands start")
    until(lambda: status(m) == ["active", ""], "it works again")
    m.window("org.gnome.TextEditor")
    table(m, [("opt+left", "Ctrl+Left")])
    m.shell(CLEAR)


def on_the_screen(m):
    """The desktop is on one of the computer's consoles, and each text console is another. One is on the screen."""
    return m.run("cat", "/sys/class/tty/tty0/active")


def text_console_and_back(m):
    """Ctrl+Alt+F3 is the way out when nothing else works. The keyboard is not ours there."""
    desktop, before = on_the_screen(m), status(m)
    text = lambda: m.run("sudo", "cat", "/dev/vcs3")

    def back():
        if on_the_screen(m) != desktop:
            m.tap(f"ctrl+opt+f{desktop[3:]}")
            until(lambda: on_the_screen(m) == desktop, "the way back to the desktop")

    try:
        m.tap("ctrl+opt+f3")
        until(lambda: on_the_screen(m) == "tty3", "Ctrl+Alt+F3 leads to a text console")
        until(lambda: status(m) == ["inactive", "session"], "the engine knows that")
        until(lambda: text().endswith("login:"), "it asks who is there", 15)
        for k in ("a", "b", "c"):
            m.tap(k)
        until(lambda: "login: abc" in text(), "one can type there")
        for _ in range(3):
            m.tap("backspace")
    finally:
        back()
    until(lambda: status(m) == before, "the engine goes on")
    # GNOME opens the keyboards again. That takes it up to 1.2 s, with and without Same Hands.
    marks = lambda: [k for k in m.ask(keys=True, wait=0.3) if k.endswith("+Scroll_Lock")]
    until(lambda: m.tap(MARK) or marks(), "keys arrive in the window again")
    m.arrives()
    # The three keys came up over there. They are not held here: F5 leads to no other console.
    try:
        table(m, [("f5", "F5")])
    finally:
        back()


def check_pause(m):
    """Both Shift keys and Esc, twice, give the keyboard back as it is, and take it again."""
    m.window("org.gnome.TextEditor")
    for state, left in (("paused", "Alt+Left"), ("active", "Ctrl+Left")):
        m.tap("shift+rshift+escape")
        m.tap("shift+rshift+escape")
        until(lambda: status(m)[0] == state, state)
        m.arrives()
        table(m, [("opt+left", left), ("a", "a")])
        text_console_and_back(m)


def open_window(m):
    m.run("sh", "-c", "gtk-launch samehands >/dev/null 2>&1 &")
    until(lambda: m.front()[0] == "samehands", "the window of Same Hands is in front", 10)
    m.says("On", "Mac shortcuts work in your apps.")


def check_window(m):
    """The window records a shortcut, adds a terminal, and turns everything off and on."""
    m.run("sh", "-c", f"rm -rf /tmp/kept; mkdir -p {SETTINGS}; cp -a {SETTINGS} /tmp/kept")
    try:
        open_window(m)
        m.press("Shortcuts")
        m.press("Paste without formatting")
        m.press("Press new keys")
        m.says("Press the keys you want")
        m.tap("opt+cmd+k")
        m.press("Save")
        m.says("Saved ⌥⌘K.")
        m.window("org.gnome.TextEditor")
        # The engine looks for new settings twice a second.
        until(lambda: m.arrives("opt+cmd+k") == "Ctrl+Shift+V", "the new shortcut", 3)
        table(m, [("cmd+c", "Ctrl+c")])

        m.press("Terminals")
        m.press("Add a terminal")
        m.says("Click into the terminal you want to add")
        m.window("rio")
        m.says("cannot find the terminal in “rio”")
        top = "global.get_window_actors().map(a => a.meta_window).filter(w => !w.skip_taskbar).at(-1).get_wm_class()"
        until(lambda: m.shell(top) == "samehands", "the window comes back with the answer")
        if m.front()[0] != "rio":
            raise Failed("it took the keyboard away from the terminal")
        m.press("Add the whole window")
        m.says("“rio” is on the list.")
        until(lambda: m.arrives("cmd+c") == "Ctrl+Insert", "⌘C in the new terminal", 3)
        table(m, [("ctrl+a", "Ctrl+a"), ("cmd+z", "")])

        m.press("Same Hands")
        with our_extension_goes(m):
            m.press("Turn off…")
            m.says("Off", "Your keyboard works the way Linux sets it up.")
        table(m, [("opt+left", "Alt+Left"), ("ctrl+a", "Ctrl+a")])
        m.press("Same Hands")
        m.says("Mac shortcuts work in your apps.", seconds=15)
        table(m, [("cmd+left", "Home"), ("cmd+c", "Ctrl+Insert")])
    finally:
        m.run("sh", "-c", f"rm -rf {SETTINGS}; mv /tmp/kept {SETTINGS}; pkill -x samehands-setti; samehands turn-on")


def check_feedback(m):
    """What was copied in another app goes into the Feedback page, and from there, filled in, to the browser. What is
    too long for a link goes over the clipboard."""
    clipboard = "const {Clipboard, ClipboardType} = imports.gi.St; Clipboard.get_default()"

    def copied():
        m.shell(f"{clipboard}.get_text(ClipboardType.CLIPBOARD, (_, text) => global.copied = text); null")
        return m.shell("global.copied ?? ''")

    def in_the_link():
        link = re.search(r"github\.com/EricWang12/SameHands/issues/new\?(\S+)", m.run("sh", "-c", "pgrep -af issues/new; true"))
        return urllib.parse.parse_qs(link[1])["body"][0] if link else ""

    about = f"\n\n---\nSame Hands {m.run('samehands', '--version').split()[1]} (on) · Ubuntu "
    for words, arrives in (("⌘E does nothing in Notion & Co.\nOn a Mac it does.", in_the_link), ("It goes on.\n" * 300, copied)):
        m.window("org.gnome.TextEditor")
        text = f"{json.dumps(words.split(chr(10)))}.join(String.fromCharCode(10))"
        m.shell(f"{clipboard}.set_text(ClipboardType.CLIPBOARD, {text}); null")
        open_window(m)
        m.press("Feedback")
        m.press("What is wrong, or what is missing?")
        time.sleep(1)  # until the box has the keyboard
        m.tap("cmd+v")
        m.press("Continue on GitHub")
        m.says("It is open in your browser.")
        until(lambda: arrives().startswith(words.strip() + about), "all of it arrives", 10)
        until(lambda: "firefox" in m.front()[0], "the browser is in front", 30)
        m.close()


def check_password_box(m):
    """GNOME asks for a password while the window of Same Hands waits for new keys. The window gets nothing of it:
    the engine gives keys only to an app in front, and no app is in front then. The box gets all, from the first."""
    asks = "Main.actionMode === imports.gi.Shell.ActionMode.SYSTEM_MODAL"
    typed = "global.stage.key_focus?.get_text?.() ?? null"
    told = lambda: re.findall(r'member=FrontChanged\n +string "(.*)"', m.run("cat", "/tmp/told"))
    open_window(m)
    m.press("Shortcuts")
    m.press("Paste without formatting")
    m.says("Press new keys")
    before = m.ask(texts=True)
    m.press("Press new keys")
    m.says("Press the keys you want")
    m.run("sh", "-c", """dbus-monitor "interface='io.github.samehands.Shell',member='FrontChanged'" > /tmp/told 2>&1 &
        sleep 0.3; systemd-run --user --quiet --collect pkexec true""")
    try:
        until(lambda: m.shell(asks) and m.shell(typed) == "", "GNOME asks for a password", 10)
        until(lambda: told()[-1:] == [""], "no app is in front then")
        for k in ("a", "shift+b", "1"):
            m.tap(k)
        got = until(lambda: (t := m.shell(typed)) and t.endswith("1") and t, "it arrives in the box")
        if got != "aB1":
            raise Failed(f"the box got {got}, not aB1")
        m.tap("escape")
        until(lambda: not m.shell(asks), "Esc closes the box")
        until(lambda: told()[-1:] == ["samehands"], "the window is in front again")
        until(lambda: m.ask(texts=True) == before, "the window has recorded nothing")
    finally:
        m.run("sh", "-c", "pkill -x dbus-monitor; sudo pkill -x pkexec; true")


def check_keyboards(m):
    """Either keyboard with either shortcuts, chosen in the window, and ⌘ or the Windows key where the user wants
    it. The keys have the names of a Mac keyboard: on a Windows keyboard, cmd is the Windows key and opt is Alt.
    The way to a text console is the same with all of them."""
    works, places = "shortcuts work in your apps.", "Windows shortcuts work, with the keys in their new places."
    right = [("rcmd+k", "Super+k"), ("ropt+k", "Alt+k")]
    itself = [("cmd+k", "Super+k"), ("opt+left", "Alt+Left"), ("ctrl+c", "Ctrl+c"), *right]
    m.run("sh", "-c", f"rm -rf /tmp/kept; cp -a {SETTINGS} /tmp/kept")
    try:
        open_window(m)
        m.press("Setup")
        m.window("org.gnome.TextEditor")
        # The first row of each differs from what the keys did before, so it tells when the engine has read it.
        for choice, says, rows in (
            ("Windows keyboard", works, [("opt+c", "Ctrl+c"), ("opt+left", "Home"), ("cmd+left", "Ctrl+Left"), *right]),
            ("Windows layout", works, [("cmd+c", "Ctrl+c"), ("cmd+left", "Home"), ("opt+left", "Ctrl+Left"), *right]),
            ("Windows shortcuts", "These settings leave nothing to change.", itself),
            ("Mac keyboard", places, [("cmd+k", "Alt+k"), ("opt+k", "Super+k"), ("ctrl+c", "Ctrl+c"),
                                      ("cmd+left", "Alt+Left"), ("rcmd+k", "Alt+k"), ("ropt+k", "Super+k")]),
            ("Mac layout", "These settings leave nothing to change.", itself),
            ("Mac shortcuts", works, [("cmd+c", "Ctrl+c"), ("cmd+left", "Home"), ("opt+left", "Ctrl+Left"), *right]),
        ):
            m.press(choice)
            m.says(says)
            until(lambda: m.arrives(rows[0][0]) == rows[0][1], f"{choice}: {rows[0][0]} is {rows[0][1]}", 3)
            try:
                table(m, rows)
                text_console_and_back(m)
            except Failed as e:
                raise Failed(f"{choice}:\n    {e}")
    finally:
        m.run("sh", "-c", f"pkill -x samehands-setti; rm -rf {SETTINGS}; mv /tmp/kept {SETTINGS}")
    time.sleep(1.2)


def check_chosen_keyboards(m):
    """With several keyboards, the window lets the user choose. One that is left out works as without Same Hands."""
    usb, ps2, heading = "QEMU USB Keyboard", "PS/2 keyboard", "Use Same Hands on"
    ours = [("opt+left", "Ctrl+Left"), ("cmd+left", "Home"), ("a", "a")]
    itself = [("opt+left", "Alt+Left"), ("cmd+k", "Super+k"), ("a", "a")]

    def use(keyboard):
        m.screen = "screen" if keyboard == usb else None

    def keys(keyboard, rows):
        """From the first key on, also if nobody has typed on it for long."""
        use(keyboard)
        table(m, rows)

    def soon(keyboard, rows):
        use(keyboard)

        def changed():
            # What is pressed at the very moment at which a keyboard changes hands can get lost, also the mark.
            with contextlib.suppress(Failed):
                return m.arrives(rows[0][0]) == rows[0][1]
        until(changed, f"{keyboard}: {rows[0][0]} is {rows[0][1]}")
        table(m, rows)

    def restart(between="true"):
        m.run("sh", "-c", f"samehands stop; {between}; samehands start")
        until(lambda: m.run("samehands", "status").splitlines()[0].endswith(" on"), "the engine works", 10)

    def asks():
        return any(t.startswith(heading) for t in m.ask(texts=True))

    def typed():
        """The keys that are down on the keyboard of Same Hands."""
        return next(v for k, v in held(m).items() if k.startswith("Same Hands keyboard"))

    def plug(name, **where):
        def add():
            # One that was pulled out keeps its name for a moment.
            with contextlib.suppress(Failed):
                m.hardware("device_add", driver="usb-kbd", id=name, **where)
                return True
        until(add, f"{name} is plugged in")

    m.run("sh", "-c", f"rm -rf /tmp/kept; cp -a {SETTINGS} /tmp/kept")
    plug("chosen", display="screen")
    m.hardware("device_del", id="kbd0")
    try:
        restart("rm -f ~/.local/state/samehands/keyboards")
        m.window("org.gnome.TextEditor")
        soon(usb, ours)
        open_window(m)
        m.press("Setup")
        m.says("Your keyboard")
        time.sleep(2.5)
        if asks():
            raise Failed("it asks about a keyboard that nobody has typed on yet")
        m.window("org.gnome.TextEditor")
        keys(ps2, ours)
        m.says(heading, usb, ps2)
        for off, on in ((ps2, usb), (usb, ps2)):
            m.press(off)
            soon(off, itself)
            keys(on, ours)
            restart()
            soon(off, itself)
            soon(on, ours)
            m.press(off)
            soon(off, ours)

        # What is down on it at that moment comes up.
        use(usb)
        m.key("cmd", True)
        m.key("left", True)
        until(typed, "⌘← is down on our keyboard")
        m.press(usb)
        until(lambda: not typed(), "it is up")
        m.key("left", False)
        m.key("cmd", False)
        m.arrives()  # ⌘← has repeated.
        keys(ps2, ours)
        keys(usb, itself)

        # It is known in another port too.
        m.hardware("device_del", id="chosen")
        until(lambda: not asks(), "with one keyboard there is nothing to choose")
        plug("chosen", display="screen", port="4")
        m.says(heading, usb, ps2)
        soon(usb, itself)

        # Caps Lock is for all of them.
        for keyboard, letter, light in ((usb, "A", "1"), (ps2, "a", "0")):
            use(keyboard)
            m.tap("caps_lock")
            until(lambda: m.run("sh", "-c", "cat /sys/class/leds/*::capslock/brightness | sort -u") == light,
                  f"each light is {light}")
            m.arrives()  # The key itself.
            for each in (ps2, usb):
                keys(each, [("a", letter)])

        plug("same")
        m.says(f"{usb} (2)", "Two of the same model are on or off together.")
        m.hardware("device_del", id="same")
        m.press(usb)
        soon(usb, ours)
        keys(ps2, ours)
    finally:
        m.screen = None
        for name in ("chosen", "same"):
            with contextlib.suppress(Failed):
                m.hardware("device_del", id=name)
        plug("kbd0")
        m.run("sh", "-c", f"pkill -x samehands-setti; rm -rf {SETTINGS}; mv /tmp/kept {SETTINGS}")
    time.sleep(1.2)


def at_the_screen(m):
    """Whose desktop is on the screen: a user's, or the login screen."""
    now = m.run("loginctl", "show-seat", "seat0", "--property=ActiveSession", "--value")
    return m.run("loginctl", "show-session", now, "--property=Name", "--value")


def check_two_people(m):
    """Two people share the computer, and both are signed in. The keys are for the one at the screen, with that
    person's shortcuts; the Same Hands of the other one leaves the keyboards alone and hears nothing."""
    if not m.run("sh", "-c", "id -u second 2>/dev/null; true"):
        raise Skipped(f"there is no second person: vm.sh second {m.name}")
    ours = [("cmd+c", "Ctrl+c"), ("opt+left", "Ctrl+Left"), ("a", "a")]
    itself = [("cmd+k", "Super+k"), ("opt+left", "Alt+Left"), ("a", "a")]
    away, first = ["inactive", "session"], on_the_screen(m)

    def slowly(text):
        for k in text:
            m.tap(k)
            time.sleep(0.1)
        m.tap("return")

    def signs_in():
        # What is typed before the login screen is ready gets lost.
        m.tap("escape")
        time.sleep(1)
        slowly("second")
        time.sleep(1.5)
        slowly("second")
        with contextlib.suppress(Failed):
            return until(lambda: at_the_screen(m) == "second", "the second person signs in", 8)

    def change(leaves, console, comes):
        m.tap(f"ctrl+opt+f{console[3:]}")
        until(lambda: at_the_screen(m) == comes.user, f"{comes.user} is at the screen")
        leaves.ask(keys=True)  # Ctrl and Alt, from when they were still there.

    def hears_nothing(of):
        until(lambda: status(of) == away, f"the engine of {of.user} knows that it is not its turn")
        if keys := [k for k in of.ask(keys=True) if k.startswith("v+")]:
            raise Failed(f"the window of {of.user} got {keys}")

    # The first person leaves while their window waits for new keys.
    open_window(m)
    m.press("Shortcuts")
    m.press("Paste without formatting")
    m.says("Press new keys")
    before = m.ask(texts=True)
    m.press("Press new keys")
    m.says("Press the keys you want")
    other = None
    try:
        m.shell("import('resource:///org/gnome/shell/misc/systemActions.js')"
                ".then(a => a.getDefault().activateSwitchUser()); null")
        until(lambda: at_the_screen(m).startswith("gdm"), "the login screen comes", 15)
        hears_nothing(m)
        until(signs_in, "the second person is in", 60)
        until(lambda: m.run("sh", "-c", "pgrep -u second -x gjs; true"), "their desktop is ready", 20)
        second = on_the_screen(m)
        other = Machine(m.name, "second", m)
        until(lambda: other.shell("Main.layoutManager._startingUp") is False, "their desktop has started", 20)

        # They have never turned Same Hands on.
        other.window("org.gnome.TextEditor")
        table(other, itself)
        hears_nothing(m)
        other.run("samehands", "turn-on")
        until(lambda: status(other) == ["active", ""], "they have turned it on", 10)
        until(lambda: other.arrives("opt+left") == "Ctrl+Left", "their shortcuts work", 3)
        table(other, ours)
        hears_nothing(m)

        # The first one comes back, and the window has recorded nothing of all that.
        change(other, first, m)
        m.tap("escape")
        unlock(m)
        until(lambda: status(m) == ["active", ""], "their engine goes on")
        until(lambda: m.ask(texts=True) == before, "the window has recorded nothing")
        m.window("org.gnome.TextEditor")
        table(m, ours)
        hears_nothing(other)

        # Once more in each direction, now with both engines.
        change(m, second, other)
        other.window("org.gnome.TextEditor")
        table(other, ours)
        hears_nothing(m)
        other.run("samehands", "turn-off")
        until(lambda: other.arrives("opt+left") == "Alt+Left", "they have turned it off", 3)
        table(other, itself)
        hears_nothing(m)
        change(other, first, m)
        m.window("org.gnome.TextEditor")
        table(m, ours)
    finally:
        if other:
            with contextlib.suppress(Failed):
                other.run("samehands", "turn-off")
            other.agent.stdin.close()
        with contextlib.suppress(Failed):
            m.run("sudo", "loginctl", "terminate-user", "second")
        # The login screen comes then, whoever was at the screen. While it starts it hears no keys, and takes the
        # screen once more.
        start = home = time.monotonic()
        while time.monotonic() - home < 4 and time.monotonic() - start < 40:
            if at_the_screen(m) != m.user:
                m.tap(f"ctrl+opt+f{first[3:]}")
                home = time.monotonic()
            time.sleep(0.5)
        m.ask(keys=True)
        if m.shell("Main.sessionMode.isLocked"):
            m.tap("escape")
            unlock(m)


def check_command_line(m):
    """The same from a terminal."""
    m.window("org.gnome.TextEditor")
    for command, says, left in (("turn-off", "off", "Alt+Left"), ("turn-on", "on", "Ctrl+Left"),
                                ("stop", "not running", "Alt+Left"), ("start", "on", "Ctrl+Left")):
        with our_extension_goes(m) if command == "turn-off" else contextlib.nullcontext():
            m.run("samehands", command)
            until(lambda: m.run("samehands", "status").splitlines()[0].split(None, 2)[2].startswith(says),
                  f"{command}: {says}", 10)
        # The engine lets the desktop get to know its keyboard before it takes the others.
        until(lambda: m.arrives("opt+left") == left, f"{command}: ⌥← is {left}", 3)
        table(m, [("a", "a")])


CHECKS = {n[6:]: f for n, f in list(globals().items()) if n.startswith("check_")}


def main():
    names = [a for a in sys.argv[2:] if not a.startswith("-")] or list(CHECKS)
    m, bad, skipped = Machine(sys.argv[1]), [], 0
    if m.shell("Main.sessionMode.isLocked"):
        m.tap("escape")
        unlock(m)
    for name in names:
        start = time.monotonic()
        try:
            m.close()
            CHECKS[name](m)
            clean(m)
            print(f"ok      {name} ({time.monotonic() - start:.1f} s)", flush=True)
        except Skipped as e:
            skipped += 1
            print(f"skipped {name}: {e}", flush=True)
        except Failed as e:
            bad.append(name)
            print(f"FAILED  {name}\n    {e}", flush=True)
            m.picture(f"{VMS}/{m.name}/{name}.png")
            for k in ("cmd", "opt", "ctrl", "shift", "rcmd", "rshift"):
                m.key(k, False)
            m.shell("Main.overview.hide(); Main.screenshotUI.close(); null")
            if m.shell("Main.sessionMode.isLocked"):
                m.tap("escape")
                unlock(m)
            if "-k" not in sys.argv:
                break
            try:
                clean(m)
            except Failed as e:
                print(f"    and {e}", flush=True)
    m.ask(close=True)
    print(f"{len(names) - len(bad) - skipped} of {len(names)} good on {m.name}" + (f", {skipped} skipped" if skipped else ""))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
