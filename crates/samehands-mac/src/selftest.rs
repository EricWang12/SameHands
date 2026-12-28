//! `samehandsd --self-test`: does this Mac do with our events what we believe? It presses the keys of a
//! keyboard that does not exist, and catches what comes out before an app gets it.

use crate::event::Raw;
use crate::hands::Hands;
use crate::pretend::{Keyboard, told};
use crate::sys::{self, Ears, Tap, now_ms};
use crate::translate::Out;
use crate::{paths, setup, status};
use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, compile, with_builtins};
use samehands_core::Os;
use std::cell::RefCell;

const SETTINGS: &str = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n";

/// Nothing here means anything to the Mac itself: it may see such keys before we do.
const CASES: [(&str, &str); 6] = [
    ("a letter", "+KeyA *KeyA -KeyA"),
    ("a capital letter", "+ShiftLeft +KeyA -KeyA -ShiftLeft"),
    ("Ctrl+C is ⌘C", "+ControlLeft +KeyC -KeyC -ControlLeft"),
    ("Ctrl+Shift+T is ⇧⌘T", "+ControlLeft +ShiftLeft +KeyT -KeyT -ShiftLeft -ControlLeft"),
    ("Home is ⌘←", "+Home -Home"),
    ("Ctrl+→ is ⌥→", "+ControlLeft +ArrowRight -ArrowRight -ControlLeft"),
];

struct Test {
    hands: Hands,
    /// What the first tap got, and what it made of it.
    saw: Vec<Out>,
    said: Vec<Out>,
}

impl Ears for Test {
    fn is_key(&self, mark: i64, _: i64) -> bool {
        mark == sys::PRETEND
    }

    fn key(&mut self, raw: &Raw) -> Vec<Out> {
        let out = self.hands.key(raw, now_ms());
        self.saw.push(raw.itself());
        self.said.extend(out.iter().map(|o| if *o == Out::Same { raw.itself() } else { o.clone() }));
        out
    }

    fn mouse(&mut self, flags: u64) -> u64 {
        flags
    }

    fn tap_is_off(&mut self) {
        println!("the Mac turned the tap off");
    }

    fn tick(&mut self, _: &'static RefCell<Test>) {}
}

/// The exit code: 0 = all is as we believe.
pub fn run() -> i32 {
    match test() {
        Ok(0) => 0,
        Ok(bad) => {
            println!("{bad} of {} are not as they should be", CASES.len());
            1
        }
        Err(e) => {
            println!("{e}");
            2
        }
    }
}

fn test() -> Result<usize, String> {
    println!("{}", setup::computer().0);
    if status::ask(&paths::state_dir()).is_some() {
        return Err("The engine is running. End it first: samehands stop".into());
    }
    if !sys::is_allowed(true) {
        return Err("Not allowed yet: System Settings > Privacy & Security > Accessibility. Started from a \
                    terminal, the permission is that of the terminal."
            .into());
    }
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, SETTINGS)]);
    let cfg = compile(&files, &HostFacts::on(Os::Macos), &AdvisoryFacts::default(), 1, false).config;
    let test = Test { hands: Hands::new(cfg), saw: vec![], said: vec![] };
    // They live as long as the process, and so does what the Mac keeps of them.
    let test: &'static RefCell<Test> = Box::leak(Box::new(RefCell::new(test)));
    let got: &'static RefCell<Vec<Out>> = Box::leak(Box::default());
    let taps = (Tap::new(test), Tap::behind(got));
    if taps.0.is_none() || taps.1.is_none() {
        return Err("The Mac gives us no event tap, though it says that we are allowed to have one.".into());
    }
    let mut keyboard = Keyboard::default();
    let mut bad = 0;
    for (name, keys) in CASES {
        let pressed = keyboard.press(keys);
        for raw in &pressed {
            sys::pretend(raw);
            sys::run_for(0.02);
        }
        sys::run_for(0.2);
        let (mut t, mut got) = (test.borrow_mut(), got.borrow_mut());
        let pressed = told(&pressed.iter().map(Raw::itself).collect::<Vec<_>>());
        let (saw, said, came) = (told(&t.saw), told(&t.said), told(&got));
        let good = pressed == saw && said == came;
        println!("{}  {name}", if good { "ok " } else { "BAD" });
        if !good {
            bad += 1;
            println!(
                "     pressed  {pressed}\n     we got   {saw}\n     we sent  {said}\n     arrived  {came}"
            );
        }
        (t.saw, t.said, *got) = (vec![], vec![], vec![]);
    }
    Ok(bad)
}
