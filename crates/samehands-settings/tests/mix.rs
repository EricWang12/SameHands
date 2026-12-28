//! What the pictures and words of the setup page say, for each keyboard, each kind of shortcuts, and for
//! the way back (a Mac).

use samehands_config::builtin;
use samehands_config::edit::{Layout, Op, Sides, apply};
use samehands_config::shortcuts::{Library, library};
use samehands_core::{Convention, Key, Os, Role};
use samehands_settings::mix::Print::{self, Panes, Text};
use samehands_settings::mix::{Face, Keyboard, Look, Mix, Part};

const TODAY: Mix = Mix { keyboard: Keyboard::Mac, habits: Convention::Mac, computer: Os::Windows };

/// Left to right without the space bar.
fn keys(k: Keyboard) -> [Key; 6] {
    let mut row = k.bottom_row().iter().map(|k| k.key).filter(|k| *k != Key::Space);
    std::array::from_fn(|_| row.next().unwrap())
}

fn settings(keyboard: Keyboard, habits: Convention) -> Library {
    laid_out(keyboard, habits, Layout::Copied)
}

fn laid_out(keyboard: Keyboard, habits: Convention, layout: Layout) -> Library {
    on(Os::Windows, keyboard, habits, layout)
}

fn on(computer: Os, keyboard: Keyboard, habits: Convention, layout: Layout) -> Library {
    let ops = [Op::Keyboard(keyboard.id().into()), Op::Shortcuts(habits), Op::Layout(layout)];
    library(&apply(builtin::starter(computer), &ops, computer).unwrap(), computer)
}

/// The row with the space bar as the picture shows it.
fn faces(lib: &Library) -> [(Look, Print); 6] {
    let m = Mix::of(lib);
    keys(m.keyboard).map(|k| {
        let Face { look, print } = m.face(k, Part::of(lib, k));
        (look, print)
    })
}

/// The words under the same keys.
fn words(lib: &Library) -> [String; 6] {
    let m = Mix::of(lib);
    keys(m.keyboard).map(|k| format!("{}: {}", m.name(k), m.does(k, Part::of(lib, k))))
}

#[test]
fn the_choices_show_what_the_settings_would_do() {
    for windows_keys in [vec![Key::MetaRight], vec![Key::CapsLock], vec![Key::AltRight], vec![]] {
        for sides in [Sides::Both, Sides::LeftOnly] {
            let ops = [Op::WindowsKey(windows_keys.clone()), Op::Sides(sides)];
            let lib = library(&apply(builtin::STARTER, &ops, Os::Windows).unwrap(), Os::Windows);
            assert_eq!(Mix::of(&lib), TODAY);
            for k in keys(TODAY.keyboard) {
                let real = TODAY.face(k, Part::of(&lib, k));
                let shown = TODAY.face(k, Part::with(k, sides, &windows_keys));
                assert_eq!(shown, real, "{k:?} {sides:?} {windows_keys:?}");
            }
        }
    }
}

/// The other system's keyboard has the shortcuts' two keys in other places: copy them, or keep these.
#[test]
fn the_layouts_say_and_show_what_the_settings_would_do() {
    let (mac, windows) = (Convention::Mac, Convention::Win);
    let says = [
        (Keyboard::Windows, mac, Layout::Copied, "Mac layout", "Alt is ⌘, the Windows key is ⌥"),
        (Keyboard::Windows, mac, Layout::AsPrinted, "Windows layout", "The Windows key is ⌘, Alt is ⌥"),
        (Keyboard::Mac, windows, Layout::Copied, "Windows layout", "⌥ is the Windows key, ⌘ is Alt"),
        (Keyboard::Mac, windows, Layout::AsPrinted, "Mac layout", "⌘ is the Windows key, ⌥ is Alt"),
    ];
    for (keyboard, habits, layout, name, text) in says {
        let lib = laid_out(keyboard, habits, layout);
        let m = Mix::of(&lib);
        assert!(m.has_layouts());
        assert_eq!((m.layout_name(layout), m.layout_text(layout)), (name.into(), text.into()));
        for key in &keys(keyboard)[..3] {
            let real = match Part::of(&lib, *key) {
                Part::Key(k) => k,
                Part::Role(Role::Ctrl) => Key::ControlLeft,
                Part::Role(Role::Opt) => Key::AltLeft,
                Part::Role(Role::Cmd) => Key::MetaLeft,
                other => panic!("{key:?}: {other:?}"),
            };
            assert_eq!(m.stands_for(*key, layout), real, "{key:?} {name} on {keyboard:?}");
        }
    }
    for (keyboard, habits) in [(Keyboard::Mac, mac), (Keyboard::Windows, windows)] {
        assert!(!Mix::of(&settings(keyboard, habits)).has_layouts(), "{keyboard:?}");
    }
}

#[test]
fn a_mac_keyboard_with_mac_shortcuts() {
    let lib = settings(Keyboard::Mac, Convention::Mac);
    assert_eq!(Mix::of(&lib), TODAY);
    use Look::{Shortcuts, System};
    let row = [
        (Shortcuts, Text("⌃")),
        (Shortcuts, Text("⌥")),
        (Shortcuts, Text("⌘")),
        (System, Panes),
        (Shortcuts, Text("⌥")),
        (Shortcuts, Text("⌃")),
    ];
    assert_eq!(faces(&lib), row);
    assert_eq!(
        (TODAY.system_key(), TODAY.habits_name(), TODAY.system_name()),
        ("Windows key", "Mac", "Windows")
    );
}

