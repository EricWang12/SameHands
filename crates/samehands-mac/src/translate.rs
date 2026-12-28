//! From the keys of the keyboard to the events that the Mac gets instead: the engine, with the places of
//! the keys in front of it. Pure.

use crate::event::{self, Held, Raw};
use samehands_core::binding::{Call, Script, ScriptEvent};
use samehands_core::context::ContextView;
use samehands_core::normalize::Places;
use samehands_core::{Control, Engine, EngineConfig, EngineEvent, Key, KeySet, OutBuf, OutOp, RunMode};
use std::sync::Arc;

impl Raw {
    /// The same key once more, as a new event.
    pub fn itself(&self) -> Out {
        Out::Key { code: self.code, down: self.is_down(), flags: self.flags, repeats: false }
    }
}

/// What comes of it, in this order.
#[derive(Clone, PartialEq, Debug)]
pub enum Out {
    /// The event itself, as it is.
    Same,
    Key {
        code: u16,
        down: bool,
        flags: u64,
        repeats: bool,
    },
    /// Typed in one go, whatever the keyboard's layout.
    Text(String),
    /// This many milliseconds, before what follows.
    Wait(u32),
    Call(Call),
    Notice(Arc<str>),
}

/// The most that one event can type.
const TEXT: usize = 20;

pub struct Translator {
    engine: Engine,
    places: Places,
    ops: OutBuf,
    held: Held,
    /// The keys that the Mac believes to be down.
    down: KeySet,
    /// Caps Lock is on, Fn is held: only the keyboard's own events say so.
    own: u64,
}

impl Translator {
    pub fn new(cfg: Arc<EngineConfig>) -> Translator {
        Translator {
            engine: Engine::new(cfg),
            places: Places::default(),
            ops: OutBuf::new(),
            held: Held::default(),
            down: KeySet::EMPTY,
            own: 0,
        }
    }

    pub fn key(&mut self, raw: &Raw, context: ContextView) -> Vec<Out> {
        let (key, mut out) = (Key::from_kvk(raw.code), Vec::new());
        self.own = raw.flags & event::CAPS_LOCK
            | match key.map_or(0, event::of_key) & event::FN {
                0 => raw.flags & event::FN,
                // An arrow always says Fn.
                _ => self.own & event::FN,
            };
        for (modifier, up) in self.held.missed(raw, key) {
            self.feed(modifier, up, raw, context, false, &mut out);
        }
        let Some(key) = key.filter(|k| !matches!(*k, Key::CapsLock | Key::Fn)) else {
            out.push(self.pass(raw));
            return out;
        };
        self.feed(key, self.held.came_up(key, raw), raw, context, true, &mut out);
        out
    }

    /// The flags of what the mouse does meanwhile: Ctrl and a click are ⌘ and a click as well.
    pub fn mouse(&self, flags: u64) -> u64 {
        let ours = self.held_flags();
        if event::same_modifiers(ours, flags) { flags } else { flags & !event::MODIFIERS | ours }
    }

    pub fn control(&mut self, c: Control) -> Vec<Out> {
        let mut out = Vec::new();
        self.engine.on_control(c, &mut self.ops);
        self.take(None, &mut out);
        out
    }

    pub fn next_event(&mut self) -> Option<EngineEvent> {
        self.engine.pop_event()
    }

    pub fn run_mode(&self) -> RunMode {
        self.engine.run_mode()
    }

    /// Nothing is held or waits for its time.
    pub fn is_idle(&self) -> bool {
        self.engine.is_idle()
    }

    /// One key of the keyboard goes through the engine. `itself`: it is the key of the event `raw`.
    fn feed(
        &mut self,
        key: Key,
        up: bool,
        raw: &Raw,
        context: ContextView,
        itself: bool,
        out: &mut Vec<Out>,
    ) {
        self.held.note(key, up);
        let map = &self.engine.config().clone().below_hook;
        let Some(input) = self.places.input(key, up, raw.t_ms, map) else { return };
        self.engine.on_key(input, context, &mut self.ops);
        self.take(Some((input.os_key, up, itself.then_some(raw))), out);
    }

    /// A key that no shortcut can have: only what is held may differ.
    fn pass(&self, raw: &Raw) -> Out {
        let ours = self.held_flags();
        if event::same_modifiers(ours, raw.flags) {
            return Out::Same;
        }
        let flags = raw.flags & !event::MODIFIERS | ours;
        Out::Key { code: raw.code, down: raw.is_down(), flags, repeats: false }
    }

    fn held_flags(&self) -> u64 {
        self.down.iter().filter_map(event::of_modifier).fold(0, |a, b| a | b)
    }

