//! Shortcuts that open something of Windows' own (clipboard history, emoji, the screenshot overlay):
//! after the Win chord nothing more may reach Windows from the keys still held, or the panel that
//! just opened closes again when they are released.

use samehands_testkit::*;

const OPTION_NATIVE: &str = "version = 1\n[keyboard.apple.policy]\noption = \"native\"\n[bind]\n\"opt+cmd+v\" = \"clipboard.history\"\n";

fn h() -> Harness {
    Harness::new(config(Some(OPTION_NATIVE), true))
}

/// What Windows sees after the injected Win key is up again.
fn after_win(out: &str) -> &str {
    out.split_once("-LWin↑").unwrap_or_else(|| panic!("no Win chord in {out}")).1.trim()
}

#[test]
fn releasing_the_keys_does_not_touch_the_clipboard_panel() {
    for release in
        ["^ KeyV ^ MetaLeft ^ AltLeft", "^ KeyV ^ AltLeft ^ MetaLeft", "^ MetaLeft ^ AltLeft ^ KeyV"]
    {
        let mut h = h();
        let out = h.run(&format!("v AltLeft v MetaLeft v KeyV {release}"));
        assert!(out.contains("+LWin↓ +V↓ -V↑ -LWin↑"), "{out}");
        assert_eq!(after_win(&out), "", "{release}: {out}");
        h.assert_all_up();
    }
}

#[test]
fn releasing_the_keys_does_not_touch_the_emoji_panel() {
    let mut h = h();
    let out = h.run("v ControlLeft v MetaLeft v Space ^ Space ^ MetaLeft ^ ControlLeft");
    assert_eq!(after_win(&out), "", "{out}");
    h.assert_all_up();
}

#[test]
fn after_the_screenshot_keys_only_shift_goes_up_and_escape_passes() {
    let mut h = h();
    let out = h.run("v MetaLeft v ShiftLeft v Digit4 ^ Digit4 ^ MetaLeft ^ ShiftLeft");
    assert_eq!(after_win(&out), "=LShift↑", "{out}");
    assert_eq!(h.run("v Escape ^ Escape"), "=Escape↓ =Escape↑");
    h.assert_all_up();
}

/// The panel gets Esc and no other key before it (`escape.rs` has the rule for everything else).
#[test]
fn escape_closes_the_panel_while_its_keys_are_still_held() {
    for (down, up) in [
        ("v ControlLeft v MetaLeft v Space ^ Space", "^ MetaLeft ^ ControlLeft"),
        ("v AltLeft v MetaLeft v KeyV ^ KeyV", "^ MetaLeft ^ AltLeft"),
        ("v ShiftLeft v MetaLeft v Digit4 ^ Digit4", "^ MetaLeft ^ ShiftLeft"),
        ("v ShiftLeft v MetaLeft v Digit4", "^ Digit4 ^ MetaLeft ^ ShiftLeft"),
        ("v ControlLeft v ArrowUp ^ ArrowUp", "^ ControlLeft"),
    ] {
        let mut h = h();
        h.run(down);
        let out = h.run("v Escape r Escape ^ Escape");
        let before = out.split_once("+Escape↓ -Escape↑").unwrap_or_else(|| panic!("{down}: {out}")).0;
        assert!(!before.contains('↓'), "{down}: only Esc itself: {out}");
        assert_eq!(out.matches("Escape↓").count(), 1, "{down}: {out}");
        h.run(up);
        h.assert_all_up();
        h.assert_engine_model_matches();
    }
}

#[test]
fn a_key_still_held_counts_again_for_the_next_shortcut() {
    // ⌘ stays down after the panel opened: ⌘C is still Ctrl+C, and a second ⌥⌘V still Win+V.
    let mut h = h();
    h.run("v AltLeft v MetaLeft v KeyV ^ KeyV ^ AltLeft");
    assert_eq!(h.run("v KeyC ^ KeyC"), "+RCtrl↓ =C↓ =C↑");
    h.run("^ MetaLeft");
    h.assert_all_up();
    let out = h.run("v AltLeft v MetaLeft v KeyV ^ KeyV v KeyV ^ KeyV ^ MetaLeft ^ AltLeft");
    assert_eq!(out.matches("+LWin↓ +V↓ -V↑ -LWin↑").count(), 2, "{out}");
    h.assert_all_up();
}
