//! Elevation for admin commands (`turn-on`, `scancode-map apply`, `install`, …): the CLI re-runs
//! itself with "runas" and the settings app runs the CLI next to it. What the child has to say goes into
//! a file that only administrators can write, and the parent shows it. Never into a file that the parent
//! names: other programs of the user could turn that name into any file on the computer.

use crate::util::{OwnedHandle, now_ms, user_sid, wide};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// One argument as Windows programs read it back: backslashes count double before a quote, also
/// before the closing one (`"D:\my cfg\"` would swallow everything after it).
pub(crate) fn quote(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_string();
    }
    let (mut out, mut slashes) = (String::from("\""), 0);
    for c in a.chars() {
        if c == '"' {
            out.push_str(&"\\".repeat(slashes + 1));
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

/// Run this executable elevated with `args`; returns (exit code, output).
pub fn run_elevated(args: &[String]) -> Result<(i32, String), String> {
    run_elevated_exe(&std::env::current_exe().map_err(|e| e.to_string())?, args)
}

/// The elevated child failed and could not leave its answer either.
pub const NO_ANSWER: i32 = 97;

fn answer_path() -> PathBuf {
    crate::paths::shared_dir().join("last-command.txt")
}

/// The elevated child: leave `text` for the process that asked with this `id`.
pub fn answer(id: &str, text: &str) -> Result<(), String> {
    crate::shared_folder::protect()?;
    write_answer(&answer_path(), id, text).map_err(|e| e.to_string())
}

/// The first line says whose answer it is: there is one file, and the last one may still be there.
fn write_answer(path: &Path, id: &str, text: &str) -> std::io::Result<()> {
    // A new file, never through a link that was there before.
    let _ = std::fs::remove_file(path);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(format!("{id}\n{text}").as_bytes())
}

fn read_answer(path: &Path, id: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.split_once('\n')
        .filter(|(whose, _)| *whose == id)
        .map(|(_, said)| said.to_string())
        .unwrap_or_default()
}

/// Run Same Hands' CLI at `exe` elevated with `args`, and wait. It also learns which account asks: with a
/// standard account it is an administrator who types a password, and the child runs as that administrator.
pub fn run_elevated_exe(exe: &Path, args: &[String]) -> Result<(i32, String), String> {
    let id = format!("{}-{}", std::process::id(), now_ms());
    let mut params: Vec<String> = args.iter().map(|a| quote(a)).collect();
    params.extend(["--elevated-answer".into(), id.clone()]);
    if let Some(sid) = user_sid() {
        params.extend(["--elevated-for".into(), sid]);
    }
    let params = params.join(" ");
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let p = wide(&params);
    // SAFETY: plain data.
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = p.as_ptr();
    sei.nShow = SW_HIDE;
    // SAFETY: valid structure; the strings outlive the call.
    if unsafe { ShellExecuteExW(&mut sei) } == 0 {
        return Err("elevation was cancelled or failed".into());
    }
    let h = OwnedHandle(sei.hProcess);
    if !h.is_valid() {
        return Err("no process handle for the elevated child".into());
    }
    // SAFETY: valid process handle.
    unsafe { WaitForSingleObject(h.0, INFINITE) };
    let mut code = 1u32;
    // SAFETY: valid process handle.
    unsafe { GetExitCodeProcess(h.0, &mut code) };
    let path = answer_path();
    let said = match code as i32 {
        NO_ANSWER => format!(
            "Same Hands cannot use the folder {}. Another program may have a file in it open.\n",
            crate::paths::shared_dir().display()
        ),
        _ => read_answer(&path, &id),
    };
    Ok((code as i32, said))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_only_for_the_process_that_asked() {
        let path = std::env::temp_dir().join(format!("samehands-answer-{}.txt", std::process::id()));
        write_answer(&path, "1-5", "copied\nstarted\n").unwrap();
        assert_eq!(read_answer(&path, "1-5"), "copied\nstarted\n");
        assert_eq!(read_answer(&path, "2-9"), "");
        write_answer(&path, "2-9", "").unwrap();
        assert_eq!((read_answer(&path, "1-5"), read_answer(&path, "2-9")), (String::new(), String::new()));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read_answer(&path, "2-9"), "");
    }

    #[test]
    fn arguments_arrive_as_they_were_sent() {
        for (sent, line) in [
            ("turn-on", "turn-on"),
            (r"D:\cfg\", r"D:\cfg\"),
            (r"D:\my cfg", r#""D:\my cfg""#),
            (r"D:\my cfg\", r#""D:\my cfg\\""#),
            (r#"a "b" c"#, r#""a \"b\" c""#),
            (r#"a\"b c"#, r#""a\\\"b c""#),
            ("", r#""""#),
        ] {
            assert_eq!(quote(sent), line, "{sent}");
        }
    }
}
