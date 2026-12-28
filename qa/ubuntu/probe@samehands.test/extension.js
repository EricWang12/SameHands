import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

// `org.gnome.Shell.Eval` answers only in this mode.
export default class Probe extends Extension {
    enable() {
        global.context.unsafe_mode = true;
    }

    disable() {
        global.context.unsafe_mode = false;
    }
}
