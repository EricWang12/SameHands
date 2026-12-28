//! Foreground context (design §4.13): app facts -> context id, packed for the hook thread.

use crate::keymap::ContextMode;

/// What the context thread knows about the foreground window. Only the fields matchers read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppFacts {
    /// Lower-case executable base name, e.g. `windowsterminal.exe`.
    pub exe_name: String,
    /// Full executable path (forward or back slashes), lower-case.
    pub exe_path: String,
    /// Top-level window class.
    pub window_class: String,
    /// Class of the control with the keyboard, as the app reports it to Windows' accessibility
    /// interface: for web content the element's class names, separated by spaces. Empty = not known.
    pub focus_class: String,
    pub elevated: bool,
}

/// The view the hook thread reads per event.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ContextView {
    pub id: u16,
    pub flags: u16,
    pub generation: u32,
}

impl ContextView {
    /// Pack as `generation:32 | flags:16 | id:16` for an `AtomicU64` cell.
    #[inline]
    pub const fn pack(self) -> u64 {
        ((self.generation as u64) << 32) | ((self.flags as u64) << 16) | self.id as u64
    }
    #[inline]
    pub const fn unpack(v: u64) -> ContextView {
        ContextView { id: v as u16, flags: (v >> 16) as u16, generation: (v >> 32) as u32 }
    }
}

/// One matcher (fields AND; values within a list OR). Empty lists are "not given".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matcher {
    /// Lower-case exe base names.
    pub exe: Vec<String>,
    /// Window classes (case-sensitive, as Windows reports them).
    pub class: Vec<String>,
    /// Lower-case path globs (`*` and `?`), forward slashes.
    pub path: Vec<String>,
    /// Class names of the control with the keyboard: a part of an app, such as the terminal in an
    /// editor. Only next to one of the fields above.
    pub focus_class: Vec<String>,
}

impl Matcher {
    /// Matches nothing: no field says which app.
    pub fn is_inert(&self) -> bool {
        self.exe.is_empty() && self.class.is_empty() && self.path.is_empty()
    }
    pub fn matches(&self, f: &AppFacts) -> bool {
        self.matches_app(f)
            && (self.focus_class.is_empty()
                || f.focus_class.split_ascii_whitespace().any(|c| self.focus_class.iter().any(|m| m == c)))
    }
    /// `matches`, wherever the keyboard is in the app.
    fn matches_app(&self, f: &AppFacts) -> bool {
        if self.is_inert() {
            return false;
        }
        if !self.exe.is_empty() && !self.exe.contains(&f.exe_name) {
            return false;
        }
        if !self.class.is_empty() && !self.class.contains(&f.window_class) {
            return false;
        }
        if !self.path.is_empty() {
            let p = f.exe_path.replace('\\', "/");
            if !self.path.iter().any(|g| glob_match(g, &p)) {
                return false;
            }
        }
        true
    }
    /// Number of given fields: a more specific matcher wins ties. A part of an app comes before any
    /// description of the whole app.
    pub fn specificity(&self) -> u8 {
        (!self.exe.is_empty()) as u8
            + (!self.class.is_empty()) as u8
            + (!self.path.is_empty()) as u8
            + 4 * (!self.focus_class.is_empty()) as u8
    }
}

/// Simple glob: `*` any run, `?` one char; case-insensitive (inputs are lower-cased by callers).
pub fn glob_match(pat: &str, s: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = s.chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi].eq_ignore_ascii_case(&t[ti])) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ti;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// One resolvable entry: a context id with the matchers that select it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolverEntry {
    pub context: u16,
    /// Higher wins among matching entries (apps above group-only contexts).
    pub rank: u32,
    pub matchers: Vec<Matcher>,
    pub mode: ContextMode,
    pub flags: u16,
    /// App or group id, for status text.
    pub label: String,
}

/// Compiled resolver used by the context thread (T4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppResolver {
    pub entries: Vec<ResolverEntry>,
}

impl AppResolver {
    /// Does the context of this app depend on which control has the keyboard?
    pub fn reads_focus(&self, f: &AppFacts) -> bool {
        self.entries.iter().flat_map(|e| &e.matchers).any(|m| !m.focus_class.is_empty() && m.matches_app(f))
    }

