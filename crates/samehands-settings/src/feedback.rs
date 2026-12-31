//! What the user has to say goes to GitHub in a link that their browser opens: a new issue, filled in, which
//! they send there. Same Hands itself never goes online.

/// Where Same Hands lives.
pub const PROJECT: &str = "https://github.com/EricWang12/SameHands";
/// How to change something in it.
pub const CONTRIBUTING: &str = "https://github.com/EricWang12/SameHands/blob/main/CONTRIBUTING.md";

/// Characters in a link. On Windows it can have at most 2081.
const LONGEST: usize = 2000;
/// Characters in a title.
const TITLE: usize = 70;
/// In place of a text that is too long. No comment: GitHub does not show what somebody pastes into one.
const PASTE: &str = "Paste your text here, over this line: it is on the clipboard.";

/// A new issue on GitHub.
#[derive(PartialEq, Eq, Debug)]
pub struct Issue {
    /// The page that shows it, filled in.
    pub page: String,
    /// What is too long for a link: the user has to paste it there.
    pub paste: Option<String>,
}

impl Issue {
    /// `about` is what the text leaves out, such as the version.
    pub fn new(text: &str, about: &str) -> Issue {
        let text = text.trim();
        let title = encoded(&title(text));
        let page = |body: &str| format!("{PROJECT}/issues/new?title={title}&body={}", encoded(body));
        let body = format!("{text}\n\n---\n{about}");
        let all = page(&body);
        if all.len() <= LONGEST {
            Issue { page: all, paste: None }
        } else {
            Issue { page: page(PASTE), paste: Some(body) }
        }
    }
}

/// The first line, or its start.
fn title(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim_end();
    if line.chars().count() <= TITLE {
        return line.into();
    }
    line.chars().take(TITLE - 1).chain(['…']).collect()
}

/// As a part of a link: no character that means something there.
fn encoded(text: &str) -> String {
    let mut link = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => link.push(b.into()),
            _ => link.push_str(&format!("%{b:02X}")),
        }
    }
    link
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABOUT: &str = "Same Hands 0.3.0 (on) · Windows 11";

    /// What GitHub finds in a link: the title and the body.
    #[track_caller]
    fn read(page: &str) -> (String, String) {
        let start = "https://github.com/EricWang12/SameHands/issues/new?title=";
        let (title, body) = page.strip_prefix(start).and_then(|p| p.split_once("&body=")).expect(page);
        (decoded(title), decoded(body))
    }

    fn decoded(part: &str) -> String {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~%".contains(&b);
        assert!(part.bytes().all(plain), "a browser could change this: {part}");
        let mut pieces = part.split('%');
        let mut bytes = pieces.next().unwrap().as_bytes().to_vec();
        for p in pieces {
            bytes.push(u8::from_str_radix(&p[..2], 16).unwrap());
            bytes.extend(&p.as_bytes()[2..]);
        }
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn every_character_arrives() {
        let text = "⌘E & Ctrl+E: 100% \"nothing\"?\n\n#1 <b>粘贴</b> = \\ 'x' ~ %20 🙂";
        let i = Issue::new(text, ABOUT);
        let (title, body) = read(&i.page);
        assert_eq!(title, "⌘E & Ctrl+E: 100% \"nothing\"?");
        assert_eq!(body, format!("{text}\n\n---\n{ABOUT}"));
        assert_eq!(i.paste, None);
    }

    #[test]
    fn the_first_line_is_the_title() {
        let title = |text: &str| read(&Issue::new(text, ABOUT).page).0;
        assert_eq!(title("\n  Paste does nothing.  \nYesterday it did."), "Paste does nothing.");
        assert_eq!(title(&"很".repeat(70)), "很".repeat(70));
        assert_eq!(title(&"很".repeat(71)), format!("{}…", "很".repeat(69)));
    }

    /// A longer link does not work on Windows, and nobody would be told.
    #[test]
    fn what_a_link_cannot_hold_is_there_to_paste() {
        let text = |n: usize| format!("It is long\n{}", "a".repeat(n));
        let of = |n: usize| Issue::new(&text(n), ABOUT);
        let most = (0..5000).take_while(|n| of(*n).paste.is_none()).last().expect("a short text fits");
        assert_eq!(of(most).page.len(), 2000);
        assert_eq!(read(&of(most).page).1, format!("{}\n\n---\n{ABOUT}", text(most)));
        for n in [most + 1, 100_000] {
            let i = of(n);
            let (title, body) = read(&i.page);
            assert_eq!(title, "It is long");
            assert!(i.page.len() < 2000 && body.contains("Paste your text here"), "{body}");
            assert!(!body.contains("<!--"), "nobody would see what is pasted into a comment: {body}");
            assert_eq!(i.paste, Some(format!("{}\n\n---\n{ABOUT}", text(n))));
        }
    }
}
