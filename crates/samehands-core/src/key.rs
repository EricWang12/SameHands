//! Key identity (D18): one table mapping W3C `code` <-> USB HID usage <-> Windows scan code <->
//! default US virtual key <-> macOS kVK <-> Linux event code.
//!
//! The table is written clean-room from the USB HID Usage Tables and Microsoft's published
//! keyboard scan-code table. Windows scan codes are the values a
//! low-level hook reports: `scanCode | 0xE000` when `LLKHF_EXTENDED` is set. Two keys need care:
//! Num Lock is reported as `0x45` *with* the extended flag (0xE045 here) while its Scancode Map
//! scan is `00 45`; Pause is reported as `0x45` without it and cannot be mapped (E1 prefix).
//!
//! Privacy (design §8.5): `Key`'s `Debug` never prints which text key it is.

use core::fmt;

/// Coarse class of a key; used for redaction, matching rules and diagnostics.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum KeyClass {
    None,
    Letter,
    Digit,
    Punct,
    Space,
    Named,
    Function,
    Numpad,
    Lock,
    Media,
    System,
    Modifier,
}

impl KeyClass {
    /// Keys that type text: never printed in logs or traces.
    pub const fn is_text(self) -> bool {
        matches!(
            self,
            KeyClass::Letter | KeyClass::Digit | KeyClass::Punct | KeyClass::Space | KeyClass::Numpad
        )
    }
}

/// One row of the key table.
#[derive(Clone, Copy, Debug)]
pub struct KeyRow {
    /// W3C UI Events `code` (the configuration vocabulary).
    pub code: &'static str,
    /// USB HID usage on the keyboard page (0x07); 0 for keys on other pages.
    pub hid: u16,
    /// Windows scan code as a low-level hook reports it (0xE0xx for extended keys); 0 = none.
    pub scan: u16,
    /// Default virtual key on the US layout; 0 = none.
    pub vk: u8,
    /// macOS virtual key code (kVK_*); 0xFF = none.
    pub kvk: u8,
    pub class: KeyClass,
    /// Lower-case names accepted by the chord grammar besides the code itself.
    pub aliases: &'static [&'static str],
}

macro_rules! key_table {
    ($( $id:ident : $code:literal, $hid:literal, $scan:literal, $vk:literal, $kvk:literal, $class:ident, [$($alias:literal),*] ;)*) => {
        #[repr(u8)]
        #[derive(Clone, Copy, PartialEq, Eq)]
        #[allow(non_camel_case_types, dead_code)]
        enum KeyId { NoKey = 0, $($id,)* }

        /// Number of rows in [`KEYS`] (row 0 is "no key").
        pub const KEY_COUNT: usize = 1 + [$(stringify!($id)),*].len();

        /// The key table. Index 0 is a placeholder for "no key".
        pub static KEYS: [KeyRow; KEY_COUNT] = [
            KeyRow { code: "", hid: 0, scan: 0, vk: 0, kvk: 0xFF, class: KeyClass::None, aliases: &[] },
            $( KeyRow { code: $code, hid: $hid, scan: $scan, vk: $vk, kvk: $kvk, class: KeyClass::$class, aliases: &[$($alias),*] }, )*
        ];

        #[allow(non_upper_case_globals)]
        impl Key {
            $( pub const $id: Key = Key(KeyId::$id as u8); )*
        }
    };
}

