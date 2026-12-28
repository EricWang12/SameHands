//! What becomes of the keys: the settings, the app in front, and whether they are ours at all. Pure.

use crate::event::Raw;
use crate::line::Line;
use crate::translate::{Out, Translator};
use samehands_core::context::{AppFacts, ContextView};
use samehands_core::keymap::ContextMode;
use samehands_core::{Control, EngineConfig, EngineEvent, RunMode};
use std::sync::Arc;

pub struct Hands {
    cfg: Arc<EngineConfig>,
    translator: Translator,
    line: Line,
    /// The bundle of the app in front.
    app: String,
    context: ContextView,
    place: String,
    /// The settings want nothing to do with that app.
    off: bool,
    /// The window of Same Hands takes the keys, to record a shortcut.
    recording: bool,
}

impl Hands {
    pub fn new(cfg: Arc<EngineConfig>) -> Hands {
        let mut h = Hands {
            translator: Translator::new(cfg.clone()),
            cfg,
            line: Line::default(),
            app: String::new(),
            context: ContextView::default(),
            place: String::new(),
            off: false,
            recording: false,
        };
        h.find_place();
        h
    }

    /// What goes out instead of the event `raw`.
    pub fn key(&mut self, raw: &Raw, now_ms: u64) -> Vec<Out> {
        if self.off || self.recording {
            return vec![Out::Same];
        }
        let out = self.translator.key(raw, self.context);
        self.line.go(out, Some(raw), now_ms)
    }

    /// The flags of what the mouse does.
    pub fn mouse(&self, flags: u64) -> u64 {
        if self.off || self.recording { flags } else { self.translator.mouse(flags) }
    }

    /// What had to wait until now.
    pub fn time(&mut self, now_ms: u64) -> Vec<Out> {
        let mut out = if self.translator.is_idle() { vec![] } else { self.control(Control::Tick { now_ms }) };
        out.extend(self.line.go(vec![], None, now_ms));
        out
    }

    /// When to call [`Hands::time`] at the latest.
    pub fn until(&self) -> Option<u64> {
        self.line.until()
    }

    /// Another app is in front.
    pub fn front(&mut self, app: &str) -> Vec<Out> {
        self.app = app.into();
        self.find_place();
        if self.off { self.let_go() } else { self.control(Control::FocusChanged) }
    }

    pub fn settings(&mut self, cfg: Arc<EngineConfig>) -> Vec<Out> {
        self.cfg = cfg.clone();
        let mut out = self.control(Control::SetConfig(cfg));
        self.find_place();
        if self.off {
            out.extend(self.let_go());
        }
        out
    }

    pub fn record(&mut self, on: bool) -> Vec<Out> {
        if std::mem::replace(&mut self.recording, on) == on || !on { vec![] } else { self.let_go() }
    }

    /// Pause, or go on.
    pub fn pause(&mut self) -> Vec<Out> {
        self.control(Control::TogglePause)
    }

    /// Every key comes up, and nothing waits any more.
    pub fn let_go(&mut self) -> Vec<Out> {
        let mut out = self.line.end();
        out.extend(self.control(Control::HardRelease));
        out
    }

    pub fn mode(&self) -> RunMode {
        self.translator.run_mode()
    }

    /// The part of the settings that counts in the app in front.
    pub fn place(&self) -> &str {
        &self.place
    }

    pub fn next_event(&mut self) -> Option<EngineEvent> {
        self.translator.next_event()
    }

    fn find_place(&mut self) {
        let app = AppFacts { window_class: self.app.clone(), ..AppFacts::default() };
        let (id, mode, flags, place) = self.cfg.resolver.resolve(&app);
        self.context = ContextView { id, flags, generation: self.cfg.generation };
        self.place = place.into();
        self.off = mode == ContextMode::Off;
    }