/// ⌥ and ⌘ change places: Ctrl, Win and Alt as on a Windows keyboard. Or they stay.
#[test]
fn a_mac_keyboard_with_windows_shortcuts() {
    let lib = settings(Keyboard::Mac, Convention::Win);
    use Look::{Own, Shortcuts, System};
    let row = [
        (Own, Text("⌃")),
        (System, Panes),
        (Shortcuts, Text("Alt")),
        (Shortcuts, Text("Alt")),
        (System, Panes),
        (Own, Text("⌃")),
    ];
    assert_eq!(faces(&lib), row);
    let says = [
        "Left ⌃: Ctrl",
        "Left ⌥: Windows key",
        "Left ⌘: Alt",
        "Right ⌘: Alt",
        "Right ⌥: Windows key",
        "Right ⌃: Ctrl",
    ];
    assert_eq!(words(&lib), says);
    let kept = words(&laid_out(Keyboard::Mac, Convention::Win, Layout::AsPrinted));
    assert_eq!(kept[1..3], ["Left ⌥: Alt", "Left ⌘: Windows key"]);
    assert_eq!(kept[3..5], ["Right ⌘: Windows key", "Right ⌥: Alt"]);
}

/// Only the keys that do Mac shortcuts stand out.
#[test]
fn a_windows_keyboard_with_mac_shortcuts() {
    use Look::{Own, Shortcuts};
    let row = [
        (Shortcuts, Text("Ctrl")),
        (Shortcuts, Panes),
        (Shortcuts, Text("Alt")),
        (Shortcuts, Text("Alt")),
        (Own, Panes),
        (Shortcuts, Text("Ctrl")),
    ];
    for (layout, left) in [
        (Layout::Copied, ["Left Win: Option (Alt)", "Left Alt: Command"]),
        (Layout::AsPrinted, ["Left Win: Command", "Left Alt: Option (Alt)"]),
    ] {
        let lib = laid_out(Keyboard::Windows, Convention::Mac, layout);
        assert_eq!(faces(&lib), row, "{layout:?}");
        // Nothing on these keys says which one is ⌘.
        let right = ["Right Alt: Option (Alt)", "Right Win: Windows key", "Right Ctrl: Command"];
        let says = words(&lib);
        assert_eq!((says[0].as_str(), &says[3..]), ("Left Ctrl: Control", &right.map(String::from)[..]));
        assert_eq!(says[1..3], left);
    }
}

#[test]
fn a_windows_keyboard_with_windows_shortcuts_is_as_it_is_printed() {
    let lib = settings(Keyboard::Windows, Convention::Win);
    for k in keys(Keyboard::Windows) {
        let face = Mix::of(&lib).face(k, Part::of(&lib, k));
        assert_eq!(face, Keyboard::Windows.plain(k), "{k:?}");
    }
}

/// Windows shortcuts have a Windows key of their own, so no key is left that is only the Mac's.
#[test]
fn windows_shortcuts_on_a_mac() {
    let lib = on(Os::Macos, Keyboard::Windows, Convention::Win, Layout::Copied);
    let row = [Text("Ctrl"), Panes, Text("Alt"), Text("Alt"), Panes, Text("Ctrl")];
    assert_eq!(faces(&lib), row.map(|print| (Look::Shortcuts, print)));
    let says = [
        "Left Ctrl: Ctrl",
        "Left Win: Windows key",
        "Left Alt: Alt (Option)",
        "Right Alt: Alt (Option)",
        "Right Win: Windows key",
        "Right Ctrl: Ctrl",
    ];
    assert_eq!(words(&lib), says);
    let m = Mix::of(&lib);
    assert_eq!((m.habits_name(), m.system_name()), ("Windows", "macOS"));

    for (layout, left) in [
        (Layout::Copied, ["Left ⌥: Windows key", "Left ⌘: Alt (Option)"]),
        (Layout::AsPrinted, ["Left ⌥: Alt (Option)", "Left ⌘: Windows key"]),
    ] {
        let lib = on(Os::Macos, Keyboard::Mac, Convention::Win, layout);
        let row = ["⌃", "⌥", "⌘", "⌘", "⌥", "⌃"];
        assert_eq!(faces(&lib), row.map(|print| (Look::Shortcuts, Text(print))), "{layout:?}");
        assert_eq!(words(&lib)[1..3], left);
    }
}

/// Mac shortcuts on a Mac: ⌥ and ⌘ can change places on a Windows keyboard, and every key has the Mac's name.
#[test]
fn a_windows_keyboard_with_mac_shortcuts_on_a_mac() {
    use Look::{Own, Shortcuts, System};
    let lib = on(Os::Macos, Keyboard::Windows, Convention::Mac, Layout::Copied);
    let row = [
        (Own, Text("Ctrl")),
        (Shortcuts, Text("⌥")),
        (System, Text("⌘")),
        (Own, Text("Alt")),
        (System, Text("⌘")),
        (Own, Text("Ctrl")),
    ];
    assert_eq!(faces(&lib), row);
    let says = [
        "Left Ctrl: Control",
        "Left Win: Option",
        "Left Alt: Command key",
        "Right Alt: Option",
        "Right Win: Command key",
        "Right Ctrl: Control",
    ];
    assert_eq!(words(&lib), says);
}
