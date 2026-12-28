//! The e2e report, written as `e2e-report.json` and `e2e-report.md`.
//!
//! JSON shape (the sandbox kit folds it into its own summary):
//! `{"passed":n,"failed":n,"skipped":n,"checks":[{"suite","name","status","ok","expected","actual","note"}]}`;
//! `status` is "pass", "fail" or "skip" (`ok` is true only for a pass).

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    /// The check could not run here (e.g. its context is not present in the sandbox); not a failure.
    Skip,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub suite: String,
    pub name: String,
    pub outcome: Outcome,
    /// What the pure engine predicted (the visible stream, or a word for a side-effect check).
    pub expected: String,
    /// What actually happened (the recorded stream, or the observed side effect).
    pub actual: String,
    pub note: String,
}

impl Check {
    pub fn pass(suite: &str, name: &str, expected: impl Into<String>, actual: impl Into<String>) -> Check {
        Check {
            suite: suite.into(),
            name: name.into(),
            outcome: Outcome::Pass,
            expected: expected.into(),
            actual: actual.into(),
            note: String::new(),
        }
    }

    pub fn fail(
        suite: &str,
        name: &str,
        expected: impl Into<String>,
        actual: impl Into<String>,
        note: impl Into<String>,
    ) -> Check {
        Check {
            suite: suite.into(),
            name: name.into(),
            outcome: Outcome::Fail,
            expected: expected.into(),
            actual: actual.into(),
            note: note.into(),
        }
    }

    /// A check equals its expectation iff `actual == expected`; build it either way.
    pub fn compare(suite: &str, name: &str, expected: &str, actual: &str) -> Check {
        if expected == actual {
            Check::pass(suite, name, expected, actual)
        } else {
            Check::fail(suite, name, expected, actual, "stream differs from the engine prediction")
        }
    }

    pub fn skip(suite: &str, name: &str, note: impl Into<String>) -> Check {
        Check {
            suite: suite.into(),
            name: name.into(),
            outcome: Outcome::Skip,
            expected: String::new(),
            actual: String::new(),
            note: note.into(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub checks: Vec<Check>,
}

#[derive(Serialize)]
struct CheckJson<'a> {
    suite: &'a str,
    name: &'a str,
    /// "pass", "fail" or "skip": the field the sandbox script folds on (a skip is not a failure).
    status: &'static str,
    /// True only for a pass (kept for readers of the first contract).
    ok: bool,
    expected: &'a str,
    actual: &'a str,
    note: &'a str,
}

#[derive(Serialize)]
struct ReportJson<'a> {
    passed: usize,
    failed: usize,
    skipped: usize,
    checks: Vec<CheckJson<'a>>,
}

impl Report {
    /// Also says it at once: if the driver hangs, the last line shows where.
    pub fn push(&mut self, c: Check) {
        eprintln!("{:?} {} {} {}", c.outcome, c.suite, c.name, c.note);
        self.checks.push(c);
    }

    pub fn passed(&self) -> usize {
        self.count(Outcome::Pass)
    }
    pub fn failed(&self) -> usize {
        self.count(Outcome::Fail)
    }
    pub fn skipped(&self) -> usize {
        self.count(Outcome::Skip)
    }

    fn count(&self, o: Outcome) -> usize {
        self.checks.iter().filter(|c| c.outcome == o).count()
    }

    /// Exit 0 when nothing failed (skips are not failures), else 1. Set-up refusal is exit 2 and is
    /// handled by the caller before any report exists.
    pub fn exit_code(&self) -> i32 {
        if self.failed() > 0 { 1 } else { 0 }
    }

    pub fn to_json(&self) -> String {
        let j = ReportJson {
            passed: self.passed(),
            failed: self.failed(),
            skipped: self.skipped(),
            checks: self
                .checks
                .iter()
                .map(|c| CheckJson {
                    suite: &c.suite,
                    name: &c.name,
                    status: match c.outcome {
                        Outcome::Pass => "pass",
                        Outcome::Fail => "fail",
                        Outcome::Skip => "skip",
                    },
                    ok: c.outcome == Outcome::Pass,
                    expected: &c.expected,
                    actual: &c.actual,
                    note: &c.note,
                })
                .collect(),
        };
        serde_json::to_string_pretty(&j).unwrap_or_else(|_| "{}".into())
    }