key_table! {
    KeyA: "KeyA", 0x04, 0x1E, 0x41, 0x00, Letter, ["a"];
    KeyB: "KeyB", 0x05, 0x30, 0x42, 0x0B, Letter, ["b"];
    KeyC: "KeyC", 0x06, 0x2E, 0x43, 0x08, Letter, ["c"];
    KeyD: "KeyD", 0x07, 0x20, 0x44, 0x02, Letter, ["d"];
    KeyE: "KeyE", 0x08, 0x12, 0x45, 0x0E, Letter, ["e"];
    KeyF: "KeyF", 0x09, 0x21, 0x46, 0x03, Letter, ["f"];
    KeyG: "KeyG", 0x0A, 0x22, 0x47, 0x05, Letter, ["g"];
    KeyH: "KeyH", 0x0B, 0x23, 0x48, 0x04, Letter, ["h"];
    KeyI: "KeyI", 0x0C, 0x17, 0x49, 0x22, Letter, ["i"];
    KeyJ: "KeyJ", 0x0D, 0x24, 0x4A, 0x26, Letter, ["j"];
    KeyK: "KeyK", 0x0E, 0x25, 0x4B, 0x28, Letter, ["k"];
    KeyL: "KeyL", 0x0F, 0x26, 0x4C, 0x25, Letter, ["l"];
    KeyM: "KeyM", 0x10, 0x32, 0x4D, 0x2E, Letter, ["m"];
    KeyN: "KeyN", 0x11, 0x31, 0x4E, 0x2D, Letter, ["n"];
    KeyO: "KeyO", 0x12, 0x18, 0x4F, 0x1F, Letter, ["o"];
    KeyP: "KeyP", 0x13, 0x19, 0x50, 0x23, Letter, ["p"];
    KeyQ: "KeyQ", 0x14, 0x10, 0x51, 0x0C, Letter, ["q"];
    KeyR: "KeyR", 0x15, 0x13, 0x52, 0x0F, Letter, ["r"];
    KeyS: "KeyS", 0x16, 0x1F, 0x53, 0x01, Letter, ["s"];
    KeyT: "KeyT", 0x17, 0x14, 0x54, 0x11, Letter, ["t"];
    KeyU: "KeyU", 0x18, 0x16, 0x55, 0x20, Letter, ["u"];
    KeyV: "KeyV", 0x19, 0x2F, 0x56, 0x09, Letter, ["v"];
    KeyW: "KeyW", 0x1A, 0x11, 0x57, 0x0D, Letter, ["w"];
    KeyX: "KeyX", 0x1B, 0x2D, 0x58, 0x07, Letter, ["x"];
    KeyY: "KeyY", 0x1C, 0x15, 0x59, 0x10, Letter, ["y"];
    KeyZ: "KeyZ", 0x1D, 0x2C, 0x5A, 0x06, Letter, ["z"];
    Digit1: "Digit1", 0x1E, 0x02, 0x31, 0x12, Digit, ["1"];
    Digit2: "Digit2", 0x1F, 0x03, 0x32, 0x13, Digit, ["2"];
    Digit3: "Digit3", 0x20, 0x04, 0x33, 0x14, Digit, ["3"];
    Digit4: "Digit4", 0x21, 0x05, 0x34, 0x15, Digit, ["4"];
    Digit5: "Digit5", 0x22, 0x06, 0x35, 0x17, Digit, ["5"];
    Digit6: "Digit6", 0x23, 0x07, 0x36, 0x16, Digit, ["6"];
    Digit7: "Digit7", 0x24, 0x08, 0x37, 0x1A, Digit, ["7"];
    Digit8: "Digit8", 0x25, 0x09, 0x38, 0x1C, Digit, ["8"];
    Digit9: "Digit9", 0x26, 0x0A, 0x39, 0x19, Digit, ["9"];
    Digit0: "Digit0", 0x27, 0x0B, 0x30, 0x1D, Digit, ["0"];
    Enter: "Enter", 0x28, 0x1C, 0x0D, 0x24, Named, ["enter", "return"];
    Escape: "Escape", 0x29, 0x01, 0x1B, 0x35, Named, ["escape", "esc"];
    Backspace: "Backspace", 0x2A, 0x0E, 0x08, 0x33, Named, ["backspace"];
    Tab: "Tab", 0x2B, 0x0F, 0x09, 0x30, Named, ["tab"];
    Space: "Space", 0x2C, 0x39, 0x20, 0x31, Space, ["space"];
    Minus: "Minus", 0x2D, 0x0C, 0xBD, 0x1B, Punct, ["minus", "-"];
    Equal: "Equal", 0x2E, 0x0D, 0xBB, 0x18, Punct, ["equal", "="];
    BracketLeft: "BracketLeft", 0x2F, 0x1A, 0xDB, 0x21, Punct, ["["];
    BracketRight: "BracketRight", 0x30, 0x1B, 0xDD, 0x1E, Punct, ["]"];
    Backslash: "Backslash", 0x31, 0x2B, 0xDC, 0x2A, Punct, ["backslash", "\\"];
    Semicolon: "Semicolon", 0x33, 0x27, 0xBA, 0x29, Punct, ["semicolon", ";"];
    Quote: "Quote", 0x34, 0x28, 0xDE, 0x27, Punct, ["quote", "'"];
    Backquote: "Backquote", 0x35, 0x29, 0xC0, 0x32, Punct, ["grave", "`"];
    Comma: "Comma", 0x36, 0x33, 0xBC, 0x2B, Punct, ["comma", ","];
    Period: "Period", 0x37, 0x34, 0xBE, 0x2F, Punct, ["period", "."];
    Slash: "Slash", 0x38, 0x35, 0xBF, 0x2C, Punct, ["slash", "/"];
    CapsLock: "CapsLock", 0x39, 0x3A, 0x14, 0x39, Lock, ["capslock"];
    F1: "F1", 0x3A, 0x3B, 0x70, 0x7A, Function, ["f1"];
    F2: "F2", 0x3B, 0x3C, 0x71, 0x78, Function, ["f2"];
    F3: "F3", 0x3C, 0x3D, 0x72, 0x63, Function, ["f3"];
    F4: "F4", 0x3D, 0x3E, 0x73, 0x76, Function, ["f4"];
    F5: "F5", 0x3E, 0x3F, 0x74, 0x60, Function, ["f5"];
    F6: "F6", 0x3F, 0x40, 0x75, 0x61, Function, ["f6"];
    F7: "F7", 0x40, 0x41, 0x76, 0x62, Function, ["f7"];
    F8: "F8", 0x41, 0x42, 0x77, 0x64, Function, ["f8"];
    F9: "F9", 0x42, 0x43, 0x78, 0x65, Function, ["f9"];
    F10: "F10", 0x43, 0x44, 0x79, 0x6D, Function, ["f10"];
    F11: "F11", 0x44, 0x57, 0x7A, 0x67, Function, ["f11"];
    F12: "F12", 0x45, 0x58, 0x7B, 0x6F, Function, ["f12"];
    PrintScreen: "PrintScreen", 0x46, 0xE037, 0x2C, 0xFF, Named, ["printscreen"];
    ScrollLock: "ScrollLock", 0x47, 0x46, 0x91, 0xFF, Lock, ["scrolllock"];
    Pause: "Pause", 0x48, 0x45, 0x13, 0xFF, Named, ["pause"];
    Insert: "Insert", 0x49, 0xE052, 0x2D, 0x72, Named, ["insert"];
    Home: "Home", 0x4A, 0xE047, 0x24, 0x73, Named, ["home"];
    PageUp: "PageUp", 0x4B, 0xE049, 0x21, 0x74, Named, ["pageup"];
    Delete: "Delete", 0x4C, 0xE053, 0x2E, 0x75, Named, ["delete", "forwarddelete"];
    End: "End", 0x4D, 0xE04F, 0x23, 0x77, Named, ["end"];
    PageDown: "PageDown", 0x4E, 0xE051, 0x22, 0x79, Named, ["pagedown"];
    ArrowRight: "ArrowRight", 0x4F, 0xE04D, 0x27, 0x7C, Named, ["right"];
    ArrowLeft: "ArrowLeft", 0x50, 0xE04B, 0x25, 0x7B, Named, ["left"];
    ArrowDown: "ArrowDown", 0x51, 0xE050, 0x28, 0x7D, Named, ["down"];
    ArrowUp: "ArrowUp", 0x52, 0xE048, 0x26, 0x7E, Named, ["up"];
    NumLock: "NumLock", 0x53, 0xE045, 0x90, 0x47, Lock, ["numlock", "clear"];
    NumpadDivide: "NumpadDivide", 0x54, 0xE035, 0x6F, 0x4B, Numpad, ["numpaddivide"];
    NumpadMultiply: "NumpadMultiply", 0x55, 0x37, 0x6A, 0x43, Numpad, ["numpadmultiply"];
    NumpadSubtract: "NumpadSubtract", 0x56, 0x4A, 0x6D, 0x4E, Numpad, ["numpadsubtract"];
    NumpadAdd: "NumpadAdd", 0x57, 0x4E, 0x6B, 0x45, Numpad, ["numpadadd"];
    NumpadEnter: "NumpadEnter", 0x58, 0xE01C, 0x0D, 0x4C, Numpad, ["numpadenter"];
    Numpad1: "Numpad1", 0x59, 0x4F, 0x61, 0x53, Numpad, ["numpad1"];
    Numpad2: "Numpad2", 0x5A, 0x50, 0x62, 0x54, Numpad, ["numpad2"];
    Numpad3: "Numpad3", 0x5B, 0x51, 0x63, 0x55, Numpad, ["numpad3"];
    Numpad4: "Numpad4", 0x5C, 0x4B, 0x64, 0x56, Numpad, ["numpad4"];
    Numpad5: "Numpad5", 0x5D, 0x4C, 0x65, 0x57, Numpad, ["numpad5"];
    Numpad6: "Numpad6", 0x5E, 0x4D, 0x66, 0x58, Numpad, ["numpad6"];
    Numpad7: "Numpad7", 0x5F, 0x47, 0x67, 0x59, Numpad, ["numpad7"];
    Numpad8: "Numpad8", 0x60, 0x48, 0x68, 0x5B, Numpad, ["numpad8"];
    Numpad9: "Numpad9", 0x61, 0x49, 0x69, 0x5C, Numpad, ["numpad9"];
    Numpad0: "Numpad0", 0x62, 0x52, 0x60, 0x52, Numpad, ["numpad0"];
    NumpadDecimal: "NumpadDecimal", 0x63, 0x53, 0x6E, 0x41, Numpad, ["numpaddecimal"];
    IntlBackslash: "IntlBackslash", 0x64, 0x56, 0xE2, 0x0A, Punct, ["intlbackslash"];
    ContextMenu: "ContextMenu", 0x65, 0xE05D, 0x5D, 0x6E, Named, ["contextmenu"];
    NumpadEqual: "NumpadEqual", 0x67, 0x59, 0x92, 0x51, Numpad, ["numpadequal"];
    F13: "F13", 0x68, 0x64, 0x7C, 0x69, Function, ["f13"];
    F14: "F14", 0x69, 0x65, 0x7D, 0x6B, Function, ["f14"];
    F15: "F15", 0x6A, 0x66, 0x7E, 0x71, Function, ["f15"];
    F16: "F16", 0x6B, 0x67, 0x7F, 0x6A, Function, ["f16"];
    F17: "F17", 0x6C, 0x68, 0x80, 0x40, Function, ["f17"];
    F18: "F18", 0x6D, 0x69, 0x81, 0x4F, Function, ["f18"];
    F19: "F19", 0x6E, 0x6A, 0x82, 0x50, Function, ["f19"];
    F20: "F20", 0x6F, 0x6B, 0x83, 0x5A, Function, ["f20"];
    F21: "F21", 0x70, 0x6C, 0x84, 0xFF, Function, ["f21"];
    F22: "F22", 0x71, 0x6D, 0x85, 0xFF, Function, ["f22"];
    F23: "F23", 0x72, 0x6E, 0x86, 0xFF, Function, ["f23"];
    F24: "F24", 0x73, 0x76, 0x87, 0xFF, Function, ["f24"];
    Lang1: "Lang1", 0x90, 0x72, 0x15, 0x68, Named, ["lang1"];
    Lang2: "Lang2", 0x91, 0x71, 0x19, 0x66, Named, ["lang2"];
    AudioVolumeMute: "AudioVolumeMute", 0x7F, 0xE020, 0xAD, 0x4A, Media, ["mute"];
    AudioVolumeUp: "AudioVolumeUp", 0x80, 0xE030, 0xAF, 0x48, Media, ["volumeup"];
    AudioVolumeDown: "AudioVolumeDown", 0x81, 0xE02E, 0xAE, 0x49, Media, ["volumedown"];
    MediaPlayPause: "MediaPlayPause", 0x00, 0xE022, 0xB3, 0xFF, Media, ["playpause"];
    MediaTrackNext: "MediaTrackNext", 0x00, 0xE019, 0xB0, 0xFF, Media, ["nexttrack"];
    MediaTrackPrevious: "MediaTrackPrevious", 0x00, 0xE010, 0xB1, 0xFF, Media, ["prevtrack"];
    MediaStop: "MediaStop", 0x00, 0xE024, 0xB2, 0xFF, Media, ["stop"];
    Sleep: "Sleep", 0x00, 0xE05F, 0x5F, 0xFF, System, ["sleep"];
    ControlLeft: "ControlLeft", 0xE0, 0x1D, 0xA2, 0x3B, Modifier, [];
    ShiftLeft: "ShiftLeft", 0xE1, 0x2A, 0xA0, 0x38, Modifier, [];
    AltLeft: "AltLeft", 0xE2, 0x38, 0xA4, 0x3A, Modifier, [];
    MetaLeft: "MetaLeft", 0xE3, 0xE05B, 0x5B, 0x37, Modifier, [];
    ControlRight: "ControlRight", 0xE4, 0xE01D, 0xA3, 0x3E, Modifier, [];
    ShiftRight: "ShiftRight", 0xE5, 0x36, 0xA1, 0x3C, Modifier, [];
    AltRight: "AltRight", 0xE6, 0xE038, 0xA5, 0x3D, Modifier, [];
    MetaRight: "MetaRight", 0xE7, 0xE05C, 0x5C, 0x36, Modifier, [];
    Fn: "Fn", 0x00, 0x00, 0x00, 0x3F, Modifier, [];
}

