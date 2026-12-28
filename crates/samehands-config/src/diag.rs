//! Diagnostics (config-spec §10): stable `SH` codes with file:line:column.

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

/// One diagnostic. Messages are our own wording; they never quote file text (the elevated
/// worker may show them in the tray).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Diag {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    /// Logical file name (e.g. `samehands.toml`, `data/profiles/mac.toml`); empty = not file-bound.
    pub file: String,
    pub line: u32,
    pub col: u32,
    /// A suggested edit, in words.
    pub fix: Option<String>,
}

impl Diag {
    pub fn new(code: &'static str, severity: Severity, message: impl Into<String>) -> Diag {
        Diag { code, severity, message: message.into(), file: String::new(), line: 0, col: 0, fix: None }
    }
    pub fn at(mut self, file: &str, pos: (u32, u32)) -> Diag {
        self.file = file.to_string();
        self.line = pos.0;
        self.col = pos.1;
        self
    }
    pub fn with_fix(mut self, fix: impl Into<String>) -> Diag {
        self.fix = Some(fix.into());
        self
    }
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
    /// JSON object (config-spec §12 `check --format json`), hand-written to keep this crate light.
    pub fn to_json(&self) -> String {
        let mut s = String::from("{");
        s.push_str(&format!("\"code\":{},", json_str(self.code)));
        s.push_str(&format!("\"severity\":{},", json_str(self.severity.as_str())));
        s.push_str(&format!("\"message\":{},", json_str(&self.message)));
        s.push_str(&format!("\"file\":{},", json_str(&self.file)));
        s.push_str(&format!("\"line\":{},\"col\":{}", self.line, self.col));
        if let Some(f) = &self.fix {
            s.push_str(&format!(",\"fixes\":[{{\"title\":{}}}]", json_str(f)));
        }
        s.push('}');
        s
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.file.is_empty() {
            if self.line > 0 {
                write!(f, "{}:{}:{}  ", self.file, self.line, self.col)?;
            } else {
                write!(f, "{}  ", self.file)?;
            }
        }
        write!(f, "{} {}  {}", self.severity.as_str(), self.code, self.message)?;
        if let Some(fix) = &self.fix {
            write!(f, "\n    fix: {fix}")?;
        }
        Ok(())
    }
}

pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Byte offset -> 1-based (line, column in characters).
#[derive(Clone, Debug, Default)]
pub struct LineIndex {
    starts: Vec<usize>,
    text: String,
}

impl LineIndex {
    pub fn new(text: &str) -> LineIndex {
        let mut starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        LineIndex { starts, text: text.to_string() }
    }
    pub fn pos(&self, offset: usize) -> (u32, u32) {
        let line = match self.starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let start = self.starts[line];
        let end = offset.min(self.text.len());
        let col = self.text.get(start..end).map(|s| s.chars().count()).unwrap_or(0);
        (line as u32 + 1, col as u32 + 1)
    }
}

/// Summary counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub errors: usize,
    pub warnings: usize,
    pub info: usize,
}

pub fn summarize(diags: &[Diag]) -> Summary {
    let mut s = Summary::default();
    for d in diags {
        match d.severity {
            Severity::Error => s.errors += 1,
            Severity::Warning => s.warnings += 1,
            Severity::Info => s.info += 1,
        }
    }
    s
}

/// Closest candidate for a did-you-mean hint.
pub fn did_you_mean<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let w = word.to_ascii_lowercase();
    candidates
        .into_iter()
        .map(|c| (strsim::jaro_winkler(&w, &c.to_ascii_lowercase()), c))
        .filter(|(score, _)| *score > 0.82)
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_index() {
        let li = LineIndex::new("a = 1\nbb = 2\n");
        assert_eq!(li.pos(0), (1, 1));
        assert_eq!(li.pos(6), (2, 1));
        assert_eq!(li.pos(9), (2, 4));
    }

    #[test]
    fn suggestions() {
        assert_eq!(did_you_mean("engin", ["engine", "safety"]), Some("engine"));
        assert_eq!(did_you_mean("zzz", ["engine", "safety"]), None);
    }
}