    /// Resolve facts to (context id, mode, flags, label). No match -> global (context 0).
    pub fn resolve(&self, f: &AppFacts) -> (u16, ContextMode, u16, &str) {
        let mut best: Option<(&ResolverEntry, u8)> = None;
        for e in &self.entries {
            for m in &e.matchers {
                if m.matches(f) {
                    let spec = m.specificity();
                    let better = match best {
                        None => true,
                        Some((b, bs)) => (e.rank, spec) > (b.rank, bs),
                    };
                    if better {
                        best = Some((e, spec));
                    }
                }
            }
        }
        match best {
            Some((e, _)) => (e.context, e.mode, e.flags, e.label.as_str()),
            None => (0, ContextMode::Active, 0, "global"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(exe: &str, class: &str) -> AppFacts {
        AppFacts {
            exe_name: exe.to_string(),
            exe_path: format!("c:/x/{exe}"),
            window_class: class.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn pack_round_trip() {
        let v = ContextView { id: 513, flags: 7, generation: 0xDEAD_BEEF };
        assert_eq!(ContextView::unpack(v.pack()), v);
    }

    #[test]
    fn explorer_vs_desktop() {
        let r = AppResolver {
            entries: vec![
                ResolverEntry {
                    context: 1,
                    rank: 100,
                    matchers: vec![Matcher {
                        exe: vec!["explorer.exe".into()],
                        class: vec!["CabinetWClass".into()],
                        ..Default::default()
                    }],
                    mode: ContextMode::Active,
                    flags: 0,
                    label: "explorer".into(),
                },
                ResolverEntry {
                    context: 2,
                    rank: 100,
                    matchers: vec![Matcher {
                        exe: vec!["explorer.exe".into()],
                        class: vec!["Progman".into(), "WorkerW".into()],
                        ..Default::default()
                    }],
                    mode: ContextMode::Active,
                    flags: 0,
                    label: "desktop".into(),
                },
            ],
        };
        assert_eq!(r.resolve(&facts("explorer.exe", "CabinetWClass")).0, 1);
        assert_eq!(r.resolve(&facts("explorer.exe", "WorkerW")).0, 2);
        assert_eq!(r.resolve(&facts("explorer.exe", "Shell_TrayWnd")).0, 0);
        assert_eq!(r.resolve(&facts("notepad.exe", "Notepad")).0, 0);
    }

    /// An app whose window holds both a terminal and ordinary text fields, next to a console window.
    fn app_with_a_terminal_in_it() -> AppResolver {
        let entry = |context: u16, label: &str, m: Matcher| ResolverEntry {
            context,
            rank: 1000,
            matchers: vec![m],
            mode: ContextMode::Active,
            flags: 0,
            label: label.into(),
        };
        let exe = || vec!["code.exe".to_string()];
        AppResolver {
            entries: vec![
                entry(
                    1,
                    "code: terminal",
                    Matcher {
                        exe: exe(),
                        focus_class: vec!["xterm-helper-textarea".into()],
                        ..Default::default()
                    },
                ),
                // Everything else a matcher can say about the app, and declared after the terminal.
                entry(
                    2,
                    "code",
                    Matcher {
                        exe: exe(),
                        class: vec!["Chrome_WidgetWin_1".into()],
                        path: vec!["*/code.exe".into()],
                        ..Default::default()
                    },
                ),
                entry(
                    3,
                    "conhost",
                    Matcher { class: vec!["ConsoleWindowClass".into()], ..Default::default() },
                ),
            ],
        }
    }

    #[test]
    fn a_terminal_inside_an_app_is_told_by_the_control_with_the_keyboard() {
        let r = app_with_a_terminal_in_it();
        let at = |class: &str| {
            let f = AppFacts { focus_class: class.into(), ..facts("code.exe", "Chrome_WidgetWin_1") };
            r.resolve(&f).0
        };
        assert_eq!(at("xterm-helper-textarea"), 1);
        // A web page gives an element several names; one of them is enough, part of one is not.
        assert_eq!(at("focus xterm-helper-textarea  wide"), 1);
        assert_eq!(at("xterm-helper-textarea-2"), 2);
        assert_eq!(at("inputarea monaco-mouse-cursor-text"), 2);
        // Not known (yet): the app's own rules.
        assert_eq!(at(""), 2);
    }

    #[test]
    fn only_apps_with_a_terminal_in_them_are_asked_for_the_control() {
        let r = app_with_a_terminal_in_it();
        assert!(r.reads_focus(&facts("code.exe", "Chrome_WidgetWin_1")));
        assert!(r.reads_focus(&facts("code.exe", "#32770")));
        assert!(!r.reads_focus(&facts("cmd.exe", "ConsoleWindowClass")));
        assert!(!r.reads_focus(&facts("chrome.exe", "Chrome_WidgetWin_1")));
    }

    #[test]
    fn a_matcher_needs_more_than_a_control() {
        // It would mean asking every program that comes to the front.
        let m = Matcher { focus_class: vec!["xterm-helper-textarea".into()], ..Default::default() };
        assert!(m.is_inert());
        assert!(!m.matches(&AppFacts { focus_class: "xterm-helper-textarea".into(), ..Default::default() }));
    }

    #[test]
    fn globs() {
        assert!(glob_match(
            "d:/steamlibrary/steamapps/common/*",
            "d:/steamlibrary/steamapps/common/game/x.exe"
        ));
        assert!(glob_match("*.exe", "a.exe"));
        assert!(!glob_match("*.exe", "a.dll"));
        assert!(glob_match("a?c", "abc"));
    }
}
