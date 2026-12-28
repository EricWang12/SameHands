//! `%ProgramData%\samehands`: programs with administrator rights read and write it, but Windows lets
//! every user add files below `%ProgramData%`. A planted journal would become the keyboard map, and
//! a planted link would send our writes elsewhere, so only administrators may change this folder.

use crate::util::{OwnedHandle, last_error, wide};
use std::path::Path;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileAttributeTagInfo, GetFileInformationByHandleEx, OPEN_EXISTING, READ_CONTROL,
    WRITE_DAC,
};

/// Full control for SYSTEM and Administrators, reading for everyone else; nothing inherited from above.
const RIGHTS: &str = "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// The same, but only one account may read: copies of the settings and logs are nobody else's business.
fn rights_of_one(sid: &str) -> String {
    format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;{sid})")
}

/// A security descriptor made from text.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn new(sddl: &str) -> Result<Descriptor, String> {
        let text = wide(sddl);
        let mut d: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: null-terminated text and a valid out pointer; Drop frees the result.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut d,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 { Err(format!("Windows error {}", last_error())) } else { Ok(Descriptor(d)) }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the conversion above and freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// Create the folder with these rights, or give them to the one an administrator made earlier. A folder
/// (or link) that somebody else put there is moved out of the way first. For elevated callers.
pub fn protect() -> Result<(), String> {
    let dir = crate::paths::shared_dir();
    protect_at(&dir, &format!("O:BAG:BA{RIGHTS}"))
        .map_err(|e| format!("cannot protect {}: {e}", dir.display()))
}

/// The part of this account, below the folder that `protect` made. For elevated callers.
pub fn protect_own_part() -> Result<(), String> {
    let dir = crate::paths::state_dir();
    let sid = crate::util::user_sid().ok_or("cannot tell which account this is")?;
    protect_at(&dir, &format!("O:BAG:BA{}", rights_of_one(&sid)))
        .map_err(|e| format!("cannot protect {}: {e}", dir.display()))
}

fn protect_at(dir: &Path, sddl: &str) -> Result<(), String> {
    let descriptor = Descriptor::new(sddl)?;
    if create(dir, &descriptor)? {
        return Ok(());
    }
    if made_by_an_administrator(dir)? {
        return restrict(dir, &descriptor);
    }
    let aside = dir.with_extension(format!("not-ours-{}", crate::util::unix_now()));
    std::fs::rename(dir, &aside).map_err(|e| e.to_string())?;
    if create(dir, &descriptor)? { Ok(()) } else { Err("another program keeps creating it".into()) }
}

/// False when something with that name exists.
fn create(dir: &Path, descriptor: &Descriptor) -> Result<bool, String> {
    let name = wide(&dir.to_string_lossy());
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // SAFETY: a null-terminated path and a descriptor that outlives the call.
    if unsafe { CreateDirectoryW(name.as_ptr(), &attributes) } != 0 {
        return Ok(true);
    }
    match last_error() {
        ERROR_ALREADY_EXISTS => Ok(false),
        e => Err(format!("Windows error {e}")),
    }
}

/// The entry itself, never what a link points to.
fn open(dir: &Path, access: u32) -> Result<OwnedHandle, String> {
    let name = wide(&dir.to_string_lossy());
    // SAFETY: a null-terminated path; OwnedHandle closes the handle.
    let h = OwnedHandle(unsafe {
        CreateFileW(
            name.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    });
    if h.is_valid() { Ok(h) } else { Err(format!("Windows error {}", last_error())) }
}

fn made_by_an_administrator(dir: &Path) -> Result<bool, String> {
    let h = open(dir, READ_CONTROL)?;
    let mut tag = FILE_ATTRIBUTE_TAG_INFO { FileAttributes: 0, ReparseTag: 0 };
    // SAFETY: a valid handle; buffer and size match the information class.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            h.0,
            FileAttributeTagInfo,
            &mut tag as *mut _ as *mut _,
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(format!("Windows error {}", last_error()));
    }
    if tag.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Ok(false);
    }
    let mut owner: PSID = std::ptr::null_mut();
    let mut d: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: a valid handle and out pointers; the descriptor (which holds the owner) is freed by Drop.
    let e = unsafe {
        GetSecurityInfo(
            h.0,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut d,
        )
    };
    if e != 0 {
        return Err(format!("Windows error {e}"));
    }
    let _d = Descriptor(d);
    // SAFETY: the owner points into the descriptor, which is still alive.
    Ok(unsafe {
        IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0
            || IsWellKnownSid(owner, WinLocalSystemSid) != 0
    })
}

