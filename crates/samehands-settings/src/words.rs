//! What the window says where the systems differ.

use samehands_core::Os;

/// A step on the way to "On", or a question about it: its name and its button.
pub struct Step {
    pub name: &'static str,
    pub button: &'static str,
}

/// The computer starts again, or only the user's session.
pub struct Restart {
    pub step: Step,
    pub heading: &'static str,
    pub text: &'static str,
    pub yes: &'static str,
    pub failed: &'static str,
}

pub struct Words {
    /// While it is being turned on or off.
    pub busy: &'static str,
    pub off: &'static str,
    pub by_itself: &'static str,
    /// Where "Resume" is.
    pub paused: &'static str,
    pub install: Step,
    /// Good to know before that step, and before turning it off.
    pub permission: &'static str,
    pub permission_off: &'static str,
    /// Good to know before a step for a change of the keys.
    pub change: Step,
    pub restart: Restart,
    /// Another program changes the same keys: what to do about it, and why.
    pub rival: Step,
    pub rival_more: &'static str,
    /// A changed place of a key waits for a permission and a restart.
    pub keys_wait: bool,
    /// Where an Apple keyboard is, if nobody has to look for it.
    pub apple_keyboard: Option<&'static str>,
    /// What the computer's own key is for, where one can stay with Mac shortcuts.
    pub system_key: &'static str,
    /// The computer's own key within a chord: "Win".
    pub sign: &'static str,
    /// An example for the search.
    pub example: &'static str,
    /// Terminals where ⌘C stays Ctrl+C, whatever is on the list.
    pub no_terminals: &'static [&'static str],
}

const FAR: &str = "Terminals in a web page, in a remote desktop or in a virtual machine.";

const PANIC: &str = "If the keyboard ever acts up, press both Shift keys and Esc together. That resets it; \
                     pressing them again within 3 seconds pauses Same Hands.";

/// Where only the computer knows which program it is.
const OTHER: Step = Step { name: "Stop the other program", button: "Which one?" };

const WINDOWS: Words = Words {
    busy: "Answer the question Windows asks you.",
    off: "Your keyboard works the way Windows sets it up.",
    by_itself: "Windows does these shortcuts by itself, with every key as it is printed.",
    paused: "To go on, click the Same Hands icon next to the clock and choose Resume.",
    install: Step { name: "Install", button: "Install…" },
    permission: "Windows asks for your permission once.",
    permission_off: "Windows asks for your permission. ",
    change: Step { name: "Allow the change", button: "Allow…" },
    restart: Restart {
        step: Step { name: "Restart the PC", button: "Restart…" },
        heading: "Restart the PC now?",
        text: "Save your work first: Windows closes all programs.",
        yes: "Restart now",
        failed: "The restart did not start",
    },
    rival: Step { name: "Turn off Keyboard Manager", button: "Open PowerToys" },
    rival_more: "PowerToys Keyboard Manager changes the same keys. Switch it off there; the rest of PowerToys \
                 can stay on.",
    keys_wait: true,
    apple_keyboard: None,
    system_key: "It opens the Start menu and keeps shortcuts like Win+E and Win+L.",
    sign: "Win",
    example: "Win+V",
    no_terminals: &[
        "JetBrains apps (IntelliJ IDEA, PyCharm and others) and Zed: Same Hands cannot tell their terminal from \
         the editor. It could only take the whole window, and then ⌘S, ⌘Z and most other ⌘ keys would do \
         nothing in the editor either.",
        FAR,
    ],
};

const LINUX: Words = Words {
    busy: "This takes a moment.",
    off: "Your keyboard works the way Linux sets it up.",
    by_itself: "Linux does these shortcuts by itself, with every key as it is printed.",
    paused: "To go on, click the Same Hands icon in the top bar and choose Resume.",
    install: Step { name: "Turn on", button: "Turn on" },
    permission: "",
    permission_off: "",
    change: Step { name: "Turn on", button: "Turn on" },
    restart: Restart {
        step: Step { name: "Log out and in, once", button: "Log out…" },
        heading: "Log out now?",
        text: "Save your work first: all programs are closed. Then log in again.",
        yes: "Log out",
        failed: "Logging out did not start",
    },
    rival: OTHER,
    rival_more: "It has taken the keyboard, and only one program can.",
    keys_wait: false,
    apple_keyboard: None,
    system_key: "It opens the overview and keeps shortcuts like Super+A and Super+L.",
    sign: "Super",
    example: "Super+D",
    no_terminals: &[
        "Terminals inside other apps, such as JetBrains apps and Zed: Same Hands cannot tell them from the \
         editor. In VS Code and Cursor, ⌘C copies all the same.",
        FAR,
    ],
};

const MAC: Words = Words {
    busy: "This takes a moment.",
    off: "Your keyboard works the way macOS sets it up.",
    by_itself: "macOS does these shortcuts by itself, with every key as it is printed.",
    paused: "To go on, press both Shift keys and Esc, twice.",
    install: Step { name: "Allow it in System Settings", button: "Open Settings…" },
    permission: "Under Privacy & Security > Accessibility, switch Same Hands on.",
    permission_off: "",
    change: Step { name: "Turn on", button: "Turn on…" },
    restart: Restart {
        step: Step { name: "Restart the Mac", button: "Restart…" },
        heading: "Restart the Mac now?",
        text: "Save your work first: all programs are closed.",
        yes: "Restart",
        failed: "The restart did not start",
    },
    rival: OTHER,
    rival_more: "It changes the same keys.",
    keys_wait: false,
    apple_keyboard: Some("Built in, or any Apple keyboard"),
    system_key: "",
    sign: "⌘",
    example: "⌘Q",
    no_terminals: &[],
};

impl Words {
    pub fn on(os: Os) -> &'static Words {
        match os {
            Os::Windows => &WINDOWS,
            Os::Linux => &LINUX,
            Os::Macos => &MAC,
        }
    }
}

impl Restart {
    /// What to know before it.
    pub fn about(&self) -> String {
        format!("{}\n\n{PANIC}", self.text)
    }
}