    /// What comes of it goes out now, or after what waits already.
    fn control(&mut self, c: Control) -> Vec<Out> {
        let out = self.translator.control(c);
        self.line.go(out, None, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event;
    use crate::pretend::{Keyboard, told};
    use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, compile, with_builtins};
    use samehands_core::Os;
    use samehands_core::engine::pause;

    const WINDOWS: &str = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n";
    const CHESS: &str = "[app.chess]\ngroups = [\"games\"]\nmatch.macos.bundle_id = [\"com.apple.Chess\"]\n";
    const COPY: &str = "+ControlLeft +KeyC -KeyC -ControlLeft";
    const COPIES: &str = "+MetaLeft/cmd +KeyC/cmd -KeyC/cmd -MetaLeft/";

    fn settings(text: &str, generation: u32) -> Arc<EngineConfig> {
        let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
        compile(&files, &HostFacts::on(Os::Macos), &AdvisoryFacts::default(), generation, false).config
    }

    fn hands() -> (Hands, Keyboard) {
        (Hands::new(settings(&format!("{WINDOWS}{CHESS}"), 1)), Keyboard::default())
    }

    fn press(h: &mut Hands, k: &mut Keyboard, keys: &str) -> String {
        told(&k.press(keys).iter().flat_map(|r| h.key(r, r.t_ms)).collect::<Vec<_>>())
    }

    #[test]
    fn the_app_in_front_decides() {
        let (mut h, mut k) = hands();
        assert_eq!(press(&mut h, &mut k, COPY), COPIES);
        assert_eq!(h.front("com.apple.Terminal"), []);
        assert_eq!(h.place(), "terminal-app");
        assert!(press(&mut h, &mut k, COPY).contains("+ControlLeft/ctrl same same"));
        h.front("com.apple.TextEdit");
        assert_eq!(h.place(), "global");
        assert_eq!(press(&mut h, &mut k, COPY), COPIES);
    }

    #[test]
    fn a_game_gets_the_keys_as_they_are() {
        let (mut h, mut k) = hands();
        press(&mut h, &mut k, "+ControlLeft");
        // Nothing stays down for the app that was in front.
        assert_eq!(told(&h.front("com.apple.Chess")), "-MetaLeft/");
        assert_eq!(press(&mut h, &mut k, "-ControlLeft"), "same");
        assert_eq!(press(&mut h, &mut k, COPY), "same same same same");
        assert_eq!(h.mouse(event::CONTROL), event::CONTROL, "and so does the mouse");
        h.front("com.apple.TextEdit");
        assert_eq!(press(&mut h, &mut k, COPY), COPIES);
    }

    #[test]
    fn so_does_the_window_while_it_records() {
        let (mut h, mut k) = hands();
        assert_eq!(h.record(false), []);
        press(&mut h, &mut k, "+ControlLeft");
        assert_eq!(told(&h.record(true)), "-MetaLeft/");
        assert_eq!(h.record(true), [], "once is enough");
        assert_eq!(press(&mut h, &mut k, "+KeyC -KeyC -ControlLeft"), "same same same");
        h.record(false);
        assert_eq!(press(&mut h, &mut k, COPY), COPIES);
    }

    #[test]
    fn a_pause_ends_when_it_is_told_to() {
        let (mut h, mut k) = hands();
        h.front("com.apple.Terminal");
        h.pause();
        assert_eq!(h.mode(), RunMode::Paused(pause::USER));
        assert_eq!(press(&mut h, &mut k, COPY), COPIES, "only the places of the keys stay");
        h.pause();
        assert_eq!(h.mode(), RunMode::Active);
        assert!(press(&mut h, &mut k, COPY).contains("+ControlLeft/ctrl same same"));
    }

    #[test]
    fn new_settings_count_at_once() {
        let (mut h, mut k) = hands();
        h.front("com.apple.TextEdit");
        let row = "convention = \"win\"\n[bind]\n\"ctrl+c\" = { send = \"macos:cmd+k\" }\n";
        h.settings(settings(&format!("{WINDOWS}{row}"), 2));
        let out = press(&mut h, &mut k, COPY);
        assert!(out.contains("+KeyK/cmd") && !out.contains("KeyC"), "{out}");
    }

    #[test]
    fn what_waits_comes_with_the_clock() {
        let (mut h, mut k) = hands();
        // The clipboard's history is a part of Spotlight, which needs a moment.
        let out = press(&mut h, &mut k, "+MetaLeft +KeyV -KeyV -MetaLeft");
        assert!(out.contains("+Space/cmd") && !out.contains("Wait"), "{out}");
        let then = h.until().expect("the rest waits");
        assert_eq!(h.time(then - 1), []);
        let rest = told(&h.time(then));
        assert!(rest.starts_with('+') && h.until().is_none(), "{rest}");
    }

    #[test]
    fn letting_go_of_everything_waits_for_nothing() {
        let (mut h, mut k) = hands();
        press(&mut h, &mut k, "+MetaLeft +KeyV");
        assert!(h.until().is_some());
        h.let_go();
        assert_eq!(h.until(), None, "what would come later does not come any more");
        assert_eq!(press(&mut h, &mut k, "-KeyV -MetaLeft"), "");
        assert_eq!(press(&mut h, &mut k, COPY), COPIES);
    }
}