    /// `None` for a key that no Mac has.
    fn press(&mut self, key: Key, down: bool) -> Option<Out> {
        let code = key.kvk()?;
        let news = if down { self.down.insert(key) } else { self.down.remove(key) };
        let flags = self.held_flags() | self.own | event::of_key(key) | event::ALWAYS;
        Some(Out::Key { code, down, flags, repeats: down && !news })
    }

    /// `native`: the key itself, whether it came up, and the event it is of.
    fn take(&mut self, native: Option<(Key, bool, Option<&Raw>)>, out: &mut Vec<Out>) {
        let ops: Vec<OutOp> = self.ops.drain().collect();
        self.ops.clear();
        for op in ops {
            match op {
                OutOp::Native => {
                    let Some((key, up, raw)) = native else { continue };
                    let o = self.press(key, !up);
                    let same = |r: &&Raw| {
                        matches!(&o, Some(Out::Key { code, flags: f, .. })
                            if *code == r.code && event::same_modifiers(*f, r.flags))
                    };
                    let same = raw.filter(same).is_some();
                    out.extend(if same { Some(Out::Same) } else { o });
                }
                OutOp::Down(k) => out.extend(self.press(k, true)),
                OutOp::Up(k) => out.extend(self.press(k, false)),
                // It keeps the Start menu closed; a Mac has nothing like that.
                OutOp::Mask | OutOp::LedgerClear(_) => {}
                OutOp::Script(s) => self.script(&s, out),
                OutOp::Call(c) => out.push(Out::Call(c)),
                OutOp::Notify(n) => out.push(Out::Notice(n)),
            }
        }
    }

