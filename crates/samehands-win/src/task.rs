//! The logon task (design §5.3): logon trigger for this user, HighestAvailable, Priority 4,
//! no time limit, IgnoreNew, restart on failure. Registered with `schtasks /XML`.

use std::path::Path;
use std::process::Command;

pub const TASK_NAME: &str = r"\samehands\samehandsd";

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn task_xml(user_sid: &str, exe: &Path) -> String {
    let exe_s = xml_escape(&exe.display().to_string());
    let dir = xml_escape(&exe.parent().map(|p| p.display().to_string()).unwrap_or_default());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Same Hands</Author>
    <Description>Same Hands: your keyboard and your shortcuts on Windows</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user_sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user_sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe_s}"</Command>
      <Arguments>--autostart</Arguments>
      <WorkingDirectory>{dir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn schtasks(args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    // The settings app has no console: without this flag each call would flash one up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = Command::new(crate::paths::system32().join("schtasks.exe"))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("running schtasks: {e}"))?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(text) } else { Err(text.trim().to_string()) }
}

/// Register (or replace) the task. Needs elevation.
pub fn register(exe: &Path) -> Result<(), String> {
    let sid = crate::util::user_sid().ok_or("cannot determine the user's SID")?;
    let xml = task_xml(&sid, exe);
    // Next to the program in Program Files: in the user's Temp folder any program could swap it
    // before schtasks, which runs as administrator, reads it.
    let path = exe.with_file_name("samehandsd-task.xml");
    // schtasks reads UTF-16 LE with a BOM reliably.
    let mut bytes = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let r = schtasks(&["/Create", "/TN", TASK_NAME, "/XML", &path.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(&path);
    r.map(|_| ())
}

pub fn unregister() -> Result<(), String> {
    match schtasks(&["/Delete", "/TN", TASK_NAME, "/F"]) {
        Ok(_) => Ok(()),
        // There was none. (Its message is in the language of Windows.)
        Err(_) if query().is_none() => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn run() -> Result<(), String> {
    schtasks(&["/Run", "/TN", TASK_NAME]).map(|_| ())
}

pub fn end() {
    let _ = schtasks(&["/End", "/TN", TASK_NAME]);
}

/// Task status line, or None if not registered.
pub fn query() -> Option<String> {
    let out = schtasks(&["/Query", "/TN", TASK_NAME, "/FO", "LIST"]).ok()?;
    let status = out.lines().find(|l| l.trim_start().starts_with("Status:")).map(|l| l.trim().to_string());
    Some(status.unwrap_or_else(|| "registered".into()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn xml_has_the_design_settings() {
        let x =
            super::task_xml("S-1-5-21-1", std::path::Path::new(r"C:\Program Files\samehands\samehandsd.exe"));
        for needle in [
            "<RunLevel>HighestAvailable</RunLevel>",
            "<Priority>4</Priority>",
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
            "<UserId>S-1-5-21-1</UserId>",
            "--autostart",
        ] {
            assert!(x.contains(needle), "{needle}");
        }
    }
}
