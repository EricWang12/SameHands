//! Elevation for admin commands (`turn-on`, `scancode-map apply`, `install`, …): the CLI re-runs
//! itself with "runas" and the settings app runs the CLI next to it; the child writes its output to a
//! temp file, which the parent shows.

use crate::util::{OwnedHandle, wide};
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

/// Run Same Hands' CLI at `exe` elevated with `args` plus `--elevated-output <file>`, and wait.
pub fn run_elevated_exe(exe: &std::path::Path, args: &[String]) -> Result<(i32, String), String> {
    let out = std::env::temp_dir().join(format!("samehands-elevated-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let mut params: Vec<String> = args.iter().map(|a| quote(a)).collect();
    params.push("--elevated-output".into());
    params.push(quote(&out.to_string_lossy()));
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
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    Ok((code as i32, text))
}

#[cfg(test)]
mod tests {
    use super::quote;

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