/// A physical (or OS-visible) key: an index into [`KEYS`]. `Key::NONE` (0) means "no key".
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Key(pub u8);

impl Key {
    pub const NONE: Key = Key(0);

    #[inline]
    pub fn row(self) -> &'static KeyRow {
        &KEYS[self.0 as usize % KEY_COUNT]
    }
    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
    #[inline]
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
    /// The W3C code ("KeyC", "MetaLeft"). Only for explicit, user-requested output (explain, check).
    #[inline]
    pub fn code(self) -> &'static str {
        self.row().code
    }
    #[inline]
    pub fn class(self) -> KeyClass {
        self.row().class
    }
    /// Scan as the hook reports it (0xE0xx = extended).
    #[inline]
    pub fn scan(self) -> u16 {
        self.row().scan
    }
    #[inline]
    pub fn vk(self) -> u8 {
        self.row().vk
    }
    #[inline]
    pub fn is_extended(self) -> bool {
        self.row().scan & 0xE000 == 0xE000
    }
    /// Whether Windows' hook reports it with the extended flag. The keyboard layouts of Windows set that
    /// flag for the right Shift too, although its scan code is a plain one.
    #[inline]
    pub fn hook_extended(self) -> bool {
        self.is_extended() || self == Key::ShiftRight
    }
    #[inline]
    pub fn is_modifier(self) -> bool {
        matches!(self.class(), KeyClass::Modifier)
    }
    /// The scan code used in a Scancode Map entry (Num Lock is `00 45` there; Pause cannot be mapped).
    pub fn map_scan(self) -> u16 {
        if self == Key::NumLock {
            0x0045
        } else if self == Key::Pause {
            0
        } else {
            self.scan()
        }
    }
    /// Key whose Scancode Map scan is `scan`.
    pub fn from_map_scan(scan: u16) -> Option<Key> {
        if scan == 0x0045 {
            return Some(Key::NumLock);
        }
        if scan == 0xE045 {
            return None;
        }
        Key::from_scan(scan)
    }
    /// The canonical lower-case spelling used when printing chords (punctuation as the character,
    /// except `backslash` and `quote`, which need escaping in TOML keys).
    pub fn chord_name(self) -> &'static str {
        let row = self.row();
        if row.class == KeyClass::Punct
            && let Some(a) = row.aliases.iter().find(|a| a.len() == 1 && **a != "\\" && **a != "'")
        {
            return a;
        }
        match row.aliases.first() {
            Some(a) => a,
            None => row.code,
        }
    }

    /// Look a key up by the hook's scan (0xE0xx for extended). Num Lock / Pause are told apart by scan
    /// (0xE045 / 0x0045) because the hook reports Num Lock with the extended flag.
    #[inline]
    pub fn from_scan(scan: u16) -> Option<Key> {
        let idx = scan_slot(scan)?;
        let k = SCAN_INDEX[idx];
        if k == 0 { None } else { Some(Key(k)) }
    }

    /// Its code in Linux' input events (`KEY_*`).
    pub const fn evdev(self) -> u16 {
        match self {
            Key::NONE => 0,
            Key::NumLock => 69,
            Key::Pause => 119,
            Key::NumpadEnter => 96,
            Key::ControlRight => 97,
            Key::NumpadDivide => 98,
            Key::PrintScreen => 99,
            Key::AltRight => 100,
            Key::Home => 102,
            Key::ArrowUp => 103,
            Key::PageUp => 104,
            Key::ArrowLeft => 105,
            Key::ArrowRight => 106,
            Key::End => 107,
            Key::ArrowDown => 108,
            Key::PageDown => 109,
            Key::Insert => 110,
            Key::Delete => 111,
            Key::AudioVolumeMute => 113,
            Key::AudioVolumeDown => 114,
            Key::AudioVolumeUp => 115,
            Key::NumpadEqual => 117,
            Key::Lang1 => 122,
            Key::Lang2 => 123,
            Key::MetaLeft => 125,
            Key::MetaRight => 126,
            Key::ContextMenu => 127,
            Key::Sleep => 142,
            Key::MediaTrackNext => 163,
            Key::MediaPlayPause => 164,
            Key::MediaTrackPrevious => 165,
            Key::MediaStop => 166,
            Key::Fn => 464,
            Key(k) if k >= Key::F13.0 && k <= Key::F24.0 => 183 + (k - Key::F13.0) as u16,
            // The rest has the scan codes of the first PC keyboards, there and here.
            Key(k) => KEYS[k as usize].scan,
        }
    }

    /// `None` for codes of keys no shortcut can have.
    #[inline]
    pub fn from_evdev(code: u16) -> Option<Key> {
        match EVDEV_INDEX.get(code as usize) {
            None | Some(0) => None,
            Some(k) => Some(Key(*k)),
        }
    }

    /// Its code on a Mac (`kVK_*`); `None` for keys no Mac has.
    #[inline]
    pub fn kvk(self) -> Option<u16> {
        match self.row().kvk {
            0xFF => None,
            code => Some(code as u16),
        }
    }

    /// `None` for codes of keys no shortcut can have.
    #[inline]
    pub fn from_kvk(code: u16) -> Option<Key> {
        match KVK_INDEX.get(code as usize) {
            None | Some(0) => None,
            Some(k) => Some(Key(*k)),
        }
    }

    /// Look a key up by virtual key (first table row with that VK wins).
    #[inline]
    pub fn from_vk(vk: u8) -> Option<Key> {
        let k = VK_INDEX[vk as usize];
        if k == 0 { None } else { Some(Key(k)) }
    }

    /// Resolve a W3C code or grammar alias (case-insensitive).
    pub fn from_name(name: &str) -> Option<Key> {
        if name.is_empty() {
            return None;
        }
        for (i, row) in KEYS.iter().enumerate().skip(1) {
            if row.code.eq_ignore_ascii_case(name) || row.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
            {
                return Some(Key(i as u8));
            }
        }
        None
    }

    /// Every accepted spelling (codes and aliases); for did-you-mean suggestions.
    pub fn all_names() -> impl Iterator<Item = &'static str> {
        KEYS.iter().skip(1).flat_map(|r| core::iter::once(r.code).chain(r.aliases.iter().copied()))
    }

    pub fn all() -> impl Iterator<Item = Key> {
        (1..KEY_COUNT).map(|i| Key(i as u8))
    }
}

