//! The apps that are open now, by the name their maker gave them: for picking "only in this app".

use crate::registry::{self, Hive};
use crate::util::{from_wide, wide};
use crate::winops::open_programs;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OpenApp {
    /// "Notion".
    pub name: String,
    /// "notion.exe".
    pub exe: String,
}

/// Apps with a window, by name, each program file once.
pub fn open_apps() -> Vec<OpenApp> {
    let mut out: Vec<OpenApp> = Vec::new();
    for path in open_programs() {
        let exe = path.rsplit('\\').next().unwrap_or(&path).to_string();
        if !out.iter().any(|a| a.exe == exe) {
            out.push(OpenApp { name: name_of(&path), exe });
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// The program files of the web browsers on this PC, as they have registered with Windows.
pub(crate) fn browsers() -> Vec<String> {
    const LIST: &str = r"SOFTWARE\Clients\StartMenuInternet";
    let commands = |h| {
        let names = registry::subkeys(h, LIST).into_iter();
        names.filter_map(move |n| registry::get_string(h, &format!(r"{LIST}\{n}\shell\open\command"), ""))
    };
    let both = [Hive::LocalMachine, Hive::CurrentUser].into_iter().flat_map(commands);
    both.filter_map(|c| program_in(&c)).collect()
}

/// `"C:\…\Vivaldi.exe" -x` -> "vivaldi.exe".
fn program_in(command: &str) -> Option<String> {
    let command = command.to_lowercase();
    let path = &command[..command.find(".exe")? + 4];
    path.rsplit(['\\', '/', '"']).next().map(String::from)
}

/// The name of a program file, given its full path.
pub(crate) fn name_of(path: &str) -> String {
    file_description(path).unwrap_or_else(|| from_exe(path.rsplit('\\').next().unwrap_or(path)))
}

/// "notion.exe" -> "Notion".
fn from_exe(exe: &str) -> String {
    let stem = exe.strip_suffix(".exe").unwrap_or(exe);
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The file's "File description", which Task Manager shows as its name.
fn file_description(path: &str) -> Option<String> {
    let file = wide(path);
    // SAFETY: null-terminated path; the second argument is unused and may be null.
    let size = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: the buffer has the size Windows asked for.
    if unsafe { GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let languages: &[u8] = query(&data, r"\VarFileInfo\Translation")?;
    languages.as_chunks::<4>().0.iter().find_map(|l| {
        let (lang, page) = (u16::from_le_bytes([l[0], l[1]]), u16::from_le_bytes([l[2], l[3]]));
        let text = query(&data, &format!(r"\StringFileInfo\{lang:04x}{page:04x}\FileDescription"))?;
        let units: Vec<u16> = text.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let name = from_wide(&units).trim().to_string();
        (!name.is_empty()).then_some(name)
    })
}

/// The bytes of one value in a version block. Strings are measured in characters, the rest in bytes.
fn query<'a>(data: &'a [u8], path: &str) -> Option<&'a [u8]> {
    let p = wide(path);
    let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
    // SAFETY: a block filled by GetFileVersionInfoW; on success `at` points into it.
    if unsafe { VerQueryValueW(data.as_ptr().cast(), p.as_ptr(), &mut at, &mut len) } == 0 {
        return None;
    }
    let start = (at as usize).checked_sub(data.as_ptr() as usize)?;
    let bytes = if path.starts_with(r"\String") { len as usize * 2 } else { len as usize };
    data.get(start..start.checked_add(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_has_the_name_its_maker_gave_it() {
        let system = std::env::var("SystemRoot").unwrap();
        // The text follows the display language, so only its presence is checked.
        assert!(file_description(&format!(r"{system}\System32\cmd.exe")).is_some_and(|n| n.len() > 3));
        assert_eq!(file_description(r"C:\no\such\file.exe"), None);
        assert_eq!(from_exe("notion.exe"), "Notion");
        assert_eq!(from_exe("微信.exe"), "微信");
    }

    #[test]
    fn windows_knows_the_browsers() {
        let all = browsers();
        // Part of every Windows since 2020.
        assert!(all.iter().any(|b| b == "msedge.exe"), "{all:?}");
        assert!(
            all.iter().all(|b| b.ends_with(".exe") && *b == b.to_lowercase() && !b.contains('\\')),
            "{all:?}"
        );
    }

    #[test]
    fn the_program_in_a_command() {
        for (command, exe) in [
            (r#""C:\Program Files\Vivaldi\Application\Vivaldi.exe""#, Some("vivaldi.exe")),
            (r"C:\Program Files\Internet Explorer\iexplore.exe", Some("iexplore.exe")),
            (r#""C:\Program Files\Zen Browser\zen.exe" -osint -url "%1""#, Some("zen.exe")),
            ("", None),
        ] {
            assert_eq!(program_in(command).as_deref(), exe, "{command}");
        }
    }

    #[test]
    fn open_apps_are_named_once_and_never_the_shell() {
        let apps = open_apps();
        for (i, a) in apps.iter().enumerate() {
            assert!(!a.name.is_empty() && a.exe != "explorer.exe", "{a:?}");
            assert!(!a.exe.contains('\\') && !apps[..i].iter().any(|b| b.exe == a.exe), "{a:?}");
        }
    }
}
