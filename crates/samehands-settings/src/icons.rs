//! One picture per shortcut, from an icon font: the one that comes with Windows, and Phosphor
//! (<https://phosphoricons.com>) where the system has none.

use samehands_config::shortcuts::What;

/// Name, place in Windows' font (Segoe Fluent Icons of Windows 11 and Segoe MDL2 Assets of Windows 10 share
/// them), name in Phosphor.
macro_rules! icons {
    ($($name:ident $windows:literal $phosphor:ident,)*) => {
        $(
            #[cfg(windows)]
            pub const $name: char = $windows;
            #[cfg(not(windows))]
            pub const $name: char = first(egui_phosphor::regular::$phosphor);
        )*
        #[cfg(test)]
        const ALL: &[(&str, char)] = &[$((stringify!($name), $name),)*];
    };
}

/// The character of a text with only one, from the part of Unicode that is free for everybody's use.
#[cfg(not(windows))]
const fn first(text: &str) -> char {
    let b = text.as_bytes();
    let code = (b[0] as u32 & 0x0F) << 12 | (b[1] as u32 & 0x3F) << 6 | (b[2] as u32 & 0x3F);
    match char::from_u32(code) {
        Some(c) if b.len() == 3 => c,
        _ => panic!("not one character of three bytes"),
    }
}

icons! {
    KEYBOARD '\u{E765}' KEYBOARD,
    NEW '\u{E710}' PLUS,
    TERMINAL '\u{E756}' TERMINAL_WINDOW,
    CHECK '\u{E73E}' CHECK,
    CANCEL '\u{E711}' X,
    PASS_THROUGH '\u{E8A7}' ARROW_SQUARE_OUT,
    OTHER '\u{E8D2}' TEXT_AA,
    VIDEO '\u{E714}' VIDEO_CAMERA,
    CROP '\u{E7A8}' CROP,
    CAMERA '\u{E722}' CAMERA,
    CUT '\u{E8C6}' SCISSORS,
    COPY '\u{E8C8}' COPY,
    PASTE '\u{E77F}' CLIPBOARD_TEXT,
    UNDO '\u{E7A7}' ARROW_U_UP_LEFT,
    REDO '\u{E7A6}' ARROW_U_UP_RIGHT,
    SELECT_ALL '\u{E8B3}' SELECTION_ALL,
    SEARCH '\u{E721}' MAGNIFYING_GLASS,
    HISTORY '\u{E81C}' CLOCK_COUNTER_CLOCKWISE,
    RETURN '\u{E751}' ARROW_ELBOW_DOWN_LEFT,
    BACKSPACE '\u{E750}' BACKSPACE,
    SELECT_TEXT '\u{E8AC}' CURSOR_TEXT,
    CHEVRON_LEFT '\u{E76B}' CARET_LEFT,
    CHEVRON_RIGHT '\u{E76C}' CARET_RIGHT,
    CHEVRON_UP '\u{E70E}' CARET_UP,
    CHEVRON_DOWN '\u{E70D}' CARET_DOWN,
    LINE_START '\u{E892}' CARET_LINE_LEFT,
    LINE_END '\u{E893}' CARET_LINE_RIGHT,
    SAVE '\u{E74E}' FLOPPY_DISK,
    SAVE_AS '\u{E792}' FLOPPY_DISK_BACK,
    OPEN '\u{E8E5}' FOLDER_OPEN,
    PRINT '\u{E749}' PRINTER,
    DOCUMENT '\u{E8A5}' FILE_TEXT,
    TRASH '\u{E74D}' TRASH,
    INFO '\u{E946}' INFO,
    OPEN_FOLDER '\u{E838}' FOLDER_OPEN,
    TAB '\u{E737}' BROWSER,
    LEFT '\u{E72B}' ARROW_LEFT,
    RIGHT '\u{E72A}' ARROW_RIGHT,
    UP '\u{E74A}' ARROW_UP,
    DOWN '\u{E74B}' ARROW_DOWN,
    FOLDER '\u{E8B7}' FOLDER,
    GLOBE '\u{E774}' GLOBE,
    DOWNLOAD '\u{E896}' DOWNLOAD_SIMPLE,
    CLEAR '\u{E894}' ERASER,
    HOME '\u{E80F}' HOUSE,
    STAR '\u{E734}' STAR,
    CODE '\u{E943}' CODE,
    SETTINGS '\u{E713}' GEAR,
    SWITCH '\u{E8AB}' SWAP,
    POWER '\u{E7E8}' POWER,
    MINIMIZE '\u{E921}' MINUS,
    HIDE '\u{ED1A}' EYE_SLASH,
    CLOSE '\u{E8BB}' X,
    FULL_SCREEN '\u{E740}' ARROWS_OUT,
    SNAP_LEFT '\u{E90C}' ARROW_LINE_LEFT,
    SNAP_RIGHT '\u{E90D}' ARROW_LINE_RIGHT,
    WINDOWS '\u{E7C4}' SQUARES_FOUR,
    MAXIMIZE '\u{E922}' SQUARE,
    MONITOR '\u{E7F4}' MONITOR,
    BOLD '\u{E8DD}' TEXT_B,
    ITALIC '\u{E8DB}' TEXT_ITALIC,
    UNDERLINE '\u{E8DC}' TEXT_UNDERLINE,
    LINK '\u{E71B}' LINK,
    ZOOM_IN '\u{E8A3}' MAGNIFYING_GLASS_PLUS,
    ZOOM_OUT '\u{E71F}' MAGNIFYING_GLASS_MINUS,
    ACTUAL_SIZE '\u{E73F}' ARROWS_IN,
    LOCK '\u{E72E}' LOCK,
    ACTIVITY '\u{E9D9}' PULSE,
    MOON '\u{E708}' MOON,
    ALL_APPS '\u{E71D}' DOTS_NINE,
    EMOJI '\u{E76E}' SMILEY,
    LANGUAGE '\u{E775}' TRANSLATE,
    VOLUME_DOWN '\u{E993}' SPEAKER_LOW,
    VOLUME_UP '\u{E995}' SPEAKER_HIGH,
    MUTE '\u{E74F}' SPEAKER_X,
    PLAY '\u{E768}' PLAY,
    CALCULATOR '\u{E8EF}' CALCULATOR,
}