/// Redacting debug: text keys print only their class (design §8.5).
impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let row = self.row();
        if self.is_none() {
            f.write_str("Key(none)")
        } else if row.class.is_text() {
            write!(f, "Text({:?})", row.class)
        } else {
            write!(f, "Key({})", row.code)
        }
    }
}

const fn scan_slot(scan: u16) -> Option<usize> {
    let hi = scan & 0xFF00;
    let lo = (scan & 0xFF) as usize;
    if hi == 0 {
        Some(lo)
    } else if hi == 0xE000 {
        Some(256 + lo)
    } else {
        None
    }
}

static SCAN_INDEX: [u8; 512] = build_scan_index();
static VK_INDEX: [u8; 256] = build_vk_index();
static EVDEV_INDEX: [u8; 465] = build_evdev_index();
static KVK_INDEX: [u8; 0x80] = build_kvk_index();

const fn build_scan_index() -> [u8; 512] {
    let mut out = [0u8; 512];
    let mut i = 1;
    while i < KEY_COUNT {
        let scan = KEYS[i].scan;
        if scan != 0
            && let Some(slot) = scan_slot(scan)
            && out[slot] == 0
        {
            out[slot] = i as u8;
        }
        i += 1;
    }
    out
}

const fn build_evdev_index() -> [u8; 465] {
    let mut out = [0u8; 465];
    let mut i = 1;
    while i < KEY_COUNT {
        out[Key(i as u8).evdev() as usize] = i as u8;
        i += 1;
    }
    out
}