fn restrict(dir: &Path, descriptor: &Descriptor) -> Result<(), String> {
    let h = open(dir, READ_CONTROL | WRITE_DAC)?;
    let (mut present, mut acl, mut defaulted) = (0, std::ptr::null_mut(), 0);
    // SAFETY: a valid descriptor and out pointers; the list points into the descriptor.
    let ok = unsafe { GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut acl, &mut defaulted) };
    if ok == 0 || present == 0 {
        return Err("no access list".into());
    }
    // SAFETY: a valid handle with WRITE_DAC; the list outlives the call.
    let e = unsafe {
        SetSecurityInfo(
            h.0,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl,
            std::ptr::null_mut(),
        )
    };
    if e == 0 { Ok(()) } else { Err(format!("Windows error {e}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(std::path::PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let t = std::env::temp_dir().join(format!("samehands-shared-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&t).unwrap();
            Temp(t)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            // The tests close folders to us, too. We own them, so we can open them again.
            let us = format!("*{}:(OI)(CI)F", crate::util::user_sid().unwrap());
            let mut open = std::process::Command::new(crate::paths::system32().join("icacls.exe"));
            let _ = open.arg(&self.0).args(["/grant", &us, "/T", "/C", "/Q"]).output();
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_administrators_can_add_files() {
        if crate::util::is_elevated() {
            return; // an administrator may
        }
        let t = Temp::new("new");
        let dir = t.0.join("samehands");
        protect_at(&dir, RIGHTS).unwrap();
        assert!(std::fs::write(dir.join("journal.json"), "{}").is_err());
        assert!(std::fs::read_dir(&dir).is_ok(), "the settings app reads it without extra rights");
    }

    #[test]
    fn the_part_of_one_account_is_closed_to_the_others() {
        let t = Temp::new("own");
        let dir = t.0.join("someone");
        // A SID of nobody here: then we are one of the others.
        protect_at(&dir, &rights_of_one("S-1-5-21-1-2-3-1001")).unwrap();
        assert!(std::fs::read_dir(&dir).is_err() || crate::util::is_elevated());
        let ours = t.0.join("ours");
        protect_at(&ours, &rights_of_one(&crate::util::user_sid().unwrap())).unwrap();
        assert!(std::fs::read_dir(&ours).is_ok());
    }

    #[test]
    fn closing_a_folder_closes_what_was_in_it() {
        let t = Temp::new("inside");
        let (dir, log) = (t.0.join("someone"), t.0.join("someone").join("log.txt"));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(&log, "x").unwrap();
        restrict(&dir, &Descriptor::new(&rights_of_one("S-1-5-21-1-2-3-1001")).unwrap()).unwrap();
        assert!(std::fs::read(&log).is_err() || crate::util::is_elevated());
    }

    /// A folder that a user made before the installation keeps nothing of its content.
    #[test]
    fn a_folder_somebody_else_made_is_moved_aside() {
        if crate::util::is_elevated() {
            return; // its owner would be the administrators
        }
        let t = Temp::new("planted");
        let dir = t.0.join("samehands");
        std::fs::create_dir_all(dir.join("machine")).unwrap();
        std::fs::write(dir.join("machine").join("journal.json"), "planted").unwrap();
        assert!(!made_by_an_administrator(&dir).unwrap());
        protect_at(&dir, RIGHTS).unwrap();
        assert!(!dir.join("machine").exists());
        let names: Vec<String> =
            t.0.read_dir().unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.iter().any(|n| n.starts_with("samehands.not-ours-")), "{names:?}");
    }

    #[test]
    fn windows_own_folder_belongs_to_an_administrator_or_is_refused() {
        // Program Files belongs to TrustedInstaller: not ours either.
        assert!(!made_by_an_administrator(&crate::paths::program_files()).unwrap());
        assert!(made_by_an_administrator(&crate::paths::program_data()).is_ok());
    }

    #[test]
    fn an_existing_folder_gets_the_rights() {
        if crate::util::is_elevated() {
            return;
        }
        let t = Temp::new("old");
        let dir = t.0.join("samehands");
        std::fs::create_dir_all(dir.join("machine")).unwrap();
        restrict(&dir, &Descriptor::new(RIGHTS).unwrap()).unwrap();
        assert!(std::fs::write(dir.join("journal.json"), "{}").is_err());
        assert!(std::fs::write(dir.join("machine").join("journal.json"), "{}").is_err(), "and what is in it");
        // Everybody again, or the test could not clean up.
        restrict(&dir, &Descriptor::new("D:(A;OICI;FA;;;WD)").unwrap()).unwrap();
    }
}
