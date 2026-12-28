//! From the keys of the keyboards to what is typed instead: the engine, with the places of the keys in
//! front of it.

use crate::sys::{self, Event, Keys, kind};
use samehands_core::binding::{Call, Script};
use samehands_core::context::ContextView;
use samehands_core::normalize::Places;
use samehands_core::{Control, Engine, EngineConfig, EngineEvent, Key, OutBuf, OutOp, RunMode};
use std::sync::Arc;

/// Something to do, in this order.
#[derive(Clone, Debug)]
pub enum Work {
    Key {
        code: u16,
        down: bool,
    },
    /// A key that means nothing, so that the modifiers that are down do not count as pressed alone.
    Mask,
    Script(Arc<Script>),
    /// What the pointer in a keyboard did.
    Pointer(Vec<Event>),
    /// Every key comes up.
    AllUp,
    /// Every modifier, pressed once. GNOME 46 can believe that one is down when it came up long ago, and only
    /// its own key takes that back (`check_a_key_that_stays` in qa/ubuntu shows how).
    Modifiers,
    Call(Call),
    Notice(Arc<str>),
    End,
}

pub struct Translator {
    engine: Engine,
    places: Places,
    ops: OutBuf,
    /// The keys that are down on the keyboards.
    down: Keys,
}

impl Translator {
    pub fn new(cfg: Arc<EngineConfig>) -> Translator {
        let (places, ops, down) = (Places::default(), OutBuf::new(), Keys::NONE);
        Translator { engine: Engine::new(cfg), places, ops, down }
    }

    /// A key of a keyboard, with 1 as its value when it goes down, 0 when it comes up, and 2 when it
    /// repeats.
    pub fn key(&mut self, e: &Event, context: ContextView, work: &mut Vec<Work>) {
        debug_assert_eq!(e.kind, kind::KEY);
        let (up, repeats) = (e.value == 0, e.value == 2);
        if (up || repeats) && !self.down.has(e.code) {
            return; // It went down for somebody else, or was let go since.
        }
        self.down.set(e.code, !up);
        if let Some(keys) = self.console(e.code).filter(|_| !up) {
            if !repeats {
                // The mask, so that no key counts as pressed alone when it comes up.
                work.push(Work::Mask);
                self.control(Control::HardRelease, work);
                work.push(Work::AllUp);
                work.extend(keys.map(|code| Work::Key { code, down: true }));
                work.extend(keys.map(|code| Work::Key { code, down: false }));
            }
            return;
        }
        let Some(key) = Key::from_evdev(e.code) else {
            // Brightness, mail, the eject key…: nothing here has a rule for them.
            if !repeats {
                work.push(Work::Key { code: e.code, down: !up });
            }
            return;
        };
        let map = &self.engine.config().clone().below_hook;
        let Some(input) = self.places.input(key, up, e.t_us / 1000, map) else { return };
        self.engine.on_key(input, context, &mut self.ops);
        // Our keyboard's key is still down, and the desktop repeats it by itself.
        self.take((!repeats).then_some(Work::Key { code: input.os_key.evdev(), down: !up }), work);
    }

    /// Ctrl+Alt+F1 to F12 lead to the text consoles: the way out when nothing else works. So they go by what
    /// is printed on the keys, and no layout, no shortcut and no pause is asked. The result is what to press.
    fn console(&self, code: u16) -> Option<[u16; 3]> {
        const CTRL: [u16; 2] = [29, 97];
        const ALT: [u16; 2] = [56, 100];
        let held = |keys: [u16; 2]| keys.into_iter().any(|k| self.down.has(k));
        let leads_there = matches!(code, 59..=68 | 87 | 88) && held(CTRL) && held(ALT);
        leads_there.then_some([CTRL[0], ALT[0], code])
    }

    pub fn control(&mut self, c: Control, work: &mut Vec<Work>) {
        self.engine.on_control(c, &mut self.ops);
        self.take(None, work);
    }