const fn build_kvk_index() -> [u8; 0x80] {
    let mut out = [0u8; 0x80];
    let mut i = 1;
    while i < KEY_COUNT {
        if KEYS[i].kvk != 0xFF {
            out[KEYS[i].kvk as usize] = i as u8;
        }
        i += 1;
    }
    out
}

const fn build_vk_index() -> [u8; 256] {
    let mut out = [0u8; 256];
    let mut i = 1;
    while i < KEY_COUNT {
        let vk = KEYS[i].vk as usize;
        if vk != 0 && out[vk] == 0 {
            out[vk] = i as u8;
        }
        i += 1;
    }
    out
}

/// A fixed-size set of keys (256 bits), allocation-free.
#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct KeySet([u64; 4]);

impl KeySet {
    pub const EMPTY: KeySet = KeySet([0; 4]);
    #[inline]
    pub fn contains(&self, k: Key) -> bool {
        let i = k.0 as usize;
        self.0[i >> 6] & (1u64 << (i & 63)) != 0
    }
    /// Insert; returns true if it was not present.
    #[inline]
    pub fn insert(&mut self, k: Key) -> bool {
        let i = k.0 as usize;
        let was = self.0[i >> 6] & (1u64 << (i & 63)) != 0;
        self.0[i >> 6] |= 1u64 << (i & 63);
        !was
    }
    /// Remove; returns true if it was present.
    #[inline]
    pub fn remove(&mut self, k: Key) -> bool {
        let i = k.0 as usize;
        let was = self.0[i >> 6] & (1u64 << (i & 63)) != 0;
        self.0[i >> 6] &= !(1u64 << (i & 63));
        was
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0 == [0; 4]
    }
    #[inline]
    pub fn clear(&mut self) {
        self.0 = [0; 4];
    }
    pub fn len(&self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }
    /// Iterate in key-index order (over a copy: the set may be mutated while iterating).
    pub fn iter(&self) -> KeySetIter {
        KeySetIter { words: self.0, word: 0 }
    }
}

