#!/usr/bin/env python3
"""Runs inside the test machine, in the desktop session, and does what `check.py` asks for: one JSON object
per line comes in, one goes out.

    {"window": "org.gnome.TextEditor"}  open a window that says so, and tell the keys that arrive in it
    {"keys": true}                      the keys since the last time
    {"eval": "Main.overview.visible"}   ask GNOME Shell
    {"run": ["ls"]}                     run a program
    {"texts": true}                     what the window of Same Hands says, as a screen reader hears it
    {"press": "Shortcuts"}              press the button in it that is called so, or starts so; a box gets the cursor
    {"close": true}                     close all windows
"""
import json
import os
import queue
import subprocess
import sys
import threading

WINDOW = r"""
import sys, gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, GLib, Gtk
name = sys.argv[1]
GLib.set_prgname(name)
def activate(app):
    w = Gtk.ApplicationWindow(application=app, title=name, default_width=700, default_height=420)
    w.set_child(Gtk.Label(label=name))
    keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
    def tell(kind, keyval, state):
        # X11 also shows apps the key that means nothing to anybody, which the engine puts between others.
        if not keyval:
            return True
        mods = [n for m, n in ((Gdk.ModifierType.CONTROL_MASK, "Ctrl"), (Gdk.ModifierType.ALT_MASK, "Alt"),
                (Gdk.ModifierType.SHIFT_MASK, "Shift"), (Gdk.ModifierType.SUPER_MASK, "Super")) if state & m]
        print("+".join([kind, *mods, Gdk.keyval_name(keyval) or str(keyval)]), flush=True)
        return True
    keys.connect("key-pressed", lambda c, v, code, s: tell("v", v, s))
    keys.connect("key-released", lambda c, v, code, s: tell("^", v, s))
    w.add_controller(keys)
    for p in ("maximized", "fullscreened", "is-active"):
        w.connect("notify::" + p, lambda w, p: print("=" + p.name, w.get_property(p.name), flush=True))
    w.present()
dotted = Gtk.Application.id_is_valid(name)
from gi.repository import Gio
app = Gtk.Application(application_id=name if dotted else None, flags=Gio.ApplicationFlags.NON_UNIQUE)
app.connect("activate", activate)
app.run([])
"""

# What the programs of the desktop have in their environment, and a remote shell has not.
shell = subprocess.run(["pgrep", "-u", str(os.getuid()), "-o", "gnome-shell"], capture_output=True, text=True, check=True)
with open(f"/proc/{shell.stdout.strip()}/environ", encoding="utf-8") as f:
    desktop = dict(v.split("=", 1) for v in f.read().split("\0") if "=" in v)
runtime = f"/run/user/{os.getuid()}"
os.environ.update({k: v for k, v in desktop.items() if k.startswith("XDG_")})
os.environ.update(XDG_RUNTIME_DIR=runtime, DBUS_SESSION_BUS_ADDRESS=f"unix:path={runtime}/bus")
if desktop.get("XDG_SESSION_TYPE") == "x11":
    os.environ.update(DISPLAY=":0", XAUTHORITY=f"{runtime}/gdm/Xauthority", GDK_BACKEND="x11")
else:
    os.environ.update(WAYLAND_DISPLAY="wayland-0")
    # Programs have X11 as well, and our window needs it: GNOME 46 never tells a window what is on the clipboard
    # when it asks after it got the keyboard.
    session = subprocess.check_output(["systemctl", "--user", "show-environment"], text=True)
    os.environ.update(v.split("=", 1) for v in session.splitlines() if v.startswith(("DISPLAY=", "XAUTHORITY=")))

windows, seen = [], queue.Queue()


def listen(p):
    for line in p.stdout:
        seen.put(line.strip())


def ask_shell(js):
    out = subprocess.run(["gdbus", "call", "--session", "-d", "org.gnome.Shell", "-o", "/org/gnome/Shell",
                          "-m", "org.gnome.Shell.Eval", js], capture_output=True, text=True, check=False).stdout
    good, _, text = out.strip()[1:-1].partition(", ")
    if good != "true":
        return {"error": out.strip()}
    text = text[1:-1].encode("latin-1", "backslashreplace").decode("unicode_escape") if "\\" in text else text[1:-1]
    return json.loads(text) if text else None


def controls():
    """The controls of our window, with what they say, and whether they are ready: not grey."""
    import gi
    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi
    subprocess.run(["gdbus", "call", "--session", "-d", "org.a11y.Bus", "-o", "/org/a11y/bus", "-m",
                    "org.freedesktop.DBus.Properties.Set", "org.a11y.Status", "IsEnabled", "<true>"],
                   capture_output=True, check=True)
    screen = Atspi.get_desktop(0)
    screen.clear_cache()
    apps = [screen.get_child_at_index(i) for i in range(screen.get_child_count())]
    todo = [a for a in apps if a and a.get_name() == "samehands-settings"]
    while todo:
        c = todo.pop()
        if c:
            yield c, c.get_name() or "", c.get_state_set().contains(Atspi.StateType.SENSITIVE)
            todo += [c.get_child_at_index(i) for i in reversed(range(c.get_child_count()))]


def press(name):
    found = [(c, text) for c, text, ready in controls() if ready and c.get_action_iface() and c.get_n_actions()]
    for good in (lambda t: t == name, lambda t: t.startswith(name)):
        for c, text in found:
            if good(text):
                return c.grab_focus() if c.get_role_name() in ("entry", "text") else c.do_action(0)
    return False


def answer(q):
    if "window" in q:
        p = subprocess.Popen([sys.executable, "-c", WINDOW, q["window"]], stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL, text=True)
        windows.append(p)
        threading.Thread(target=listen, args=(p,), daemon=True).start()
        return True
    if "keys" in q:
        got = []
        try:
            got.append(seen.get(timeout=q.get("wait", 0)))
            while True:
                got.append(seen.get_nowait())
        except queue.Empty:
            return got
    if "eval" in q:
        return ask_shell(q["eval"])
    if "run" in q:
        p = subprocess.run(q["run"], capture_output=True, text=True, check=False)
        return [p.returncode, p.stdout, p.stderr]
    if "texts" in q or "press" in q:
        from gi.repository import GLib
        try:
            return press(q["press"]) if "press" in q else [text for _, text, _ in controls() if text]
        except GLib.Error:  # a control went away while we looked
            return [] if "texts" in q else False
    if "close" in q:
        for p in windows:
            p.kill()
            p.wait()
        windows.clear()
        return True
    raise ValueError(q)


for line in sys.stdin:
    try:
        print(json.dumps({"ok": answer(json.loads(line))}), flush=True)
    except Exception as e:  # the driver shows it
        print(json.dumps({"error": repr(e)}), flush=True)
answer({"close": True})