    pub fn to_markdown(&self) -> String {
        let mut s = String::new();
        s.push_str("# Same Hands end-to-end report\n\n");
        s.push_str(&format!(
            "**{} passed, {} failed, {} skipped** of {} checks.\n\n",
            self.passed(),
            self.failed(),
            self.skipped(),
            self.checks.len()
        ));
        s.push_str("| Suite | Check | Result | Note |\n|---|---|---|---|\n");
        for c in &self.checks {
            let result = match c.outcome {
                Outcome::Pass => "pass",
                Outcome::Fail => "FAIL",
                Outcome::Skip => "skip",
            };
            let note = if c.outcome == Outcome::Fail && c.note.is_empty() {
                format!("expected `{}`, got `{}`", c.expected, c.actual)
            } else {
                c.note.clone()
            };
            s.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                md_cell(&c.suite),
                md_cell(&c.name),
                result,
                md_cell(&note)
            ));
        }
        for c in self.checks.iter().filter(|c| c.outcome == Outcome::Fail) {
            s.push_str(&format!(
                "\n### FAIL {} / {}\n- expected: `{}`\n- actual:   `{}`\n",
                c.suite, c.name, c.expected, c.actual
            ));
        }
        s
    }
}

/// Escape the pipe and newline so a value never breaks the Markdown table.
fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Report {
        let mut r = Report::default();
        r.push(Check::pass("input", "cmd_c", "=RCtrl↓ =C↓ =C↑ =RCtrl↑", "=RCtrl↓ =C↓ =C↑ =RCtrl↑"));
        r.push(Check::compare("input", "cmd_left", "=RCtrl↓ +Home↓", "=RCtrl↓ +End↓"));
        r.push(Check::skip("input", "cmd_c_terminal", "no terminal in the sandbox"));
        r
    }

    #[test]
    fn counts_and_exit_code() {
        let r = sample();
        assert_eq!((r.passed(), r.failed(), r.skipped()), (1, 1, 1));
        assert_eq!(r.exit_code(), 1);
        let mut ok = Report::default();
        ok.push(Check::pass("windows", "cycle", "forward", "forward"));
        ok.push(Check::skip("windows", "x", "n/a"));
        assert_eq!(ok.exit_code(), 0, "skips do not fail the run");
    }

    #[test]
    fn json_has_the_contract_shape() {
        let json = sample().to_json();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["passed"], 1);
        assert_eq!(v["failed"], 1);
        assert_eq!(v["skipped"], 1);
        let checks = v["checks"].as_array().unwrap();
        assert_eq!(checks.len(), 3);
        let keys: Vec<&str> = checks[0].as_object().unwrap().keys().map(String::as_str).collect();
        for k in ["suite", "name", "status", "ok", "expected", "actual", "note"] {
            assert!(keys.contains(&k), "missing key {k}");
        }
        assert_eq!(checks[0]["ok"], true);
        assert_eq!(checks[1]["ok"], false);
        assert_eq!(checks[2]["ok"], false, "a skipped check is not ok");
        assert_eq!(checks[0]["status"], "pass");
        assert_eq!(checks[1]["status"], "fail");
        assert_eq!(checks[2]["status"], "skip", "a skip must stay a skip in the sandbox summary");
        // The unicode arrows survive JSON round-tripping.
        assert_eq!(checks[0]["expected"], "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
    }

    #[test]
    fn markdown_escapes_pipes() {
        let mut r = Report::default();
        r.push(Check::fail("safety", "weird|name", "a|b", "c", "has a | pipe"));
        let md = r.to_markdown();
        assert!(md.contains("weird\\|name"));
        assert!(md.contains("FAIL"));
    }
}
