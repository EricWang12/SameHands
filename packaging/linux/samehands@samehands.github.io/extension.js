// The desktop's side of Same Hands: tells its engine which app is in front, and does to windows what only
// the desktop can do. It sees no keys, and it tells nobody the titles of windows.
//
// It stays on while the screen is locked ("unlock-dialog") to say that no app is in front then.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const NAME = 'io.github.samehands.Shell';
const PATH = '/io/github/samehands/Shell';
const APP = '<arg type="s" direction="out" name="class"/><arg type="u" direction="out" name="pid"/>' +
    '<arg type="s" direction="out" name="name"/>';
const REPEAT = '<arg type="u" direction="out" name="delay"/><arg type="u" direction="out" name="interval"/>';
// Made once. GLib remembers a description by its address and never hears that one is gone: with a new one
// each time GNOME turns us on, it reads freed memory, and the desktop crashes.
const INTERFACE = Gio.DBusInterfaceInfo.new_for_xml(`<node><interface name="${NAME}">
    <method name="Front">${APP}</method>
    <method name="Apps"><arg type="a(sus)" direction="out" name="apps"/></method>
    <method name="Keyboard">${REPEAT}</method>
    <method name="Do">
        <arg type="s" direction="in" name="what"/><arg type="b" direction="out" name="done"/>
    </method>
    <method name="Open">
        <arg type="as" direction="in" name="apps"/><arg type="b" direction="out" name="done"/>
    </method>
    <method name="Raise"><arg type="u" direction="in" name="pid"/></method>
    <signal name="FrontChanged">${APP}</signal>
    <signal name="KeyboardChanged">${REPEAT}</signal>
    <signal name="Gone"/>
</interface></node>`);

const appOf = window => Shell.WindowTracker.get_default().get_window_app(window);
const nameOf = window => appOf(window)?.get_name() ?? '';
const describe = window =>
    window ? [window.get_wm_class() ?? '', Math.max(window.get_pid(), 0), nameOf(window)] : ['', 0, ''];

// The window that the keys go to. In the overview, on the lock screen, and in a dialog of the desktop itself,
// such as the one that asks for an administrator's password, they go to the desktop.
function frontWindow() {
    if (Main.sessionMode.isLocked || Main.overview.visible || Main.actionMode === Shell.ActionMode.SYSTEM_MODAL)
        return null;
    return global.display.focus_window;
}

function isMaximized(window) {
    // GNOME 49 took the directions out of these.
    return window.is_maximized ? window.is_maximized() : window.get_maximized() === 3;
}

const toggleMaximized = window => {
    const both = window.is_maximized ? [] : [3];
    if (isMaximized(window))
        window.unmaximize(...both);
    else
        window.maximize(...both);
};

function cycle(window, step) {
    const here = global.workspace_manager.get_active_workspace();
    const windows = appOf(window).get_windows().filter(w => w.located_on_workspace(here) && !w.skip_taskbar);
    windows.sort((a, b) => a.get_stable_sequence() - b.get_stable_sequence());
    const next = windows[(windows.indexOf(window) + step + windows.length) % windows.length];
    if (next)
        Main.activateWindow(next);
}

const minimize = windows => windows.filter(w => w.can_minimize()).forEach(w => w.minimize());
const others = window =>
    global.workspace_manager.get_active_workspace().list_windows()
        .filter(w => !w.skip_taskbar && appOf(w) !== appOf(window));

// The names are those of the actions in Same Hands' settings (`builtin = "…"`).
const DEEDS = {
    close: window => window.delete(global.get_current_time()),
    minimize: window => minimize([window.find_root_ancestor()]),
    maximize_toggle: window => toggleMaximized(window.find_root_ancestor()),
    fullscreen_toggle: window => {
        const root = window.find_root_ancestor();
        if (root.is_fullscreen())
            root.unmake_fullscreen();
        else
            root.make_fullscreen();
    },
    quit_app: window => appOf(window).request_quit(),
    close_app_windows: window => appOf(window).get_windows().forEach(w => w.delete(global.get_current_time())),
    hide_app: window => minimize(appOf(window).get_windows()),
    minimize_app_windows: window => minimize(appOf(window).get_windows()),
    hide_others: window => minimize(others(window)),
    cycle_app_windows: window => cycle(window, 1),
    cycle_app_windows_back: window => cycle(window, -1),
};

export default class SameHandsExtension extends Extension {
    enable() {
        this._keyboard = new Gio.Settings({schema_id: 'org.gnome.desktop.peripherals.keyboard'});
        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._object.export(Gio.DBus.session, PATH);
        const look = () => this._lookLater();
        global.display.connectObject('notify::focus-window', look, this);
        Main.sessionMode.connectObject('updated', look, this);
        Main.overview.connectObject('showing', look, 'hidden', look, this);
        // A dialog of the desktop opens and closes. It can open over a menu, and then only the focus moves.
        Main.layoutManager.connectObject('system-modal-opened', look, this);
        global.stage.connectObject('notify::is-grabbed', look, 'notify::key-focus', look, this);
        this._keyboard.connectObject('changed', () => this._tellKeyboard(), this);
        this._told = '';
        this._tellKeyboard();
        this._tellFront();
    }

    disable() {
        global.display.disconnectObject(this);
        Main.sessionMode.disconnectObject(this);
        Main.overview.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        global.stage.disconnectObject(this);
        this._keyboard.disconnectObject(this);
        if (this._later)
            GLib.source_remove(this._later);
        this._emit('Gone', '()', []);
        this._object.unexport();
        this._later = this._object = this._keyboard = this._told = null;
    }

    // Between two windows there is a moment without any.
    _lookLater() {
        this._later ??= GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            this._later = null;
            this._tellFront();
            return GLib.SOURCE_REMOVE;
        });
    }

    _tellFront() {
        const front = this.Front();
        const text = JSON.stringify(front);
        if (text === this._told)
            return;
        this._told = text;
        this._emit('FrontChanged', '(sus)', front);
    }

    _tellKeyboard() {
        this._emit('KeyboardChanged', '(uu)', this.Keyboard());
    }

    _emit(signal, type, values) {
        this._object.emit_signal(signal, new GLib.Variant(type, values));
    }

    Front() {
        return describe(frontWindow());
    }

    Apps() {
        return Shell.AppSystem.get_default().get_running()
            .map(app => app.get_windows()[0]).filter(window => window).map(describe);
    }

    Keyboard() {
        if (!this._keyboard.get_boolean('repeat'))
            return [0, 0];
        return [this._keyboard.get_uint('delay'), this._keyboard.get_uint('repeat-interval')];
    }

    Do(what) {
        const window = frontWindow();
        // The icons on the desktop are a window too, but not one to close or to put away.
        if (!window || window.find_root_ancestor().skip_taskbar || !Object.hasOwn(DEEDS, what))
            return false;
        DEEDS[what](window);
        return true;
    }

    // The first of these apps that is installed. One that runs comes to the front.
    Open(apps) {
        if (Main.sessionMode.isLocked)
            return false;
        const system = Shell.AppSystem.get_default();
        const app = apps.map(id => system.lookup_app(id)).find(found => found);
        app?.activate();
        return app !== undefined;
    }
    // Over the other windows, but without the keyboard: for a window that asks about the one in front.
    Raise(pid) {
        global.get_window_actors().map(actor => actor.meta_window)
            .filter(window => window.get_pid() === pid && !window.minimized).forEach(window => window.raise());
    }
}
