//! Minimal registry access.

use crate::util::{from_wide, wide};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, REG_BINARY, RRF_NOEXPAND,
    RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegDeleteKeyValueW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW,
};

#[derive(Clone, Copy, Debug)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

fn hkey(h: Hive) -> HKEY {
    match h {
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
        Hive::CurrentUser => HKEY_CURRENT_USER,
    }
}

fn get_raw(h: Hive, subkey: &str, value: &str, flags: u32) -> Result<Option<Vec<u8>>, String> {
    let sk = wide(subkey);
    let vn = wide(value);
    let mut size: u32 = 0;
    // SAFETY: valid null-terminated strings; null data pointer queries the size.
    let rc = unsafe {
        RegGetValueW(
            hkey(h),
            sk.as_ptr(),
            vn.as_ptr(),
            flags,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc != ERROR_SUCCESS {
        return Err(format!("reading {subkey}\\{value} failed (error {rc})"));
    }
    let mut buf = vec![0u8; size as usize];
    // SAFETY: buffer has `size` bytes.
    let rc = unsafe {
        RegGetValueW(
            hkey(h),
            sk.as_ptr(),
            vn.as_ptr(),
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut size,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc != ERROR_SUCCESS {
        return Err(format!("reading {subkey}\\{value} failed (error {rc})"));
    }
    buf.truncate(size as usize);
    Ok(Some(buf))
}

pub fn get_binary(h: Hive, subkey: &str, value: &str) -> Result<Option<Vec<u8>>, String> {
    get_raw(h, subkey, value, RRF_RT_REG_BINARY)
}

pub fn get_dword(h: Hive, subkey: &str, value: &str) -> Option<u32> {
    let b = get_raw(h, subkey, value, RRF_RT_REG_DWORD).ok()??;
    (b.len() >= 4).then(|| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn get_string(h: Hive, subkey: &str, value: &str) -> Option<String> {
    get_raw(h, subkey, value, RRF_RT_REG_SZ).ok()?.map(|b| text(&b))
}

/// A text as it stands in the registry, with the names of variables still in it.
pub fn get_unexpanded(h: Hive, subkey: &str, value: &str) -> Option<String> {
    let kinds = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    get_raw(h, subkey, value, kinds).ok()?.map(|b| text(&b))
}

fn text(b: &[u8]) -> String {
    let u: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    from_wide(&u)
}

/// The names of the keys directly below `subkey`.
pub fn subkeys(h: Hive, subkey: &str) -> Vec<String> {
    let sk = wide(subkey);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: a null-terminated string and a valid out pointer.
    if unsafe { RegOpenKeyExW(hkey(h), sk.as_ptr(), 0, KEY_ENUMERATE_SUB_KEYS, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    // Longer than any name of a key.
    let mut name = [0u16; 256];
    for i in 0.. {
        let mut len = name.len() as u32;
        // SAFETY: an open key, a buffer with its length in characters; the rest may be null.
        let rc = unsafe {
            RegEnumKeyExW(
                key,
                i,
                name.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if rc != ERROR_SUCCESS {
            break;
        }
        out.push(from_wide(&name[..len as usize]));
    }
    // SAFETY: opened above and closed once.
    unsafe { RegCloseKey(key) };
    out
}

pub fn set_binary(h: Hive, subkey: &str, value: &str, data: &[u8]) -> Result<(), String> {
    let sk = wide(subkey);
    let vn = wide(value);
    // SAFETY: valid strings and a data buffer of the given length.
    let rc = unsafe {
        RegSetKeyValueW(
            hkey(h),
            sk.as_ptr(),
            vn.as_ptr(),
            REG_BINARY,
            data.as_ptr() as *const _,
            data.len() as u32,
        )
    };
    if rc == ERROR_SUCCESS { Ok(()) } else { Err(format!("writing {subkey}\\{value} failed (error {rc})")) }
}

pub fn set_string(h: Hive, subkey: &str, value: &str, data: &str) -> Result<(), String> {
    let sk = wide(subkey);
    let vn = wide(value);
    let d = wide(data);
    // SAFETY: valid strings; REG_SZ data includes the terminating null.
    let rc = unsafe {
        RegSetKeyValueW(
            hkey(h),
            sk.as_ptr(),
            vn.as_ptr(),
            windows_sys::Win32::System::Registry::REG_SZ,
            d.as_ptr() as *const _,
            (d.len() * 2) as u32,
        )
    };
    if rc == ERROR_SUCCESS { Ok(()) } else { Err(format!("writing {subkey}\\{value} failed (error {rc})")) }
}

pub fn delete_value(h: Hive, subkey: &str, value: &str) -> Result<(), String> {
    let sk = wide(subkey);
    let vn = wide(value);
    // SAFETY: valid strings.
    let rc = unsafe { RegDeleteKeyValueW(hkey(h), sk.as_ptr(), vn.as_ptr()) };
    if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("deleting {subkey}\\{value} failed (error {rc})"))
    }
}
