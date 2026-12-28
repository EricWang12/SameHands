//! Tray icon (design §7.1): the app's picture, which shows the state; Shell_NotifyIconW, balloons
//! (NIF_INFO), a popup menu.

use crate::util::{copy_wide, wide};
use samehands_host::icon::{Badge, IconState, TRAY_SIZE, draw};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
    GetDC, ReleaseDC,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, HICON,
    ICONINFO, MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, TPM_BOTTOMALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_CONTEXTMENU, WM_NULL,
};

pub const TRAY_ID: u32 = 1;

pub fn make_icon(state: IconState, badge: Badge) -> HICON {
    let size = TRAY_SIZE;
    let pixels = draw(state, badge, TRAY_SIZE);
    // SAFETY: header for a top-down 32-bpp DIB.
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size as i32,
        biHeight: -(size as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: screen DC for the DIB; released below.
    let hdc = unsafe { GetDC(std::ptr::null_mut()) };
    // SAFETY: valid header and out pointer.
    let color = unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0) };
    // SAFETY: releasing the DC we got.
    unsafe { ReleaseDC(std::ptr::null_mut(), hdc) };
    if color.is_null() || bits.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the DIB has size*size*4 bytes.
    unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len()) };
    let mask_bits = vec![0u8; size * size / 8];
    // SAFETY: monochrome mask of the same size (all opaque; alpha comes from the color bitmap).
    let mask = unsafe { CreateBitmap(size as i32, size as i32, 1, 1, mask_bits.as_ptr() as *const _) };
    let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    // SAFETY: valid ICONINFO; the bitmaps are copied, then deleted.
    let icon = unsafe { CreateIconIndirect(&ii) };
    // SAFETY: deleting our GDI objects.
    unsafe {
        DeleteObject(color);
        DeleteObject(mask);
    }
    icon
}

pub struct Tray {
    hwnd: HWND,
    callback_msg: u32,
    icon: HICON,
    pub added: bool,
    tooltip: String,
}

impl Tray {
    pub fn new(hwnd: HWND, callback_msg: u32) -> Tray {
        Tray { hwnd, callback_msg, icon: std::ptr::null_mut(), added: false, tooltip: String::new() }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: plain data; zero is valid for every field.
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.hwnd;
        d.uID = TRAY_ID;
        d
    }

    pub fn show(&mut self, state: IconState, badge: Badge, tooltip: &str) {
        let new_icon = make_icon(state, badge);
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = self.callback_msg;
        d.hIcon = new_icon;
        let tip: String = tooltip.chars().take(127).collect();
        copy_wide(&mut d.szTip, &tip);
        self.tooltip = tip;
        // SAFETY: valid NOTIFYICONDATAW for our window.
        let ok = unsafe {
            if self.added {
                Shell_NotifyIconW(NIM_MODIFY, &d)
            } else {
                let ok = Shell_NotifyIconW(NIM_ADD, &d);
                if ok != 0 {
                    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, &d);
                }
                ok
            }
        };
        if ok != 0 {
            self.added = true;
        }
        if !self.icon.is_null() {
            // SAFETY: destroying the previous icon we created.
            unsafe { DestroyIcon(self.icon) };
        }
        self.icon = new_icon;
    }

    /// Re-add after Explorer restarts (TaskbarCreated).
    pub fn readd(&mut self, state: IconState, badge: Badge) {
        self.added = false;
        let tip = self.tooltip.clone();
        self.show(state, badge, &tip);
    }

    pub fn balloon(&self, title: &str, text: &str, warning: bool) {
        if !self.added {
            return;
        }
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        copy_wide(&mut d.szInfoTitle, title);
        copy_wide(&mut d.szInfo, text);
        d.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        // SAFETY: valid NOTIFYICONDATAW.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }

    pub fn remove(&mut self) {
        if self.added {
            let d = self.data();
            // SAFETY: valid NOTIFYICONDATAW.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
            self.added = false;
        }
        if !self.icon.is_null() {
            // SAFETY: our icon.
            unsafe { DestroyIcon(self.icon) };
            self.icon = std::ptr::null_mut();
        }
    }
}

/// What a mouse or keyboard event on the icon asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Click {
    Open,
    Menu,
}

/// The event is the low word of the callback's `lparam` (`NOTIFYICON_VERSION_4`).
pub fn click(event: u32) -> Option<Click> {
    const ENTER: u32 = NIN_SELECT | NINF_KEY;
    match event {
        NIN_SELECT | ENTER => Some(Click::Open),
        WM_CONTEXTMENU => Some(Click::Menu),
        _ => None,
    }
}

pub enum MenuItem {
    Text(u32, String, bool),
    Separator,
}

/// Show a popup menu at the cursor; returns the chosen id (0 = none).
pub(crate) fn popup(hwnd: HWND, items: &[MenuItem]) -> u32 {
    // SAFETY: menu created and destroyed here; strings outlive the AppendMenuW calls.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let mut keep = Vec::new();
        for it in items {
            match it {
                MenuItem::Text(id, text, enabled) => {
                    let w = wide(text);
                    let flags = MF_STRING | if *enabled { 0 } else { MF_GRAYED };
                    AppendMenuW(menu, flags, *id as usize, w.as_ptr());
                    keep.push(w);
                }
                MenuItem::Separator => {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                }
            }
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        cmd as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP,
    };

    /// One click sends the button's own message and then what it means; only the meaning counts,
    /// or every click would act twice.
    #[test]
    fn a_left_click_opens_the_window_and_a_right_click_the_menu() {
        let clicks = |events: &[u32]| events.iter().filter_map(|e| click(*e)).collect::<Vec<_>>();
        assert_eq!(clicks(&[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT]), [Click::Open]);
        assert_eq!(clicks(&[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]), [Click::Menu]);
        assert_eq!(clicks(&[NIN_SELECT | NINF_KEY]), [Click::Open], "Enter");
        assert_eq!(clicks(&[WM_MOUSEMOVE]), []);
    }

    #[test]
    fn windows_reads_the_icon_file_in_every_size() {
        use samehands_host::icon::{ICON_FILE, pictures};
        use windows_sys::Win32::UI::WindowsAndMessaging::{IMAGE_ICON, LR_LOADFROMFILE, LoadImageW};
        let path = std::env::temp_dir().join(format!("samehands-icon-{}.ico", std::process::id()));
        std::fs::write(&path, ICON_FILE).unwrap();
        let name = wide(&path.to_string_lossy());
        for entry in pictures() {
            // 256 is written as 0.
            let size = if entry[0] == 0 { 256 } else { entry[0] as i32 };
            // SAFETY: a valid path; the icon is destroyed right away.
            let loaded = unsafe {
                let null = std::ptr::null_mut();
                let icon = LoadImageW(null, name.as_ptr(), IMAGE_ICON, size, size, LR_LOADFROMFILE);
                DestroyIcon(icon) != 0
            };
            assert!(loaded, "{size}");
        }
        std::fs::remove_file(path).unwrap();
    }
}
