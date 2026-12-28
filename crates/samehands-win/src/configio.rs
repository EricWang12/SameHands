//! Reading the user's files on Windows, where the engine is elevated: a file that is not simply the
//! user's own is refused (design §5.5). The rest is `samehands_host::configio`.

use crate::paths::ConfigRoot;
use crate::util::{OwnedHandle, wide};
use samehands_config::{AdvisoryFacts, HostFacts};
use samehands_host::configio::{self as shared, MAX_SIZE};
pub use samehands_host::configio::{ConfigFile, LastGood, Loaded, ReadError, files, fingerprint};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileAttributeTagInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
    OPEN_EXISTING,
};

const GENERIC_READ: u32 = 0x8000_0000;

fn reparse_tag(path: &Path, dir: bool) -> Result<Option<u32>, String> {
    let w = wide(&path.to_string_lossy());
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | if dir { FILE_FLAG_BACKUP_SEMANTICS } else { 0 };
    // SAFETY: valid path; the handle is closed by OwnedHandle.
    let h = OwnedHandle(unsafe {
        CreateFileW(
            w.as_ptr(),
            0x80, // FILE_READ_ATTRIBUTES
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            flags,
            std::ptr::null_mut(),
        )
    });
    if !h.is_valid() {
        return Err(format!("cannot open {}", path.display()));
    }
    // SAFETY: plain data out-structure.
    let mut info: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: valid handle and matching buffer size.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            h.0,
            FileAttributeTagInfo,
            &mut info as *mut _ as *mut _,
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(format!("cannot query {}", path.display()));
    }
    if info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 { Ok(Some(info.ReparseTag)) } else { Ok(None) }
}

fn is_name_surrogate(tag: u32) -> bool {
    tag & 0x2000_0000 != 0
}

/// Hardened read (design §5.5): refuse symlinks/junctions, several hard links, files over 1 MiB;
/// accept cloud-file placeholders (OneDrive), which a normal read hydrates.
pub fn read_hardened(path: &Path) -> Result<String, ReadError> {
    match path.try_exists() {
        Ok(true) => {}
        Ok(false) => return Err(ReadError::Missing),
        Err(e) => return Err(ReadError::Io(e.to_string())),
    }
    if let Some(dir) = path.parent()
        && let Ok(Some(tag)) = reparse_tag(dir, true)
        && is_name_surrogate(tag)
    {
        return Err(ReadError::Refused(format!(
            "{} is a junction or symbolic link; point config_root (or SAMEHANDS_CONFIG_DIR) at the real folder",
            dir.display()
        )));
    }
    match reparse_tag(path, false) {
        Ok(Some(tag)) if is_name_surrogate(tag) => {
            return Err(ReadError::Refused(
                "the file is a symbolic link; point config_root at the real folder instead".into(),
            ));
        }
        Ok(_) => {}
        Err(e) => return Err(ReadError::Io(e)),
    }
    let w = wide(&path.to_string_lossy());
    // SAFETY: valid path; closed by OwnedHandle.
    let h = OwnedHandle(unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    });
    if !h.is_valid() {
        return Err(ReadError::Io(format!(
            "cannot open {} (error {})",
            path.display(),
            crate::util::last_error()
        )));
    }
    // SAFETY: plain data out-structure.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: valid handle and buffer.
    if unsafe { GetFileInformationByHandle(h.0, &mut info) } != 0 {
        if info.nNumberOfLinks > 1 {
            return Err(ReadError::Refused("the file has several hard links".into()));
        }
        let size = ((info.nFileSizeHigh as u64) << 32) | info.nFileSizeLow as u64;
        if size > MAX_SIZE {
            return Err(ReadError::Refused("the file is larger than 1 MiB".into()));
        }
    }
    drop(h);
    shared::read_text(path)
}

/// The starter `samehands.toml`, if there is no file yet: its path and whether it was written.
pub fn ensure_starter(root: &ConfigRoot) -> Result<(PathBuf, bool), String> {
    shared::ensure_starter(root, samehands_config::builtin::STARTER)
}

/// Read, compile, substitute last-good for rejected files, recompile.
pub fn load_and_compile(
    root: &ConfigRoot,
    facts: &HostFacts,
    advisory: &AdvisoryFacts,
    generation: u32,
    explain: bool,
    last_good: Option<&mut LastGood>,
) -> Loaded {
    shared::load_and_compile(root, read_hardened, facts, advisory, generation, explain, last_good)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a file that is not there is missing. Without the last good settings the engine would quietly work
    /// with the built-in ones.
    #[test]
    fn a_file_that_cannot_be_asked_for_is_not_missing() {
        let dir = std::env::temp_dir();
        assert!(matches!(read_hardened(&dir.join("samehands-nothing-here.toml")), Err(ReadError::Missing)));
        assert!(matches!(read_hardened(&dir.join("no|name.toml")), Err(ReadError::Io(_))));
    }
}