pub fn of(what: &What) -> char {
    match what {
        What::Action(id) => action(id),
        What::Send(_) => KEYBOARD,
        What::Nothing => CANCEL,
        What::PassThrough => PASS_THROUGH,
        What::Other(_) => OTHER,
    }
}

fn action(id: &str) -> char {
    let (kind, name) = id.split_once('.').unwrap_or((id, ""));
    match (kind, name) {
        ("screenshot", "toolbar") => VIDEO,
        ("screenshot", n) if n.starts_with("region") => CROP,
        ("screenshot", _) => CAMERA,

        ("edit", "cut") => CUT,
        ("edit", "copy") => COPY,
        ("edit", n) if n.starts_with("paste") => PASTE,
        ("edit", "undo") => UNDO,
        ("edit", "redo") => REDO,
        ("edit", "select_all") => SELECT_ALL,
        ("edit", "cancel") => CANCEL,
        ("edit", _) => SEARCH,
        ("clipboard", _) | ("browser", "history") => HISTORY,

        ("text", "open_line") => RETURN,
        ("text", n) if n.starts_with("delete") || n.starts_with("kill") => BACKSPACE,
        ("text", n) if n.starts_with("select") => SELECT_TEXT,
        ("text", n) if n.ends_with("left") => CHEVRON_LEFT,
        ("text", n) if n.ends_with("right") => CHEVRON_RIGHT,
        ("text", "line_start") => LINE_START,
        ("text", "line_end") => LINE_END,
        ("text", n) if n.ends_with("start") || n.ends_with("up") => CHEVRON_UP,
        ("text", _) => CHEVRON_DOWN,

        ("doc", "save") => SAVE,
        ("doc", "save_as") => SAVE_AS,
        ("doc", "open") => OPEN,
        ("doc", "print") => PRINT,
        ("doc", _) => DOCUMENT,
        ("file", "move_to_trash") => TRASH,
        ("file", "duplicate") => COPY,
        ("file", "get_info") => INFO,
        ("file", _) => OPEN_FOLDER,

        ("tab", "new") | ("desktop", "new_space") => NEW,
        ("tab", "prev") | ("desktop", "space_left") => CHEVRON_LEFT,
        ("tab", "next") | ("desktop", "space_right") => CHEVRON_RIGHT,
        ("tab", _) => TAB,
        ("nav", "back") => LEFT,
        ("nav", "forward") => RIGHT,
        ("nav", "parent_folder") => UP,
        ("nav", "go_to_folder") => FOLDER,
        ("nav", _) => GLOBE,
        ("browser", "downloads") => DOWNLOAD,
        ("browser", "clear_data") => CLEAR,
        ("browser", "home_page") => HOME,
        ("browser", "bookmarks_manager") => STAR,
        ("browser", "search_web") | ("launcher", _) => SEARCH,
        ("browser", _) => CODE,

        ("app", "settings") => SETTINGS,
        ("app", "switcher") => SWITCH,
        ("app", "quit") => POWER,
        ("app", "minimize_all_windows") | ("window", "minimize") => MINIMIZE,
        ("app", _) => HIDE,
        ("window", "close" | "close_all_of_app") => CLOSE,
        ("window", "toggle_fullscreen") => FULL_SCREEN,
        ("window", "snap_left") => SNAP_LEFT,
        ("window", "snap_right") => SNAP_RIGHT,
        ("window", n) if n.starts_with("cycle") => WINDOWS,
        ("window", _) => MAXIMIZE,
        ("desktop", "show_desktop") => MONITOR,
        ("desktop", _) => WINDOWS,

        ("format", "bold") => BOLD,
        ("format", "italic") => ITALIC,
        ("format", "underline") => UNDERLINE,
        ("format", _) => LINK,
        ("view", "zoom_in") => ZOOM_IN,
        ("view", "zoom_out") => ZOOM_OUT,
        ("view", _) => ACTUAL_SIZE,

        ("system", "lock_screen") => LOCK,
        ("system", "force_quit") => ACTIVITY,
        ("system", "sleep") => MOON,
        ("system", _) => ALL_APPS,
        ("input", "emoji_picker") => EMOJI,
        ("input", _) => LANGUAGE,
        ("media", "volume_down") => VOLUME_DOWN,
        ("media", "volume_up") => VOLUME_UP,
        ("media", "mute") => MUTE,
        ("media", _) => PLAY,
        ("keypad", _) => CALCULATOR,

        ("vscode:editor", n) => code(n),
        _ => KEYBOARD,
    }
}

fn code(name: &str) -> char {
    match name.trim_start_matches("action.") {
        "moveLinesUpAction" => UP,
        "moveLinesDownAction" => DOWN,
        "copyLinesUpAction" | "copyLinesDownAction" => COPY,
        "startFindReplaceAction" => SEARCH,
        "outdentLines" => LEFT,
        "indentLines" => RIGHT,
        "deleteLines" => TRASH,
        "fold" => CHEVRON_UP,
        "unfold" => CHEVRON_DOWN,
        _ => CODE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icons_are_where_fonts_keep_them() {
        for (name, icon) in ALL {
            assert!(('\u{E000}'..='\u{F8FF}').contains(icon), "{name}");
        }
    }

    #[test]
    fn every_action_has_a_picture_of_its_own_kind() {
        for os in samehands_core::Os::ALL {
            let lib = samehands_config::shortcuts::library("", os);
            for a in lib.actions.iter().filter(|a| !a.id.starts_with("samehands.")) {
                assert_ne!(of(&What::Action(a.id.clone())), KEYBOARD, "{} has no icon", a.id);
            }
        }
    }
}