    fn script(&mut self, script: &Script, out: &mut Vec<Out>) {
        let mut text: Vec<u16> = Vec::new();
        let flush = |text: &mut Vec<u16>, out: &mut Vec<Out>| {
            let all: Vec<char> = char::decode_utf16(text.drain(..)).filter_map(Result::ok).collect();
            let mut part = String::new();
            for c in all {
                if part.encode_utf16().count() + c.len_utf16() > TEXT {
                    out.push(Out::Text(std::mem::take(&mut part)));
                }
                part.push(c);
            }
            if !part.is_empty() {
                out.push(Out::Text(part));
            }
        };
        for e in script.events() {
            if let ScriptEvent::Unicode { unit, up } = e {
                text.extend((!up).then_some(unit));
                continue;
            }
            flush(&mut text, out);
            match e {
                ScriptEvent::Key { key, up } => out.extend(self.press(key, !up)),
                ScriptEvent::WaitMs(ms) => out.push(Out::Wait(ms)),
                ScriptEvent::Unicode { .. } => {}
            }
        }
        flush(&mut text, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Kind;
    use crate::pretend::{Keyboard, told};
    use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, compile, with_builtins};
    use samehands_core::context::AppFacts;
    use samehands_core::{Key, Os};

    /// A keyboard on a Mac, and what comes of it.
    struct Hands {
        translator: Translator,
        context: ContextView,
        keyboard: Keyboard,
    }

    const WINDOWS: &str = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n";

    fn hands(settings: &str, app: &str) -> Hands {
        let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, settings)]);
        let cfg = compile(&files, &HostFacts::on(Os::Macos), &AdvisoryFacts::default(), 1, false).config;
        let (id, _, flags, _) =
            cfg.resolver.resolve(&AppFacts { window_class: app.into(), ..Default::default() });
        let context = ContextView { id, flags, generation: cfg.generation };
        Hands { translator: Translator::new(cfg), context, keyboard: Keyboard::default() }
    }

    impl Hands {
        fn press(&mut self, keys: &str) -> String {
            let raw = self.keyboard.press(keys);
            told(&raw.iter().flat_map(|r| self.translator.key(r, self.context)).collect::<Vec<_>>())
        }

        /// A key by its code alone, with what is held.
        fn code(&mut self, code: u16, kind: Kind) -> String {
            let raw = Raw { code, kind, ..self.keyboard.press("*KeyA")[0] };
            told(&self.translator.key(&raw, self.context))
        }
    }

    #[test]
    fn what_nobody_changes_is_the_event_itself() {
        let mut h = hands(WINDOWS, "");
        assert_eq!(h.press("+KeyA *KeyA -KeyA"), "same same same");
        assert_eq!(h.press("+ShiftLeft +KeyA -KeyA -ShiftLeft"), "same same same same");
        assert_eq!(h.press("+F5 -F5 +Numpad1 -Numpad1"), "same same same same");
        // With the Mac's own shortcuts on its own keyboard there is nothing at all to do.
        let mut h = hands("version = 1\n[profile]\nkeyboard = \"apple\"\n", "");
        let all = "+MetaLeft +KeyC -KeyC +Tab -Tab -MetaLeft +AltLeft +ArrowLeft -ArrowLeft -AltLeft";
        assert_eq!(h.press(all), ["same"; 10].join(" "));
    }

    #[test]
    fn control_is_command() {
        let mut h = hands(WINDOWS, "");
        assert_eq!(
            h.press("+ControlLeft +KeyC *KeyC -KeyC -ControlLeft"),
            "+MetaLeft/cmd +KeyC/cmd +KeyC/cmd -KeyC/cmd -MetaLeft/"
        );
        // The shell's own.
        let mut h = hands(WINDOWS, "com.apple.Terminal");
        assert_eq!(
            h.press("+ControlLeft +KeyC -KeyC -ControlLeft"),
            "+MetaLeft/cmd -MetaLeft/ +ControlLeft/ctrl same same -ControlLeft/ +MetaLeft/cmd -MetaLeft/"
        );
    }

    #[test]
    fn an_arrow_says_that_it_is_one() {
        let mut h = hands(WINDOWS, "");
        let out = h.press("+Home -Home");
        assert!(out.contains("+ArrowLeft/cmd+fn+pad -ArrowLeft/cmd+fn+pad"), "{out}");
        assert!(out.ends_with("-MetaLeft/"), "{out}");
        let out = h.press("+ControlLeft +ArrowRight -ArrowRight -ControlLeft");
        assert!(out.contains("+ArrowRight/opt+fn+pad"), "{out}");
    }

    #[test]
    fn the_app_switcher_stays_open_while_alt_is_down() {
        let mut h = hands(WINDOWS, "");
        assert_eq!(
            h.press("+AltLeft +Tab -Tab"),
            "same -AltLeft/ +MetaLeft/cmd +Tab/cmd -Tab/cmd",
            "the Mac never sees ⌥⌘Tab"
        );
        assert_eq!(h.press("+Tab -Tab -AltLeft"), "+Tab/cmd -Tab/cmd -MetaLeft/");
    }

    #[test]
    fn the_side_of_a_modifier_is_kept() {
        let mut h = hands(WINDOWS, "");
        let raw = h.keyboard.press("+ControlRight");
        let out = h.translator.key(&raw[0], h.context);
        let [Out::Key { code, flags, .. }] = out[..] else { panic!("{out:?}") };
        assert_eq!(flags & 0x18, if code == Key::MetaRight.kvk().unwrap() { 0x10 } else { 0x8 });
    }

    /// Remote desktops and tools for testing leave out which of two it is.
    #[test]
    fn modifiers_without_a_side() {
        let mut h = hands(WINDOWS, "");
        h.keyboard.silent = true;
        assert_eq!(
            h.press("+ControlLeft +ShiftLeft +KeyT -KeyT -ShiftLeft -ControlLeft"),
            "+MetaLeft/cmd +ShiftLeft/shift+cmd +KeyT/shift+cmd -KeyT/shift+cmd -ShiftLeft/cmd -MetaLeft/"
        );
        assert!(h.translator.is_idle());
    }

    #[test]
    fn keys_that_we_do_not_know_have_the_right_flags_too() {
        let mut h = hands(WINDOWS, "");
        h.press("+ControlLeft");
        assert_eq!(h.code(0x34, Kind::Down), "+0x34/cmd");
        h.press("-ControlLeft");
        assert_eq!(h.code(0x34, Kind::Down), "same");
    }

    /// A Mac tells of Caps Lock only that it is on or off, never that the key is down.
    #[test]
    fn caps_lock_and_fn_are_the_macs() {
        let mut h = hands(WINDOWS, "");
        h.keyboard.caps = true;
        assert_eq!(h.code(Key::CapsLock.kvk().unwrap(), Kind::Flags), "same");
        assert_eq!(h.press("+KeyA -KeyA"), "same same");
        let out = h.press("+Home -Home");
        assert!(out.contains("+ArrowLeft/caps+cmd+fn+pad"), "{out}");
        h.keyboard.caps = false;
        assert_eq!(h.press("+Fn +KeyE -KeyE -Fn"), "same same same same");
        assert_eq!(h.press("+ControlLeft +Fn +KeyE -KeyE -Fn -ControlLeft").matches("/cmd+fn").count(), 3);
    }

    #[test]
    fn the_mouse_gets_the_same_modifiers() {
        let mut h = hands(WINDOWS, "");
        let click = event::ALWAYS;
        assert_eq!(h.translator.mouse(click), click);
        h.press("+ControlLeft");
        let held = h.translator.mouse(click | event::CONTROL | 0x1);
        assert_eq!(held, click | event::COMMAND | 0x8, "Ctrl and a click add to what is chosen");
        h.press("-ControlLeft +ShiftLeft");
        let held = click | event::SHIFT | 0x2;
        assert_eq!(h.translator.mouse(held), held);
    }

    /// While a password is typed, a Mac tells nobody about the keys.
    #[test]
    fn a_modifier_that_came_up_without_a_word() {
        let mut h = hands(WINDOWS, "");
        assert_eq!(h.press("+ControlLeft"), "+MetaLeft/cmd");
        h.keyboard.held.clear();
        assert_eq!(h.press("+KeyA -KeyA"), "-MetaLeft/ same same");
        assert!(h.translator.is_idle());
        // And one that went down.
        h.keyboard.held.insert(Key::ControlLeft);
        assert_eq!(h.press("+KeyC -KeyC -ControlLeft"), "+MetaLeft/cmd +KeyC/cmd -KeyC/cmd -MetaLeft/");
        // The other of two equal ones is still down.
        h.press("+ShiftLeft +ShiftRight");
        h.keyboard.held.remove(Key::ShiftLeft);
        assert_eq!(h.press("+KeyA -KeyA"), "-ShiftLeft/shift same same");
        assert_eq!(h.press("-ShiftRight"), "same");
        assert!(h.translator.is_idle());
    }

    /// On an Apple keyboard, the keys beside the space bar can go by where they are on a PC's.
    #[test]
    fn keys_in_other_places() {
        let mut h = hands(&WINDOWS.replace("\"pc\"", "\"apple\""), "");
        // What is the Alt key's place on a PC says Command here.
        assert_eq!(h.press("+MetaLeft +F4 -F4 -MetaLeft"), {
            "+AltLeft/opt -AltLeft/ +MetaLeft/cmd +KeyQ/cmd -KeyQ/cmd -MetaLeft/ +AltLeft/opt -AltLeft/"
        });
        assert!(h.translator.is_idle());
    }

    #[test]
    fn a_key_that_no_mac_has_does_nothing() {
        let row = "[bind]\n\"ctrl+j\" = { send = \"macos:playpause\" }\n";
        let mut h = hands(&format!("{WINDOWS}convention = \"win\"\n{row}"), "");
        assert_eq!(
            h.press("+ControlLeft +KeyJ -KeyJ -ControlLeft"),
            "+MetaLeft/cmd -MetaLeft/ +MetaLeft/cmd -MetaLeft/"
        );
    }

    #[test]
    fn text_and_waiting() {
        let row = "[bind]\n\"ctrl+j\" = { text = \"\u{1f600} and more than twenty letters\" }\n";
        let mut h = hands(&format!("{WINDOWS}convention = \"win\"\n{row}"), "");
        h.press("+ControlLeft");
        let raw = h.keyboard.press("+KeyJ");
        let out = h.translator.key(&raw[0], h.context);
        let texts: Vec<&str> =
            out.iter().filter_map(|o| if let Out::Text(t) = o { Some(&t[..]) } else { None }).collect();
        assert_eq!(texts.concat(), "\u{1f600} and more than twenty letters", "{out:?}");
        assert!(texts.iter().all(|t| t.encode_utf16().count() <= 20), "a Mac takes no more at once");
        h.press("-KeyJ -ControlLeft");
        // The clipboard's history is a part of Spotlight, which needs a moment.
        let out = h.press("+MetaLeft +KeyV -KeyV -MetaLeft");
        assert!(out.contains("+Space/cmd") && out.contains("Wait(150) "), "{out}");
    }

    #[test]
    fn while_paused_only_the_places_change() {
        let mut h = hands(WINDOWS, "com.apple.Terminal");
        h.translator.control(Control::TogglePause);
        assert_eq!(h.press("+ControlLeft +KeyC -KeyC -ControlLeft"), {
            "+MetaLeft/cmd +KeyC/cmd -KeyC/cmd -MetaLeft/"
        });
        assert!(matches!(h.translator.run_mode(), RunMode::Paused(_)));
    }

    #[test]
    fn letting_go_brings_every_key_up() {
        let mut h = hands(WINDOWS, "");
        h.press("+ControlLeft +KeyA");
        assert!(!h.translator.is_idle());
        let out = told(&h.translator.control(Control::HardRelease));
        assert!(out.contains("-KeyA/") && out.ends_with("-MetaLeft/"), "{out}");
        assert_eq!(h.press("-KeyA -ControlLeft"), "", "they are up already");
        assert_eq!(h.press("+KeyA -KeyA"), "same same");
    }
}
