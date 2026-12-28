//! From the keys of the keyboards to what is typed instead: the engine, with the places of the keys in
//! front of it.

use crate::sys::{self, Event, kind};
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
}

impl Translator {
    pub fn new(cfg: Arc<EngineConfig>) -> Translator {
        Translator { engine: Engine::new(cfg), places: Places::default(), ops: OutBuf::new() }
    }

    /// A key of a keyboard, with 1 as its value when it goes down, 0 when it comes up, and 2 when it
    /// repeats.
    pub fn key(&mut self, e: &Event, context: ContextView, work: &mut Vec<Work>) {
        debug_assert_eq!(e.kind, kind::KEY);
        let (up, repeats) = (e.value == 0, e.value == 2);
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

    pub fn control(&mut self, c: Control, work: &mut Vec<Work>) {
        self.engine.on_control(c, &mut self.ops);
        self.take(None, work);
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
        let cfg = compile(&files, &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, false).config;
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
}