/// Iterator over a [`KeySet`] snapshot.
pub struct KeySetIter {
    words: [u64; 4],
    word: usize,
}

impl Iterator for KeySetIter {
    type Item = Key;
    #[inline]
    fn next(&mut self) -> Option<Key> {
        while self.word < 4 {
            let w = self.words[self.word];
            if w != 0 {
                let bit = w.trailing_zeros() as usize;
                self.words[self.word] = w & (w - 1);
                return Some(Key((self.word * 64 + bit) as u8));
            }
            self.word += 1;
        }
        None
    }
}

impl fmt::Debug for KeySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_fits_in_u8() {
        const { assert!(KEY_COUNT < 256) };
    }

    #[test]
    fn scans_are_unique() {
        let mut seen = std::collections::HashMap::new();
        for k in Key::all() {
            let s = k.scan();
            if s == 0 {
                continue;
            }
            if let Some(prev) = seen.insert(s, k) {
                panic!("scan {s:#06x} used by {} and {}", prev.code(), k.code());
            }
        }
    }

    #[test]
    fn scan_round_trip() {
        for k in Key::all() {
            if k.scan() != 0 {
                assert_eq!(Key::from_scan(k.scan()), Some(k), "{}", k.code());
            }
        }
    }

    #[test]
    fn names_resolve_uniquely() {
        for k in Key::all() {
            assert_eq!(Key::from_name(k.code()), Some(k));
            for a in k.row().aliases {
                assert_eq!(Key::from_name(a), Some(k), "alias {a}");
            }
        }
        assert_eq!(Key::from_name("RETURN"), Some(Key::Enter));
        assert_eq!(Key::from_name("forwarddelete"), Some(Key::Delete));
        assert_eq!(Key::from_name("nope"), None);
    }

    #[test]
    fn numlock_pause_inversion() {
        assert_eq!(Key::from_scan(0xE045), Some(Key::NumLock));
        assert_eq!(Key::from_scan(0x0045), Some(Key::Pause));
        assert_eq!(Key::NumLock.map_scan(), 0x0045);
        assert_eq!(Key::from_map_scan(0x0045), Some(Key::NumLock));
        assert_eq!(Key::Pause.map_scan(), 0);
    }

    #[test]
    fn debug_redacts_text_keys() {
        assert_eq!(format!("{:?}", Key::KeyK), "Text(Letter)");
        assert_eq!(format!("{:?}", Key::Digit4), "Text(Digit)");
        assert_eq!(format!("{:?}", Key::MetaLeft), "Key(MetaLeft)");
    }

    #[test]
    fn keyset_basics() {
        let mut s = KeySet::EMPTY;
        assert!(s.insert(Key::KeyA));
        assert!(!s.insert(Key::KeyA));
        assert!(s.insert(Key::Fn));
        assert_eq!(s.len(), 2);
        assert!(s.remove(Key::KeyA));
        assert!(!s.contains(Key::KeyA));
        assert!(s.contains(Key::Fn));
    }

    /// A few by hand; `qa/ubuntu` checks all of them against the kernel's own header.
    #[test]
    fn linux_has_a_code_for_every_key() {
        for (k, code) in [
            (Key::Escape, 1),
            (Key::KeyA, 30),
            (Key::F11, 87),
            (Key::F13, 183),
            (Key::F24, 194),
            (Key::ControlRight, 97),
            (Key::MetaLeft, 125),
            (Key::MetaRight, 126),
            (Key::PrintScreen, 99),
            (Key::Pause, 119),
            (Key::NumLock, 69),
            (Key::NumpadEqual, 117),
            (Key::ContextMenu, 127),
            (Key::Fn, 464),
        ] {
            assert_eq!(k.evdev(), code, "{}", k.code());
        }
        let mut seen = std::collections::HashSet::new();
        for k in Key::all() {
            assert!(k.evdev() != 0 && seen.insert(k.evdev()), "{} has no code of its own", k.code());
            assert_eq!(Key::from_evdev(k.evdev()), Some(k));
        }
        for unknown in [0, 240, 255, 580, 767] {
            assert_eq!(Key::from_evdev(unknown), None);
        }
    }

    /// Some of `HIToolbox/Events.h`, and every key there and back.
    #[test]
    fn mac_key_codes() {
        for (key, code) in [
            (Key::KeyA, 0x00),
            (Key::KeyC, 0x08),
            (Key::IntlBackslash, 0x0A), // kVK_ISO_Section
            (Key::Enter, 0x24),
            (Key::MetaRight, 0x36),
            (Key::MetaLeft, 0x37),
            (Key::Fn, 0x3F),
            (Key::NumLock, 0x47), // kVK_ANSI_KeypadClear
            (Key::Lang2, 0x66),   // kVK_JIS_Eisu
            (Key::F13, 0x69),
            (Key::Insert, 0x72), // kVK_Help
            (Key::ArrowUp, 0x7E),
        ] {
            assert_eq!(key.kvk(), Some(code), "{}", key.code());
        }
        for key in Key::all() {
            if let Some(code) = key.kvk() {
                assert_eq!(Key::from_kvk(code), Some(key), "{}", key.code());
            }
        }
        assert_eq!(Key::PrintScreen.kvk(), None);
        for unknown in [0x34, 0x7F, 0xFF, 0x1234] {
            assert_eq!(Key::from_kvk(unknown), None);
        }
    }
}
