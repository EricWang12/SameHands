//! Keyboard detection for `samehands setup` (a hint only: the Scancode Map applies to every
//! keyboard). Apple: USB vendor 05AC, Bluetooth Classic vendor 004C.

use crate::util::from_wide;
use windows_sys::Win32::UI::Input::{
    GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RIDI_DEVICENAME, RIM_TYPEKEYBOARD,
};

#[derive(Clone, Debug)]
pub struct KeyboardDevice {
    pub name: String,
    pub apple: bool,
    pub transport: &'static str,
}

pub fn keyboards() -> Vec<KeyboardDevice> {
    let mut count = 0u32;
    let sz = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    // SAFETY: null buffer queries the count.
    unsafe { GetRawInputDeviceList(std::ptr::null_mut(), &mut count, sz) };
    if count == 0 {
        return Vec::new();
    }
    // SAFETY: plain data.
    let mut list: Vec<RAWINPUTDEVICELIST> = vec![unsafe { std::mem::zeroed() }; count as usize];
    // SAFETY: buffer of `count` entries.
    let n = unsafe { GetRawInputDeviceList(list.as_mut_ptr(), &mut count, sz) };
    if n == u32::MAX {
        return Vec::new();
    }
    list.truncate(n as usize);
    let mut out = Vec::new();
    for d in list.iter().filter(|d| d.dwType == RIM_TYPEKEYBOARD) {
        let mut len = 0u32;
        // SAFETY: size query.
        unsafe { GetRawInputDeviceInfoW(d.hDevice, RIDI_DEVICENAME, std::ptr::null_mut(), &mut len) };
        let mut buf = vec![0u16; len as usize + 1];
        // SAFETY: buffer of `len` characters.
        let r = unsafe {
            GetRawInputDeviceInfoW(d.hDevice, RIDI_DEVICENAME, buf.as_mut_ptr() as *mut _, &mut len)
        };
        if r == u32::MAX {
            continue;
        }
        let name = from_wide(&buf);
        let up = name.to_ascii_uppercase();
        let usb_apple = up.contains("VID_05AC");
        let bt_apple = up.contains("VID&0001004C") || up.contains("VID&0002004C");
        let transport = if usb_apple {
            "USB"
        } else if bt_apple || up.contains("{00001124-") || up.contains("BTH") {
            "Bluetooth"
        } else {
            "other"
        };
        out.push(KeyboardDevice { name, apple: usb_apple || bt_apple, transport });
    }
    out
}