    /// Every key comes up, and none counts as held any more: on the keyboard it can come up where we do not
    /// see it.
    pub fn let_go(&mut self, work: &mut Vec<Work>) {
        self.control(Control::HardRelease, work);
        for code in self.down.iter() {
            let up = Event { t_us: sys::now_us(), ..Event::new(kind::KEY, code, 0) };
            self.key(&up, ContextView::default(), work);
        }
    }

    /// `native`: the key itself.
    fn take(&mut self, native: Option<Work>, work: &mut Vec<Work>) {
        let key = |k: Key, down| Work::Key { code: k.evdev(), down };
        work.extend(self.ops.drain().filter_map(|op| match op {
            OutOp::Native => native.clone(),
            OutOp::Down(k) => Some(key(k, true)),
            OutOp::Up(k) => Some(key(k, false)),
            OutOp::Mask => Some(Work::Mask),
            OutOp::Script(s) => Some(Work::Script(s)),
            OutOp::Call(c) => Some(Work::Call(c)),
            OutOp::Notify(n) => Some(Work::Notice(n)),
            OutOp::LedgerClear(_) => None,
        }));
        self.ops.clear();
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
}

/// `KEY_UNKNOWN` is a key to the kernel and to the desktop, and nothing to every app.
pub const MASK: u16 = sys::KEY_UNKNOWN;

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, compile, with_builtins};
    use samehands_core::Os;

    struct Hands {
        translator: Translator,
        context: ContextView,
        t_ms: u64,
    }

    fn hands(settings: &str, class: &str) -> Hands {
        let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, settings)]);
        let output = compile(&files, &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, false);
        assert_eq!(output.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>(), [""; 0]);
        let cfg = output.config;
        let facts = samehands_core::context::AppFacts { window_class: class.into(), ..Default::default() };
        let (id, _, flags, _) = cfg.resolver.resolve(&facts);
        let context = ContextView { id, flags, generation: cfg.generation };
        Hands { translator: Translator::new(cfg), context, t_ms: 1000 }
    }

    impl Hands {
        /// `+30` goes down, `-30` comes up, `*30` repeats; what is typed comes back in the same form.
        fn press(&mut self, keys: &str) -> String {
            let mut work = Vec::new();
            for k in keys.split_whitespace() {
                let value = ["-", "+", "*"].iter().position(|s| k.starts_with(s)).unwrap() as i32;
                self.t_ms += 10;
                let e =
                    Event { t_us: self.t_ms * 1000, ..Event::new(kind::KEY, k[1..].parse().unwrap(), value) };
                self.translator.key(&e, self.context, &mut work);
            }
            typed(&work)
        }
    }

    fn typed(work: &[Work]) -> String {
        let text = |w: &Work| match w {
            Work::Key { code, down } => format!("{}{code}", if *down { "+" } else { "-" }),
            Work::Mask => "mask".into(),
            Work::AllUp => "up".into(),
            other => format!("{other:?}"),
        };
        work.iter().map(text).collect::<Vec<_>>().join(" ")
    }

    // Left ⌘ = 125, C = 46, A = 30, left ⌥ = 56, left arrow = 105, right Ctrl = 97, left Ctrl = 29.

    #[test]
    fn letters_pass() {
        assert_eq!(hands("version = 1\n", "").press("+30 -30"), "+30 -30");
    }

    #[test]
    fn command_is_control_without_a_map_in_the_system() {
        assert_eq!(hands("version = 1\n", "").press("+125 +46 -46 -125"), "+97 +46 -46 -97");
        // In a terminal it copies, and stops nothing.
        let terminal = hands("version = 1\n", "org.gnome.ptyxis").press("+125 +46 -46 -125");
        assert!(terminal.contains("+110 -110") && !terminal.contains("46"), "{terminal}");
    }

    #[test]
    fn a_held_key_is_repeated_by_the_desktop_and_a_held_shortcut_by_us() {
        let mut h = hands("version = 1\n", "");
        assert_eq!(h.press("+30 *30 *30 -30"), "+30 -30");
        // ⌥← jumps a word at a time for as long as it is held.
        let once = h.press("+56 +105");
        assert!(once.contains("+105 -105"), "{once}");
        assert_eq!(h.press("*105 *105").matches("+105 -105").count(), 2);
        h.press("-105 -56");
    }

    #[test]
    fn keys_without_a_rule_pass() {
        // Brightness up is 225; no key of ours has 580.
        assert_eq!(hands("version = 1\n", "").press("+225 *225 -225 +580 -580"), "+225 -225 +580 -580");
    }

    #[test]
    fn while_paused_only_the_places_change() {
        let mut h = hands("version = 1\n", "org.gnome.ptyxis");
        let mut work = Vec::new();
        h.translator.control(Control::TogglePause, &mut work);
        assert_eq!(h.press("+125 +46 -46 -125"), "+97 +46 -46 -97");
        assert!(matches!(h.translator.run_mode(), RunMode::Paused(_)));
    }

    /// Whatever the layout and the shortcuts are, and while paused: it is the way out.
    #[test]
    fn the_text_consoles_can_always_be_reached() {
        for keyboard in ["apple", "pc"] {
            for habits in ["mac", "windows"] {
                for paused in [false, true] {
                    let settings = format!(
                        "version = 1\n[profile]\nkeyboard = \"{keyboard}\"\nshortcuts = \"{habits}\"\n"
                    );
                    let what = format!("{keyboard} {habits} {paused}");
                    let mut h = hands(&settings, "");
                    if paused {
                        h.translator.control(Control::TogglePause, &mut Vec::new());
                    }
                    // Ctrl and Alt on the left, then on the right.
                    for [ctrl, alt] in [[29, 56], [97, 100]] {
                        h.press(&format!("+{ctrl} +{alt}"));
                        let typed = h.press("+61 *61");
                        assert!(typed.starts_with("mask "), "{what}: {typed}");
                        assert!(typed.ends_with("up +29 +56 +61 -29 -56 -61"), "{what}: {typed}");
                        assert!(!h.press(&format!("-61 -{alt} -{ctrl}")).contains('+'), "{what}");
                    }
                    assert_eq!(h.press("+61 -61").matches("+29").count(), 0, "{what}: alone it is a key");
                }
            }
        }
    }

    #[test]
    fn letting_go_brings_every_key_up() {
        let mut h = hands("version = 1\n", "");
        h.press("+125 +30");
        assert!(!h.translator.is_idle());
        let mut work = Vec::new();
        h.translator.control(Control::HardRelease, &mut work);
        assert_eq!(typed(&work), "-30 -97");
        assert_eq!(h.press("-30 -125"), "", "they are up already");
    }

    /// Ctrl+Alt+F3 leads away from our desktop, and there the three keys come up.
    #[test]
    fn what_comes_up_elsewhere_is_not_held() {
        let with =
            |keyboard: &str| hands(&format!("version = 1\n[profile]\nkeyboard = \"{keyboard}\"\n"), "");
        let mut h = with("pc");
        h.press("+29 +56 +61");
        let mut work = Vec::new();
        h.translator.let_go(&mut work);
        assert!(!typed(&work).contains('+') && h.translator.is_idle(), "{}", typed(&work));
        assert_eq!(h.press("+63 -63"), "+63 -63", "F5 alone leads to no text console");
        // The settings may have changed: then a key is where they put it now.
        let other = with("apple").translator.engine.config().clone();
        h.translator.control(Control::SetConfig(other), &mut work);
        let keys = "+56 +46 -46 -56";
        assert_eq!(h.press(keys), with("apple").press(keys));
    }

    /// Such as one that was let go, or that is still down since a recording.
    #[test]
    fn a_key_that_is_not_held_does_not_repeat() {
        let mut h = hands("version = 1\n[bind]\nf5 = { seq = [\"linux:a\"] }\n", "");
        assert_ne!(h.press("+63"), "");
        h.translator.let_go(&mut Vec::new());
        assert_eq!(h.press("*63 *63 -63"), "");
        assert_ne!(h.press("+63 -63"), "", "until it is pressed again");
    }
}
