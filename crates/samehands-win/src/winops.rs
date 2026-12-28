//! App-level window operations on the front app, run on the action thread (T3): Mac ⌘Q
//! (`quit_app`), ⌥⌘W (`close_app_windows`), ⌘H (`hide_app`), ⌥⌘H (`hide_others`), ⌥⌘M
//! (`minimize_app_windows`) and ⌘\` / ⇧⌘\` (`cycle_app_windows`).
//!
//! - **Candidate windows**: top-level windows in z-order (top first) that are visible, not cloaked
//!   (other virtual desktops, suspended UWP frames), not tool windows, unowned and activatable
//!   (no `WS_EX_NOACTIVATE`) unless `WS_EX_APPWINDOW` (the taskbar's rules), titled (only the
//!   title's length is read), not the desktop or a taskbar, and not Same Hands' own.
//! - **The front app** is decided from the root owner of the foreground window (`reach`):
//!   - Normally, the candidates whose exe path (compared case-insensitively) and AppUserModelID
//!     (AUMID, the taskbar's app id) both equal the root's. A window without an AUMID counts as
//!     none, and none matches only none; an AUMID that cannot be read matches nothing. An
//!     installed web app (PWA) under msedge.exe or chrome.exe is therefore its own app while the
//!     browser's windows stay together, and browser profiles with their own taskbar id (Chrome's
//!     `Chrome` and `Chrome.UserData.Profile2`) are separate apps, as on the taskbar. Console
//!     windows never join another window's app.
//!   - File Explorer is Finder: with a folder window (`CabinetWClass`) in front, the app is every
//!     folder window with its AUMID, so ⌘\` cycles them, ⌘H and ⌥⌘M minimize them and ⌥⌘W closes
//!     them; ⌘Q does nothing (Finder has no Quit; row X19 blocks it as well). Any other
//!     explorer.exe window (the desktop, a taskbar, copy progress, conflict, Properties or Run
//!     dialogs) and the shell's own surfaces (`SHELL_SURFACES`) are no app: only ⌥⌘H acts there.
//!   - UWP frames (`ApplicationFrameHost.exe`) carry their app's AUMID: the app is the frames with
//!     the root's, or the root alone when it has none.
//!   - The root window alone for exes that host unrelated windows (`SHARED_HOSTS`), for an exe or
//!     AUMID that cannot be read, and for a console window, which ⌘Q and ⌥⌘W never close (closing
//!     a console ends its programs without a prompt).
//! - Windows only receive `WM_SYSCOMMAND` (`SC_CLOSE`, `SC_MINIMIZE`: apps keep their save prompts
//!   and nothing is terminated), z-order changes and an activation.
//! - **Waiting on other apps' threads**, call by call. The window queries (`EnumWindows`,
//!   `GetForegroundWindow`, `GetAncestor`, `GetWindow`, `GetLastActivePopup`,
//!   `GetWindowThreadProcessId`, `GetWindowLongPtrW`, `GetClassNameW`, `IsWindowVisible`,
//!   `IsWindowEnabled`, `IsIconic`, `IsHungAppWindow`), `GetWindowTextLengthW` on another
//!   process's window, `DWMWA_CLOAKED`, the exe path and the AUMID (`SHGetPropertyStoreForWindow`
//!   reads the window's property list) are answered without the window's thread. `PostMessageW`,
//!   `ShowWindowAsync` and `SetWindowPos` with `SWP_ASYNCWINDOWPOS` hand the request to the
//!   window's thread and return; the z-order changes are only made while this thread is attached
//!   to no other thread's input, where that flag still posts. `SetForegroundWindow` from this
//!   thread, which owns no windows and is attached to nothing, switches the foreground and posts
//!   the activation to the app's thread: nonzero means Windows accepted it, and the app completes
//!   it on its own thread. The one wait: when Windows refuses (zero, the foreground lock),
//!   `retry_attached` attaches this thread to the input of the window in front and asks again,
//!   and while attached the switch deactivates that window synchronously, so it waits until that
//!   window's thread (the target's too, when it shares that input) handles the activation
//!   messages. The retry runs only when `IsHungAppWindow` reports neither that window nor the
//!   target hung, which Windows reports after about 5 s without handling messages: a thread that
//!   has been busy for less than that, or stops responding in between, holds T3 until it handles
//!   messages again or exits.
//! - Logs carry the op, the front exe name, how the app was delimited and window counts, never a
//!   window title, class or AUMID.

use crate::util::{OwnedHandle, from_wide};
use samehands_core::binding::AppOp;
use std::ffi::c_void;
use std::ptr::NonNull;
use windows_sys::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::System::Variant::{VT_EMPTY, VT_LPWSTR};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, IsWindowEnabled, MOUSEINPUT, SendInput,
};
use windows_sys::Win32::UI::Shell::PropertiesSystem::SHGetPropertyStoreForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetLastActivePopup, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowThreadProcessId,
    HWND_TOP, IsHungAppWindow, IsIconic, IsWindowVisible, PostMessageW, SC_CLOSE, SC_MINIMIZE, SW_RESTORE,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetForegroundWindow,
    SetWindowPos, ShowWindowAsync, WM_SYSCOMMAND, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST,
};
use windows_sys::core::{BOOL, GUID, HRESULT, IUnknown_Vtbl};

/// Window classes of the desktop and the taskbars: never candidates (`SC_CLOSE` to the desktop
/// opens the Shut Down dialog).
const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
/// File Explorer's folder windows.
const FOLDER_CLASS: &str = "CabinetWClass";
/// Classic console windows (drawn by conhost.exe, reported as the console program's process).
pub(crate) const CONSOLE_CLASS: &str = "ConsoleWindowClass";

/// The shell: File Explorer, the desktop, the taskbars and the shell's dialogs.
const EXPLORER: &str = "explorer.exe";
/// The host of every UWP app's frame windows.
const FRAME_HOST: &str = "applicationframehost.exe";
/// Console hosts: every window of theirs is a console.
const CONSOLE_HOSTS: [&str; 2] = ["conhost.exe", "openconsole.exe"];

/// Exes whose windows belong to unrelated apps, tools or scripts: the app is the front window
/// alone, never every window of the exe. Windows keeps its own list of such hosts (`HostApps` under
/// `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FileAssociation`), which names mmc,
/// rundll32, dllhost, java, javaw, hh and mshta. The shell experience hosts are not here but in
/// `SHELL_SURFACES`, which is stricter: no op touches them at all.
const SHARED_HOSTS: &[&str] = &[
    // UWP frames: grouped by AUMID instead whenever the front frame has one.
    "applicationframehost.exe",
    // The shell: never consulted (explorer.exe has its own rules); kept as a backstop.
    "explorer.exe",
    // Each MMC console (Event Viewer, Device Manager, Services, Disk Management ...) is a tool of
    // its own.
    "mmc.exe",
    // Control Panel applets and other DLL entry points (Sound, Mouse, Network Connections ...):
    // SC_CLOSE cancels a property sheet, dropping its changes without a prompt.
    "rundll32.exe",
    // COM surrogates of unrelated COM servers and shell extensions.
    "dllhost.exe",
    // Every installer runs its own msiexec.exe; closing one asks to cancel that install.
    "msiexec.exe",
    // The "(Not Responding)" ghost windows that stand in for every hung app.
    "dwm.exe",
    // Console hosts (also consoles, see `CONSOLE_HOSTS`): each console belongs to another program.
    "conhost.exe",
    "openconsole.exe",
    // Runtimes, interpreters and script hosts: each runs unrelated apps, tools and scripts.
    "java.exe",
    "javaw.exe",
    "python.exe",
    "pythonw.exe",
    "py.exe",
    "pyw.exe",
    "wscript.exe",
    "cscript.exe",
    "powershell.exe",
    "pwsh.exe",
    "mshta.exe",
    // HTML Help shows the help of unrelated apps.
    "hh.exe",
    // The WebView2 runtime renders web content for many unrelated apps.
    "msedgewebview2.exe",
];

/// The shell's own surfaces besides explorer.exe: the notification center and quick settings,
/// Start, Search, the touch keyboard, emoji panel and clipboard history, and the lock screen. Like
/// the desktop they are no app (only ⌥⌘H acts): `SC_CLOSE` or `SC_MINIMIZE` to one has no Mac
/// meaning, and what it would do is undocumented.
const SHELL_SURFACES: [&str; 5] = [
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "textinputhost.exe",
    "lockapp.exe",
];

/// Run one app-level window operation on the front app (T3). Never panics; a window that
/// disappears meanwhile only makes the calls on it fail.
pub fn execute(op: AppOp) {
    let name = op_name(op);
    let Some(front) = front_app() else {
        crate::log_info!("{name}: no foreground window, nothing to do");
        return;
    };
    let label = front.label();
    if let Some(why) = refusal(op, front.reach) {
        crate::log_info!("{name} ({label}): {why}; nothing to do");
        return;
    }
    let mut paths = PathCache::default();
    let (app, others): (Vec<Win>, Vec<Win>) =
        candidate_windows().into_iter().partition(|w| front.owns(w, &mut paths));
    match op {
        AppOp::Quit | AppOp::CloseWindows => {
            // `refusal` and `same_app` already keep consoles out; this backstop never closes one.
            let windows: Vec<HWND> =
                app.iter().filter(|w| w.class != Class::Console).map(|w| w.hwnd).collect();
            let targets = foreground_last(&windows, front.root);
            report(name, &label, "SC_CLOSE", post_syscommand(&targets, SC_CLOSE), targets.len());
        }
        AppOp::Hide | AppOp::MinimizeWindows => {
            let mut targets = foreground_last(&hwnds(&app), front.root);
            targets.retain(|&hwnd| !is_iconic(hwnd));
            report(name, &label, "SC_MINIMIZE", post_syscommand(&targets, SC_MINIMIZE), targets.len());
        }
        AppOp::HideOthers => {
            // Never the window in front, which is not part of `app` when it is no app's (the shell).
            let targets: Vec<HWND> = others
                .iter()
                .filter(|w| w.hwnd != front.root && w.hwnd != front.fg && !w.topmost && !is_iconic(w.hwnd))
                .map(|w| w.hwnd)
                .collect();
            report(name, &label, "SC_MINIMIZE", post_syscommand(&targets, SC_MINIMIZE), targets.len());
        }
        AppOp::CycleWindows { reverse } => cycle(&front, &app, reverse, name, &label),
    }
}

/// Why `op` does nothing for a front app of this reach, when it does nothing.
fn refusal(op: AppOp, reach: Reach) -> Option<&'static str> {
    match (op, reach) {
        (AppOp::HideOthers, _) => None,
        (_, Reach::Shell) => Some("the desktop, a taskbar or a shell window is no app"),
        (AppOp::Quit, Reach::Folders) => Some("File Explorer has no Quit, as Finder has none"),
        (AppOp::Quit | AppOp::CloseWindows, Reach::Console) => {
            Some("a console window is never closed (that ends its programs without a prompt)")
        }
        _ => None,
    }
}

/// How far the front app reaches, decided from its root window alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reach {
    /// Every candidate with the root's exe path and AUMID, console windows excepted.
    App,
    /// File Explorer as Finder: the folder windows of explorer.exe with the root's AUMID.
    Folders,
    /// The root window alone: a shared host, or an exe or AUMID that cannot be read.
    RootOnly,
    /// The root window alone, a console: never closed.
    Console,
    /// No app: the desktop, a taskbar, a shell dialog or shell surface. Only ⌥⌘H acts.
    Shell,
}

impl Reach {
    /// For logs.
    fn describe(self) -> &'static str {
        match self {
            Reach::App => "app",
            Reach::Folders => "File Explorer windows",
            Reach::RootOnly => "front window only",
            Reach::Console => "console window",
            Reach::Shell => "shell",
        }
    }
}

/// What a window's class says. The class name itself is compared, never kept or logged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    DesktopOrTaskbar,
    /// A File Explorer folder window (`CabinetWClass`).
    Folder,
    /// A classic console window (`ConsoleWindowClass`).
    Console,
    Other,
}

/// A window's AppUserModelID (`PKEY_AppUserModel_ID`, the taskbar's app id), lower-cased.
/// Deliberately not `PartialEq`: compare with [`AppId::same`], under which an unreadable id is
/// never the same as anything.
#[derive(Clone, Debug)]
enum AppId {
    /// The window has none.
    Unset,
    Id(String),
    /// It could not be read.
    Unreadable,
}

impl AppId {
    /// None matches only none, an id only the same id, and an unreadable id nothing at all.
    fn same(&self, other: &AppId) -> bool {
        match (self, other) {
            (AppId::Unset, AppId::Unset) => true,
            (AppId::Id(a), AppId::Id(b)) => a == b,
            _ => false,
        }
    }
}

/// What the grouping decision looks at for one window (pure data, no handles).
#[derive(Clone, Copy, Debug)]
struct Facts<'a> {
    /// Lower-cased full exe path, None when it could not be read.
    exe: Option<&'a str>,
    class: Class,
    app_id: &'a AppId,
}

impl Facts<'_> {
    fn is_console(&self) -> bool {
        self.class == Class::Console || self.exe.is_some_and(|exe| is_console_host(exe_base_name(exe)))
    }
}

/// The front app's reach, from its root window's facts.
fn reach(root: &Facts) -> Reach {
    if root.is_console() {
        return Reach::Console;
    }
    let Some(exe) = root.exe else { return Reach::RootOnly };
    let base = exe_base_name(exe);
    if base.eq_ignore_ascii_case(EXPLORER) {
        return if root.class == Class::Folder { Reach::Folders } else { Reach::Shell };
    }
    if is_shell_surface(base) {
        return Reach::Shell;
    }
    if base.eq_ignore_ascii_case(FRAME_HOST) {
        return if matches!(root.app_id, AppId::Id(_)) { Reach::App } else { Reach::RootOnly };
    }
    if is_shared_host(base) || matches!(root.app_id, AppId::Unreadable) {
        return Reach::RootOnly;
    }
    Reach::App
}

/// Is `w`, a candidate other than the root itself, part of the front app whose root is `root`?
fn same_app(reach: Reach, root: &Facts, w: &Facts) -> bool {
    let same_exe = w.exe.is_some() && w.exe == root.exe;
    match reach {
        Reach::App => same_exe && !w.is_console() && w.app_id.same(root.app_id),
        Reach::Folders => same_exe && w.class == Class::Folder && w.app_id.same(root.app_id),
        Reach::RootOnly | Reach::Console | Reach::Shell => false,
    }
}

/// A candidate window, captured once per operation.
#[derive(Clone, Copy)]
struct Win {
    hwnd: HWND,
    pid: u32,
    /// `WS_EX_TOPMOST` (always on top).
    topmost: bool,
    class: Class,
}

/// The front app, resolved once per operation.
struct Front {
    /// The foreground window when the operation started.
    fg: HWND,
    /// Its root owner, which decides the app.
    root: HWND,
    pid: u32,
    /// Lower-cased full exe path, when it could be read.
    exe: Option<String>,
    class: Class,
    app_id: AppId,
    reach: Reach,
}

impl Front {
    fn facts(&self) -> Facts<'_> {
        Facts { exe: self.exe.as_deref(), class: self.class, app_id: &self.app_id }
    }

    /// Is candidate `w` one of the front app's windows? Reads `w`'s AUMID only when its exe and
    /// class leave it a chance.
    fn owns(&self, w: &Win, paths: &mut PathCache) -> bool {
        if w.hwnd == self.root {
            return self.reach != Reach::Shell;
        }
        if matches!(self.reach, Reach::RootOnly | Reach::Console | Reach::Shell) {
            return false;
        }
        let exe = if w.pid == self.pid { self.exe.as_deref() } else { paths.get(w.pid) };
        let root = self.facts();
        // The root's own id stands in for `w`'s first: when even that cannot match, no id of `w`'s
        // can, and `w`'s is not read.
        if !same_app(self.reach, &root, &Facts { exe, class: w.class, app_id: &self.app_id }) {
            return false;
        }
        let app_id = window_app_id(w.hwnd);
        same_app(self.reach, &root, &Facts { exe, class: w.class, app_id: &app_id })
    }

    /// For logs: the exe name (an app id, never a window title) and the reach.
    fn label(&self) -> String {
        let exe = match &self.exe {
            Some(path) => exe_base_name(path).to_string(),
            None => format!("pid {}", self.pid),
        };
        format!("{exe}, {}", self.reach.describe())
    }
}

/// Exe paths by process id, each read at most once per operation.
#[derive(Default)]
struct PathCache(Vec<(u32, Option<String>)>);

impl PathCache {
    fn get(&mut self, pid: u32) -> Option<&str> {
        let i = match self.0.iter().position(|(p, _)| *p == pid) {
            Some(i) => i,
            None => {
                self.0.push((pid, exe_path(pid)));
                self.0.len() - 1
            }
        };
        self.0.get(i).and_then(|(_, path)| path.as_deref())
    }
}

fn front_app() -> Option<Front> {
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() {
        return None;
    }
    // SAFETY: plain query; a stale handle yields null.
    let root = unsafe { GetAncestor(fg, GA_ROOTOWNER) };
    let root = if root.is_null() { fg } else { root };
    let pid = window_pid(root);
    if pid == 0 {
        return None;
    }
    // A root whose class cannot be read is already gone: nothing to act on.
    let class = class_of(root)?;
    let exe = exe_path(pid);
    let app_id = window_app_id(root);
    let reach = reach(&Facts { exe: exe.as_deref(), class, app_id: &app_id });
    Some(Front { fg, root, pid, exe, class, app_id, reach })
}

/// Candidate windows in z-order, top first.
fn candidate_windows() -> Vec<Win> {
    // SAFETY: no preconditions.
    let own_pid = unsafe { GetCurrentProcessId() };
    top_level_windows().into_iter().filter_map(|hwnd| candidate(hwnd, own_pid)).collect()
}

/// Every top-level window in z-order, top first.
fn top_level_windows() -> Vec<HWND> {
    let mut out: Vec<HWND> = Vec::with_capacity(512);
    // SAFETY: `collect_window` only pushes into `out`, whose address travels in the LPARAM.
    // EnumWindows calls it synchronously on this thread, so `out` outlives every callback and
    // nothing else touches it until EnumWindows returns. A failed or cut-short enumeration leaves
    // a shorter list.
    unsafe { EnumWindows(Some(collect_window), &mut out as *mut Vec<HWND> as LPARAM) };
    out
}

/// Bring the program's window to the front, also out of the taskbar and from another virtual desktop.
/// False when it has none.
pub(crate) fn bring_forward(exe_name: &str) -> bool {
    let window = top_level_windows().into_iter().find(|&hwnd| {
        // SAFETY: plain queries; a destroyed window reads as invisible, without styles or an owner.
        let shown = unsafe {
            IsWindowVisible(hwnd) != 0
                && switchable(
                    GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
                    !GetWindow(hwnd, GW_OWNER).is_null(),
                )
        };
        shown && exe_path(window_pid(hwnd)).is_some_and(|p| exe_base_name(&p) == exe_name)
    });
    let Some(hwnd) = window else { return false };
    if let Activation::Refused(why) = activate(hwnd, &[hwnd]) {
        log_warn!("{exe_name} stays in the background: {why}");
    }
    true
}

/// EnumWindows callback: appends `hwnd` to the `Vec<HWND>` whose address is `lparam`.
///
/// # Safety
///
/// `lparam` must be the address of a live `Vec<HWND>` that nothing else accesses during the
/// enumeration (as `top_level_windows` passes it).
unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: per this function's contract, `lparam` is the address of the live, otherwise
    // unaccessed `Vec<HWND>` lent by `top_level_windows`.
    let out = unsafe { &mut *(lparam as *mut Vec<HWND>) };
    // Never unwind across the FFI boundary: if memory runs out, stop enumerating instead.
    if out.try_reserve(1).is_err() {
        return 0;
    }
    out.push(hwnd);
    1
}

/// `hwnd` as a candidate window, or None when it is filtered out (or already gone).
fn candidate(hwnd: HWND, own_pid: u32) -> Option<Win> {
    // SAFETY: plain query; a destroyed window reads as invisible.
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return None;
    }
    // Before the title length: for our own windows that query would send a message.
    let pid = window_pid(hwnd);
    if pid == 0 || pid == own_pid {
        return None;
    }
    // SAFETY: plain query; a destroyed window reads as 0.
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    // SAFETY: plain query; a destroyed window yields null.
    let owned = !unsafe { GetWindow(hwnd, GW_OWNER) }.is_null();
    if !switchable(ex_style, owned) {
        return None;
    }
    // SAFETY: plain query of the title's length only (the title itself is never read); for another
    // process's window it reads the stored caption without sending the window a message, so a
    // hung window cannot block it.
    if unsafe { GetWindowTextLengthW(hwnd) } <= 0 {
        return None;
    }
    if is_cloaked(hwnd) {
        return None;
    }
    // Never a window whose class could not be checked, nor the desktop or a taskbar.
    let class = class_of(hwnd)?;
    if class == Class::DesktopOrTaskbar {
        return None;
    }
    Some(Win { hwnd, pid, topmost: ex_style & WS_EX_TOPMOST != 0, class })
}

/// The taskbar's style rules: never a tool window; an owned or non-activating
/// (`WS_EX_NOACTIVATE`) window only with `WS_EX_APPWINDOW`.
fn switchable(ex_style: u32, owned: bool) -> bool {
    let app_window = ex_style & WS_EX_APPWINDOW != 0;
    ex_style & WS_EX_TOOLWINDOW == 0 && (app_window || (!owned && ex_style & WS_EX_NOACTIVATE == 0))
}

/// Cloaked by DWM: on another virtual desktop, a suspended UWP frame, or otherwise not shown.
fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    // SAFETY: DWMWA_CLOAKED writes one DWORD; `cloaked` is a u32 and its size is passed.
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    hr >= 0 && cloaked != 0
}

/// What `hwnd`'s class says, or None when it cannot be read.
fn class_of(hwnd: HWND) -> Option<Class> {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer and its length in characters.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    (n > 0).then(|| classify(&from_wide(&buf[..(n as usize).min(buf.len())])))
}

/// Window class names are case-insensitive.
fn classify(class: &str) -> Class {
    if SHELL_CLASSES.iter().any(|c| c.eq_ignore_ascii_case(class)) {
        Class::DesktopOrTaskbar
    } else if class.eq_ignore_ascii_case(FOLDER_CLASS) {
        Class::Folder
    } else if class.eq_ignore_ascii_case(CONSOLE_CLASS) {
        Class::Console
    } else {
        Class::Other
    }
}

/// `IID_IPropertyStore` (propsys.h).
const IID_IPROPERTYSTORE: GUID = GUID::from_u128(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);
/// `PKEY_AppUserModel_ID` (propkey.h).
const PKEY_APPUSERMODEL_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
/// AUMIDs have at most 128 characters; a value without a terminator within this bound is
/// unreadable.
const MAX_APP_ID: usize = 1024;

/// `IPropertyStore`'s vtable (propsys.h) in declaration order; only `Release` and `GetValue` are
/// called.
#[repr(C)]
struct PropertyStoreVtbl {
    base: IUnknown_Vtbl,
    _get_count: unsafe extern "system" fn(this: *mut c_void, count: *mut u32) -> HRESULT,
    _get_at: unsafe extern "system" fn(this: *mut c_void, index: u32, key: *mut PROPERTYKEY) -> HRESULT,
    get_value: unsafe extern "system" fn(
        this: *mut c_void,
        key: *const PROPERTYKEY,
        value: *mut PROPVARIANT,
    ) -> HRESULT,
    _set_value: unsafe extern "system" fn(
        this: *mut c_void,
        key: *const PROPERTYKEY,
        value: *const PROPVARIANT,
    ) -> HRESULT,
    _commit: unsafe extern "system" fn(this: *mut c_void) -> HRESULT,
}

/// A COM object seen through an interface pointer: its first field points to the vtable.
#[repr(C)]
struct PropertyStoreObject {
    vtbl: *const PropertyStoreVtbl,
}

/// One owned reference to an `IPropertyStore`, released on drop (on every path).
struct PropertyStore(NonNull<PropertyStoreObject>);

impl PropertyStore {
    /// `IPropertyStore::GetValue` into `value`, which must be empty (as `PropVariant::empty`).
    fn get_value(&self, key: &PROPERTYKEY, value: &mut PropVariant) -> HRESULT {
        let this = self.0.as_ptr();
        // SAFETY: `this` is a live IPropertyStore (this value owns one reference), so its vtable
        // and the GetValue slot are valid; `key` and `value` are valid for the call, and `value`
        // starts out empty, so nothing it held is overwritten without being freed.
        unsafe { ((*(*this).vtbl).get_value)(this.cast(), key, &mut value.0) }
    }
}

impl Drop for PropertyStore {
    fn drop(&mut self) {
        let this = self.0.as_ptr();
        // SAFETY: gives back the one reference this value owns, exactly once (it is never copied).
        unsafe { ((*(*this).vtbl).base.Release)(this.cast()) };
    }
}

/// A PROPVARIANT cleared on drop (on every path), which frees whatever it owns.
struct PropVariant(PROPVARIANT);

impl PropVariant {
    /// `VT_EMPTY`.
    fn empty() -> Self {
        Self(PROPVARIANT::default())
    }

    /// The AUMID that `GetValue` stored: `VT_EMPTY` when the window has none, `VT_LPWSTR` the id;
    /// anything else is unreadable.
    fn app_id(&self) -> AppId {
        // SAFETY: every PROPVARIANT begins with its type tag, and this one is initialized (zeroed,
        // then possibly filled by GetValue), so the tagged layout is valid to read.
        let tagged = unsafe { &self.0.Anonymous.Anonymous };
        match tagged.vt {
            VT_EMPTY => AppId::Unset,
            VT_LPWSTR => {
                // SAFETY: a VT_LPWSTR value holds `pwszVal`.
                let text = unsafe { tagged.Anonymous.pwszVal };
                if text.is_null() {
                    return AppId::Unset;
                }
                let mut len = 0;
                // SAFETY: `text` is the NUL-terminated string this VT_LPWSTR value owns; units are
                // read one at a time up to its terminator, and at most MAX_APP_ID of them.
                while len < MAX_APP_ID && unsafe { *text.add(len) } != 0 {
                    len += 1;
                }
                if len == MAX_APP_ID {
                    return AppId::Unreadable;
                }
                // SAFETY: the `len` units before the terminator, all just read above.
                let units = unsafe { std::slice::from_raw_parts(text, len) };
                match String::from_utf16_lossy(units).to_lowercase() {
                    id if id.is_empty() => AppId::Unset,
                    id => AppId::Id(id),
                }
            }
            _ => AppId::Unreadable,
        }
    }
}

impl Drop for PropVariant {
    fn drop(&mut self) {
        // SAFETY: the value is either still empty or was filled by GetValue, which hands what it
        // stored to the caller; PropVariantClear frees that once and leaves the value empty.
        unsafe { PropVariantClear(&mut self.0) };
    }
}

/// `hwnd`'s AUMID. `SHGetPropertyStoreForWindow` reads the window's property list: no message
/// reaches the window, so a hung window cannot block it. COM: the action thread joined the
/// multithreaded apartment at start (`actions::spawn_action_thread`).
fn window_app_id(hwnd: HWND) -> AppId {
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: a valid IID and out pointer; on success `raw` holds one reference to the window's
    // IPropertyStore, which `PropertyStore` releases. A stale handle only makes the call fail.
    let hr = unsafe { SHGetPropertyStoreForWindow(hwnd, &IID_IPROPERTYSTORE, &mut raw) };
    if hr < 0 {
        return AppId::Unreadable;
    }
    let Some(store) = NonNull::new(raw.cast::<PropertyStoreObject>()).map(PropertyStore) else {
        return AppId::Unreadable;
    };
    let mut value = PropVariant::empty();
    if store.get_value(&PKEY_APPUSERMODEL_ID, &mut value) < 0 {
        return AppId::Unreadable;
    }
    value.app_id()
}

pub(crate) fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: valid out pointer; a stale handle leaves it 0.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

/// The program files with a window open, front app first, each once. Never the shell, a program that
/// hosts other apps' windows (a rule for its file would hit all of them), or a console window (the
/// engine knows those by their class, whatever program runs in them).
pub(crate) fn open_programs() -> Vec<String> {
    let mut paths = PathCache::default();
    let mut out: Vec<String> = Vec::new();
    for w in candidate_windows() {
        if w.class == Class::Console {
            continue;
        }
        let Some(path) = paths.get(w.pid) else { continue };
        let name = exe_base_name(path);
        if !is_host(name) && !out.iter().any(|p| p == path) {
            out.push(path.to_string());
        }
    }
    out
}

/// Lower-cased full exe path of a process, or None when it cannot be read.
fn exe_path(pid: u32) -> Option<String> {
    // SAFETY: plain open with the limited query right (granted across integrity levels); the
    // handle is closed on drop.
    let process = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) });
    if !process.is_valid() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: the buffer and its length in characters; `len` receives the characters written.
    let ok = unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| from_wide(&buf[..(len as usize).min(buf.len())]).to_lowercase())
}

fn is_iconic(hwnd: HWND) -> bool {
    // SAFETY: plain query; a destroyed window reads as not minimized.
    unsafe { IsIconic(hwnd) != 0 }
}

fn is_hung(hwnd: HWND) -> bool {
    // SAFETY: plain query, answered without involving the window's thread.
    unsafe { IsHungAppWindow(hwnd) != 0 }
}

fn is_enabled(hwnd: HWND) -> bool {
    // SAFETY: plain query; a destroyed window reads as disabled.
    unsafe { IsWindowEnabled(hwnd) != 0 }
}

fn hwnds(windows: &[Win]) -> Vec<HWND> {
    windows.iter().map(|w| w.hwnd).collect()
}

/// Post `WM_SYSCOMMAND(command)` to each window (posting never waits on the window's thread);
/// returns how many posts were accepted.
fn post_syscommand(hwnds: &[HWND], command: u32) -> usize {
    let mut posted = 0;
    for &hwnd in hwnds {
        // SAFETY: plain call; a destroyed window, or one that UIPI shields, only makes it fail.
        if unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, command as usize, 0) } != 0 {
            posted += 1;
        }
    }
    posted
}

fn report(name: &str, label: &str, command: &str, posted: usize, total: usize) {
    if posted < total {
        crate::log_warn!(
            "{name} ({label}): {command} posted to {posted} of {total} window(s); the others were gone or refused it"
        );
    } else {
        crate::log_info!("{name} ({label}): {command} posted to {posted} window(s)");
    }
}

/// ⌘\` / ⇧⌘\`: bring the front app's next (previous) open window forward.
fn cycle(front: &Front, app: &[Win], reverse: bool, name: &str, label: &str) {
    // The ring: the app's open windows in z-order. Minimized windows stay out, as on the Mac, and
    // so do always-on-top ones: a Mac has no always-on-top document windows, and Windows keeps
    // them in a z-order band above all others, where the plan below could never reach them.
    let ring: Vec<HWND> = app.iter().filter(|w| !w.topmost && !is_iconic(w.hwnd)).map(|w| w.hwnd).collect();
    let current = current_index(&ring, &owner_chain(front.fg), front.root);
    let Some(plan) = plan_press(ring.len(), current, reverse) else {
        crate::log_info!("{name} ({label}): {} open window(s), nothing to cycle", ring.len());
        return;
    };
    let Some(&target) = ring.get(plan.activate) else { return };
    // Send the current window directly below the app's bottom-most one.
    if let Some(i) = plan.send_back
        && let (Some(&focused), Some(&last)) = (ring.get(i), ring.last())
    {
        // SAFETY: plain call on windows that may be gone (then it fails). This thread is attached to
        // no other thread's input, so SWP_ASYNCWINDOWPOS hands the request to the window's own
        // thread instead of waiting for it, and a hung window cannot stall this thread.
        unsafe {
            SetWindowPos(
                focused,
                last,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
            )
        };
    }
    let (k, n) = (plan.activate + 1, ring.len());
    match activate(target, &ring) {
        Activation::Accepted => crate::log_info!("{name} ({label}): window {k} of {n}: activation accepted"),
        Activation::AcceptedOnRetry => crate::log_info!(
            "{name} ({label}): window {k} of {n}: activation accepted on the retry attached to the foreground input"
        ),
        Activation::Refused(why) => {
            crate::log_warn!("{name} ({label}): Windows kept the foreground from window {k} of {n} ({why})")
        }
    }
}

/// `fg` and its owners, nearest first, at most 16 (owner chains are short; a stale chain must not
/// loop).
fn owner_chain(fg: HWND) -> Vec<HWND> {
    let mut chain = Vec::with_capacity(4);
    let mut w = fg;
    while !w.is_null() && chain.len() < 16 {
        chain.push(w);
        // SAFETY: plain query; a stale handle yields null.
        w = unsafe { GetWindow(w, GW_OWNER) };
    }
    chain
}

/// The ring index of the window that has the focus: the first window of `chain` (the foreground
/// window, then its owners) that is in the ring, else `root` (the foreground's root owner). None
/// when the focus is outside the ring (an always-on-top or untitled window of the app has it).
fn current_index<T: Copy + PartialEq>(ring: &[T], chain: &[T], root: T) -> Option<usize> {
    chain
        .iter()
        .find_map(|c| ring.iter().position(|w| w == c))
        .or_else(|| ring.iter().position(|&w| w == root))
}

/// Plan one press. With the focus in the ring, `cycle_plan`. With the focus outside it, forward
/// brings the app's most recent ring window forward and reverse its least recent one, sending
/// nothing back; a one-window ring works then too (before, an always-on-top window with one other
/// window did nothing, and with more it skipped the most recent one).
fn plan_press(len: usize, current: Option<usize>, reverse: bool) -> Option<CyclePlan> {
    match current {
        Some(c) => cycle_plan(len, c, reverse),
        None if len == 0 => None,
        None => Some(CyclePlan { activate: if reverse { len - 1 } else { 0 }, send_back: None }),
    }
}

/// How an activation request ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Activation {
    /// `SetForegroundWindow` accepted the request; the app's thread completes the activation.
    Accepted,
    /// Accepted on the retry attached to the foreground thread's input.
    AcceptedOnRetry,
    /// Refused, and the retry was skipped or refused as well.
    Refused(&'static str),
}

/// Bring ring window `win` to the foreground (its open dialog, if it has one, gets the focus).
/// Runs on the action thread, and on the main thread for a click on the tray icon.
fn activate(win: HWND, ring: &[HWND]) -> Activation {
    if is_iconic(win) {
        // SAFETY: plain call on a window that may be gone (then it fails); the async form posts the
        // restore to the window's thread instead of waiting for it.
        unsafe { ShowWindowAsync(win, SW_RESTORE) };
    }
    let target = focus_window(win, ring);
    become_last_input();
    // SAFETY: plain call. This thread owns no windows and is attached to no other thread's input,
    // so Windows switches the foreground and posts the activation to the app's thread without
    // waiting for it. Nonzero means the request was accepted: the activation itself completes
    // later on the app's thread, so it is not checked again here.
    if unsafe { SetForegroundWindow(target) } != 0 {
        return Activation::Accepted;
    }
    retry_attached(target)
}

/// Windows lets only the program that had the last input choose the window in front. That was the
/// keyboard, whose key we swallowed. A mouse event without movement or button makes it us; no window
/// and no hook sees anything of it.
fn become_last_input() {
    let nothing = MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: 0, time: 0, dwExtraInfo: 0 };
    let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: nothing } };
    // SAFETY: one valid INPUT and its size.
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

/// The foreground-lock fallback, after `SetForegroundWindow(target)` returned zero: raise `target`
/// without activating it, then ask again while attached to the input of the window in front, which
/// carries the right to set the foreground. Never for a hung target, never attached to a hung
/// thread; detached again on every path.
fn retry_attached(target: HWND) -> Activation {
    if is_hung(target) {
        return Activation::Refused("the window is not responding");
    }
    // SAFETY: plain call on a window that may be gone (then it fails). It comes before the attach:
    // until then SWP_ASYNCWINDOWPOS hands the raise to the window's thread without waiting (once
    // this thread's input is attached the flag no longer posts).
    unsafe {
        SetWindowPos(
            target,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
    };
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() {
        return Activation::Refused("no window in front to attach to");
    }
    if is_hung(fg) {
        return Activation::Refused("the window in front is not responding");
    }
    // SAFETY: the process id out pointer is optional (null); a stale handle yields 0.
    let fg_thread = unsafe { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
    // SAFETY: no preconditions.
    let this_thread = unsafe { GetCurrentThreadId() };
    if fg_thread == 0 || fg_thread == this_thread {
        return Activation::Refused("no foreground thread to attach to");
    }
    let Some(_attached) = InputAttachment::attach(this_thread, fg_thread) else {
        return Activation::Refused("attaching to the foreground input failed");
    };
    // SAFETY: plain call. While attached, Windows deactivates the window in front synchronously and
    // so waits for its thread, which `is_hung` just reported responsive (see the module docs);
    // `_attached` detaches when it drops, on every path.
    if unsafe { SetForegroundWindow(target) } != 0 {
        Activation::AcceptedOnRetry
    } else {
        Activation::Refused("refused again while attached")
    }
}

/// This thread's input attached to another thread's for the activation retry; detached on drop.
struct InputAttachment {
    this: u32,
    other: u32,
}

impl InputAttachment {
    fn attach(this: u32, other: u32) -> Option<Self> {
        // SAFETY: two thread ids (a stale one makes the call fail). It also fails, harmlessly, on a
        // thread without a message queue; the action thread creates its queue at start
        // (`actions::spawn_action_thread`). Attaching joins the two threads' input state; it does
        // not wait for the other thread.
        (unsafe { AttachThreadInput(this, other, 1) } != 0).then_some(Self { this, other })
    }
}

impl Drop for InputAttachment {
    fn drop(&mut self) {
        // SAFETY: undoes the attach made in `attach`, once.
        unsafe { AttachThreadInput(self.this, self.other, 0) };
    }
}

/// The window to activate for ring window `win`: its most recently active popup (an open dialog)
/// when that is visible and enabled, as the taskbar does, unless that popup is a ring window of its
/// own (it gets its own turn) and `win` is enabled (no modal popup has it).
fn focus_window(win: HWND, ring: &[HWND]) -> HWND {
    // SAFETY: plain query; returns `win` itself when no popup of it was active more recently.
    let popup = unsafe { GetLastActivePopup(win) };
    if popup.is_null() || popup == win {
        return win;
    }
    // SAFETY: plain query; a destroyed popup reads as invisible.
    let usable = unsafe { IsWindowVisible(popup) != 0 } && is_enabled(popup);
    pick_focus(win, usable.then_some(popup), ring.contains(&popup), is_enabled(win))
}

/// `focus_window`'s decision: `popup` is `win`'s usable last active popup, if it has one.
fn pick_focus<T: Copy>(win: T, popup: Option<T>, popup_in_ring: bool, win_enabled: bool) -> T {
    match popup {
        Some(popup) if !popup_in_ring || !win_enabled => popup,
        _ => win,
    }
}

/// What one ⌘\` press does to the ring, by index in z-order (0 = top).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct CyclePlan {
    /// The window to bring forward.
    activate: usize,
    /// Forward only: the current window, sent directly below the bottom-most window (index
    /// `len - 1`) so that repeated presses visit every window.
    send_back: Option<usize>,
}

/// Plan one press for `len` ring windows when the one at `current` has the focus (normally 0, the
/// top). Forward (⌘\`): the current window goes to the back and the one below it comes forward, so
/// presses visit A→B→C→A. Reverse (⇧⌘\`): the bottom-most window comes forward, so presses visit
/// A→C→B→A and undo forward presses. Nothing to do for fewer than two windows.
fn cycle_plan(len: usize, current: usize, reverse: bool) -> Option<CyclePlan> {
    if len < 2 || current >= len {
        return None;
    }
    let last = len - 1;
    Some(if reverse {
        // When the current window is already the bottom one (an owner below the windows it owns),
        // the one above it comes forward instead.
        CyclePlan { activate: if current == last { last - 1 } else { last }, send_back: None }
    } else {
        CyclePlan { activate: (current + 1) % len, send_back: (current != last).then_some(current) }
    })
}

/// `items` in order with `fg` (when present) moved to the end: the foreground window is closed or
/// minimized last.
fn foreground_last<T: Copy + PartialEq>(items: &[T], fg: T) -> Vec<T> {
    let mut out: Vec<T> = items.iter().copied().filter(|&x| x != fg).collect();
    if items.contains(&fg) {
        out.push(fg);
    }
    out
}

/// Its windows belong to other apps or to Windows itself: a rule for its file would hit them all.
pub(crate) fn is_host(exe_name: &str) -> bool {
    is_shared_host(exe_name) || is_shell_surface(exe_name)
}

fn is_shared_host(exe_name: &str) -> bool {
    SHARED_HOSTS.iter().any(|h| h.eq_ignore_ascii_case(exe_name))
}

fn is_shell_surface(exe_name: &str) -> bool {
    SHELL_SURFACES.iter().any(|h| h.eq_ignore_ascii_case(exe_name))
}

fn is_console_host(exe_name: &str) -> bool {
    CONSOLE_HOSTS.iter().any(|h| h.eq_ignore_ascii_case(exe_name))
}

fn exe_base_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The builtin name, for logs.
fn op_name(op: AppOp) -> &'static str {
    match op {
        AppOp::Quit => "quit_app",
        AppOp::CloseWindows => "close_app_windows",
        AppOp::Hide => "hide_app",
        AppOp::HideOthers => "hide_others",
        AppOp::MinimizeWindows => "minimize_app_windows",
        AppOp::CycleWindows { reverse: false } => "cycle_app_windows",
        AppOp::CycleWindows { reverse: true } => "cycle_app_windows (reverse)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDGE: &str = r"c:\program files (x86)\microsoft\edge\application\msedge.exe";
    const CHROME: &str = r"c:\program files\google\chrome\application\chrome.exe";
    const NOTEPAD: &str = r"c:\windows\system32\notepad.exe";
    const CALC: &str = r"c:\windows\system32\calc.exe";
    const EXPLORER_PATH: &str = r"c:\windows\explorer.exe";
    const AFH: &str = r"c:\windows\system32\applicationframehost.exe";
    const CMD: &str = r"c:\windows\system32\cmd.exe";

    fn facts<'a>(exe: &'a str, class: Class, app_id: &'a AppId) -> Facts<'a> {
        Facts { exe: Some(exe), class, app_id }
    }

    fn id(s: &str) -> AppId {
        AppId::Id(s.to_lowercase())
    }

    /// One press on a simulated z-order of the app's open windows (index 0 = top, which has the
    /// focus). Returns the window that came forward.
    fn press(z: &mut Vec<char>, reverse: bool) -> char {
        let plan = cycle_plan(z.len(), 0, reverse).expect("two or more windows");
        let target = z[plan.activate];
        if let Some(i) = plan.send_back {
            let w = z.remove(i);
            z.push(w); // directly below the bottom-most window
        }
        let at = z.iter().position(|&w| w == target).expect("target is in the z-order");
        let w = z.remove(at);
        z.insert(0, w); // activation raises it to the top
        target
    }

    fn presses(z: &mut Vec<char>, reverse: bool, n: usize) -> String {
        (0..n).map(|_| press(z, reverse)).collect()
    }

    /// One press as `cycle` makes it: `z` is every window of the app in z-order (top first),
    /// `pinned` the always-on-top ones (Windows keeps them above the rest), `fg` has the focus.
    fn press_ring(z: &mut Vec<char>, pinned: &[char], fg: &mut char, reverse: bool) -> char {
        let ring: Vec<char> = z.iter().copied().filter(|w| !pinned.contains(w)).collect();
        let plan = plan_press(ring.len(), current_index(&ring, &[*fg], *fg), reverse).expect("a plan");
        let target = ring[plan.activate];
        if let Some(i) = plan.send_back {
            let w = z.remove(z.iter().position(|&w| w == ring[i]).expect("in z"));
            let last = z.iter().position(|&w| w == ring[ring.len() - 1]).expect("in z");
            z.insert(last + 1, w); // directly below the bottom-most ring window
        }
        let w = z.remove(z.iter().position(|&w| w == target).expect("in z"));
        let band = z.iter().take_while(|w| pinned.contains(w)).count();
        z.insert(band, w); // activation raises it to the top of its band
        *fg = target;
        target
    }

    #[test]
    fn forward_visits_every_window_in_turn() {
        let mut z = vec!['A', 'B', 'C'];
        assert_eq!(presses(&mut z, false, 6), "BCABCA");
        assert_eq!(z, ['A', 'B', 'C'], "back to the starting order after two full rounds");
        let mut z = vec!['A', 'B', 'C', 'D', 'E'];
        assert_eq!(presses(&mut z, false, 5), "BCDEA");
    }

    #[test]
    fn reverse_visits_every_window_backwards() {
        let mut z = vec!['A', 'B', 'C'];
        assert_eq!(presses(&mut z, true, 6), "CBACBA");
        let mut z = vec!['A', 'B', 'C', 'D', 'E'];
        assert_eq!(presses(&mut z, true, 5), "EDCBA");
    }

    #[test]
    fn reverse_undoes_forward() {
        let mut z = vec!['A', 'B', 'C', 'D'];
        assert_eq!(presses(&mut z, false, 2), "BC");
        assert_eq!(presses(&mut z, true, 2), "BA");
        assert_eq!(z, ['A', 'B', 'C', 'D']);
    }

    #[test]
    fn two_windows_toggle() {
        let mut z = vec!['A', 'B'];
        assert_eq!(presses(&mut z, false, 4), "BABA");
        assert_eq!(presses(&mut z, true, 4), "BABA");
    }

    #[test]
    fn nothing_to_cycle() {
        assert_eq!(cycle_plan(0, 0, false), None);
        assert_eq!(cycle_plan(1, 0, false), None);
        assert_eq!(cycle_plan(1, 0, true), None);
        assert_eq!(cycle_plan(3, 3, false), None, "current out of range");
    }

    #[test]
    fn plans_from_the_top() {
        assert_eq!(cycle_plan(3, 0, false), Some(CyclePlan { activate: 1, send_back: Some(0) }));
        assert_eq!(cycle_plan(3, 0, true), Some(CyclePlan { activate: 2, send_back: None }));
    }

    #[test]
    fn plans_when_current_is_not_the_top() {
        // The focus can sit below the top: an owner below the windows it owns.
        assert_eq!(cycle_plan(3, 1, false), Some(CyclePlan { activate: 2, send_back: Some(1) }));
        assert_eq!(cycle_plan(3, 1, true), Some(CyclePlan { activate: 2, send_back: None }));
        // Already the bottom-most: nothing to send back; reverse takes the one above it.
        assert_eq!(cycle_plan(3, 2, false), Some(CyclePlan { activate: 0, send_back: None }));
        assert_eq!(cycle_plan(3, 2, true), Some(CyclePlan { activate: 1, send_back: None }));
        assert_eq!(cycle_plan(2, 1, true), Some(CyclePlan { activate: 0, send_back: None }));
    }

    #[test]
    fn always_on_top_windows_stay_out_of_the_ring() {
        // k10: A is pinned always on top; B has the focus. Before, presses alternated C and B.
        let (mut z, mut fg) = (vec!['A', 'B', 'C', 'D'], 'B');
        let forward: String = (0..6).map(|_| press_ring(&mut z, &['A'], &mut fg, false)).collect();
        assert_eq!(forward, "CDBCDB", "every other window in turn");
        assert_eq!(z, ['A', 'B', 'C', 'D']);
        let reverse: String = (0..6).map(|_| press_ring(&mut z, &['A'], &mut fg, true)).collect();
        assert_eq!(reverse, "DCBDCB");
        // With the pinned window focused, the focus is outside the ring.
        assert_eq!(current_index(&['B', 'C'], &['A'], 'A'), None);
    }

    #[test]
    fn from_an_always_on_top_window_the_app_s_other_windows_come_forward() {
        // Second review, k2: P is pinned and has the focus.
        let (mut z, mut fg) = (vec!['P', 'A'], 'P');
        assert_eq!(press_ring(&mut z, &['P'], &mut fg, false), 'A', "one other window: it comes forward");
        let (mut z, mut fg) = (vec!['P', 'A', 'B'], 'P');
        assert_eq!(press_ring(&mut z, &['P'], &mut fg, false), 'A', "forward: the most recent one");
        let (mut z, mut fg) = (vec!['P', 'A', 'B'], 'P');
        assert_eq!(press_ring(&mut z, &['P'], &mut fg, true), 'B', "reverse: the least recent one");
        assert_eq!(plan_press(1, None, false), Some(CyclePlan { activate: 0, send_back: None }));
        assert_eq!(plan_press(3, None, true), Some(CyclePlan { activate: 2, send_back: None }));
        assert_eq!(plan_press(0, None, false), None);
        assert_eq!(plan_press(1, Some(0), false), None, "the only ring window has the focus");
    }

    #[test]
    fn the_current_window_follows_the_focus() {
        assert_eq!(current_index(&['A', 'B', 'C'], &['B'], 'B'), Some(1), "the foreground window itself");
        assert_eq!(
            current_index(&['A', 'B', 'C'], &['d', 'C'], 'C'),
            Some(2),
            "the owner of a focused dialog"
        );
        // k11: W, an owned popup with its own taskbar button, has the focus; M owns it and is its
        // root owner. Planning from M (the last index) made every press land on W again.
        assert_eq!(current_index(&['W', 'M'], &['W', 'M'], 'M'), Some(0), "the focused popup, not its owner");
        assert_eq!(current_index(&['V', 'W', 'M'], &['W', 'M'], 'M'), Some(1), "the second of two popups");
        assert_eq!(current_index(&['A', 'B'], &['x'], 'B'), Some(1), "else the root owner");
        assert_eq!(current_index(&['A', 'B'], &['x', 'y'], 'z'), None, "else the focus is outside the ring");
        assert_eq!(current_index::<char>(&[], &['x'], 'x'), None);
    }

    #[test]
    fn an_open_dialog_gets_the_focus_unless_it_has_its_own_turn() {
        assert_eq!(pick_focus('M', Some('d'), false, true), 'd', "a dialog, as the taskbar does");
        assert_eq!(pick_focus('M', Some('d'), false, false), 'd', "a modal dialog");
        assert_eq!(pick_focus('M', None, false, true), 'M', "no usable popup");
        assert_eq!(pick_focus('M', Some('W'), true, true), 'M', "a ring window gets its own turn");
        assert_eq!(pick_focus('M', Some('W'), true, false), 'W', "unless it is modal (M is disabled)");
    }

    #[test]
    fn foreground_goes_last() {
        assert_eq!(foreground_last(&[1, 2, 3, 4], 2), [1, 3, 4, 2]);
        assert_eq!(foreground_last(&[1, 2, 3, 4], 1), [2, 3, 4, 1]);
        assert_eq!(foreground_last(&[1, 2, 3], 9), [1, 2, 3], "foreground not an app window");
        assert!(foreground_last(&[], 1).is_empty());
    }

    #[test]
    fn the_taskbar_style_rules() {
        assert!(switchable(0x0020_0100, false), "a normal window");
        assert!(!switchable(0x0828_0028, false), "k6/k12: an overlay (no-activate, topmost, layered)");
        assert!(switchable(WS_EX_NOACTIVATE | WS_EX_APPWINDOW, false), "no-activate with a taskbar button");
        assert!(!switchable(0, true), "owned");
        assert!(switchable(WS_EX_APPWINDOW, true), "owned with a taskbar button");
        assert!(!switchable(WS_EX_TOOLWINDOW, false), "a tool window");
        assert!(!switchable(WS_EX_TOOLWINDOW | WS_EX_APPWINDOW, false), "a tool window never");
    }

    #[test]
    fn window_classes() {
        for class in ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "progman"] {
            assert_eq!(classify(class), Class::DesktopOrTaskbar, "{class}");
        }
        assert_eq!(classify("CabinetWClass"), Class::Folder);
        assert_eq!(classify("cabinetwclass"), Class::Folder);
        assert_eq!(classify("ConsoleWindowClass"), Class::Console);
        for class in ["Chrome_WidgetWin_1", "ApplicationFrameWindow", "OperationStatusWindow", "#32770", ""] {
            assert_eq!(classify(class), Class::Other, "{class}");
        }
    }

    #[test]
    fn same_exe_and_same_app_id_is_one_app() {
        let edge = id("MSEdge");
        let root = facts(EDGE, Class::Other, &edge);
        assert_eq!(reach(&root), Reach::App);
        assert!(same_app(Reach::App, &root, &facts(EDGE, Class::Other, &id("MSEdge"))));
        assert!(!same_app(Reach::App, &root, &facts(CHROME, Class::Other, &id("MSEdge"))), "another exe");
        let unset = AppId::Unset;
        let root = facts(NOTEPAD, Class::Other, &unset);
        assert_eq!(reach(&root), Reach::App);
        assert!(
            same_app(Reach::App, &root, &facts(NOTEPAD, Class::Other, &AppId::Unset)),
            "neither has an id"
        );
        assert!(!same_app(Reach::App, &root, &facts(CALC, Class::Other, &AppId::Unset)), "another exe");
    }

    #[test]
    fn an_installed_web_app_is_its_own_app() {
        // k1: Edge hosts the Toggl Focus PWA in the browser's own process.
        let (browser, pwa) = (id("MSEdge"), id("focus.toggl.com-417EE0CF_eb5srrtkq2w3a!App"));
        let (in_browser, in_pwa) = (facts(EDGE, Class::Other, &browser), facts(EDGE, Class::Other, &pwa));
        assert_eq!(reach(&in_pwa), Reach::App);
        assert!(!same_app(Reach::App, &in_pwa, &in_browser), "⌘Q in the PWA leaves the browser alone");
        assert!(!same_app(Reach::App, &in_browser, &in_pwa), "⌘Q in the browser leaves the PWA alone");
        assert!(same_app(Reach::App, &in_pwa, &facts(EDGE, Class::Other, &pwa.clone())), "the PWA's windows");
        assert!(same_app(Reach::App, &in_browser, &facts(EDGE, Class::Other, &browser.clone())));
        // Chrome profiles carry their own taskbar ids too.
        let profile = id("Chrome.UserData.Profile2");
        assert!(!same_app(
            Reach::App,
            &facts(CHROME, Class::Other, &id("Chrome")),
            &facts(CHROME, Class::Other, &profile)
        ));
    }

    #[test]
    fn a_missing_app_id_matches_only_a_missing_one() {
        let (some, unset) = (id("Chrome"), AppId::Unset);
        assert!(!same_app(
            Reach::App,
            &facts(CHROME, Class::Other, &unset),
            &facts(CHROME, Class::Other, &some)
        ));
        assert!(!same_app(
            Reach::App,
            &facts(CHROME, Class::Other, &some),
            &facts(CHROME, Class::Other, &unset)
        ));
        assert!(AppId::Unset.same(&AppId::Unset));
    }

    #[test]
    fn an_unreadable_app_id_matches_nothing() {
        let (unreadable, unset) = (AppId::Unreadable, AppId::Unset);
        let root = facts(NOTEPAD, Class::Other, &unreadable);
        assert_eq!(reach(&root), Reach::RootOnly, "the front window alone");
        for reach in [Reach::App, Reach::Folders] {
            let w = facts(NOTEPAD, Class::Other, &unreadable);
            assert!(!same_app(reach, &root, &w), "{reach:?}: not even another unreadable id");
            assert!(!same_app(reach, &facts(NOTEPAD, Class::Other, &unset), &w), "{reach:?}");
        }
        assert!(!AppId::Unreadable.same(&AppId::Unreadable));
        assert!(!AppId::Unreadable.same(&AppId::Unset));
    }

    #[test]
    fn uwp_frames_group_by_app_id() {
        let settings =
            id("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel");
        let calculator = id("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        let root = facts(AFH, Class::Other, &settings);
        assert_eq!(reach(&root), Reach::App);
        assert!(
            same_app(Reach::App, &root, &facts(AFH, Class::Other, &settings.clone())),
            "another Settings frame"
        );
        assert!(!same_app(Reach::App, &root, &facts(AFH, Class::Other, &calculator)), "another UWP app");
        assert!(!same_app(Reach::App, &root, &facts(AFH, Class::Other, &AppId::Unset)));
        assert_eq!(
            reach(&facts(AFH, Class::Other, &AppId::Unset)),
            Reach::RootOnly,
            "no id: the frame alone"
        );
        assert_eq!(reach(&facts(AFH, Class::Other, &AppId::Unreadable)), Reach::RootOnly);
    }

    #[test]
    fn file_explorer_folder_windows_are_one_app_like_finder() {
        let unset = AppId::Unset;
        let root = facts(EXPLORER_PATH, Class::Folder, &unset);
        assert_eq!(reach(&root), Reach::Folders);
        assert!(same_app(Reach::Folders, &root, &facts(EXPLORER_PATH, Class::Folder, &AppId::Unset)));
        for class in [Class::Other, Class::DesktopOrTaskbar, Class::Console] {
            let w = facts(EXPLORER_PATH, class, &unset);
            assert!(
                !same_app(Reach::Folders, &root, &w),
                "{class:?}: never a dialog, the desktop or a taskbar"
            );
        }
        let panel = id("Microsoft.Windows.ControlPanel");
        assert!(!same_app(Reach::Folders, &root, &facts(EXPLORER_PATH, Class::Folder, &panel)), "its own id");
        assert!(!same_app(Reach::Folders, &root, &facts(r"c:\tools\explorer.exe", Class::Folder, &unset)));
    }

    #[test]
    fn other_explorer_windows_and_shell_surfaces_are_no_app() {
        // k5: copy progress, conflict, Properties and Run dialogs; the desktop and the taskbars.
        for class in [Class::Other, Class::DesktopOrTaskbar] {
            assert_eq!(reach(&facts(EXPLORER_PATH, class, &AppId::Unset)), Reach::Shell, "{class:?}");
        }
        for exe in SHELL_SURFACES {
            let path = format!(r"c:\windows\systemapps\shell\{exe}");
            assert_eq!(reach(&facts(&path, Class::Other, &AppId::Unset)), Reach::Shell, "{exe}");
        }
        assert!(!same_app(
            Reach::Shell,
            &facts(EXPLORER_PATH, Class::Other, &AppId::Unset),
            &facts(EXPLORER_PATH, Class::Other, &AppId::Unset)
        ));
    }

    #[test]
    fn console_windows_stand_alone() {
        let unset = AppId::Unset;
        assert_eq!(reach(&facts(CMD, Class::Console, &unset)), Reach::Console);
        assert_eq!(reach(&facts(r"c:\windows\system32\conhost.exe", Class::Other, &unset)), Reach::Console);
        assert_eq!(
            reach(&facts(r"c:\program files\wt\openconsole.exe", Class::Other, &unset)),
            Reach::Console
        );
        assert_eq!(
            reach(&Facts { exe: None, class: Class::Console, app_id: &unset }),
            Reach::Console,
            "exe unread"
        );
        assert!(!same_app(
            Reach::Console,
            &facts(CMD, Class::Console, &unset),
            &facts(CMD, Class::Console, &unset)
        ));
        // A console window never joins another window's app, even one of the same exe.
        let tool = r"c:\tools\tool.exe";
        let root = facts(tool, Class::Other, &unset);
        assert!(!same_app(Reach::App, &root, &facts(tool, Class::Console, &AppId::Unset)));
    }

    #[test]
    fn shared_hosts_are_the_front_window_alone() {
        for exe in [
            "mmc.exe",
            "rundll32.exe",
            "dllhost.exe",
            "msiexec.exe",
            "dwm.exe",
            "java.exe",
            "javaw.exe",
            "python.exe",
            "pythonw.exe",
            "py.exe",
            "pyw.exe",
            "wscript.exe",
            "cscript.exe",
            "msedgewebview2.exe",
            "MMC.EXE",
        ] {
            let path = format!(r"c:\windows\system32\{exe}");
            assert_eq!(reach(&facts(&path, Class::Other, &AppId::Unset)), Reach::RootOnly, "{exe}");
            assert_eq!(
                reach(&facts(&path, Class::Other, &id("some.app"))),
                Reach::RootOnly,
                "{exe} with an id"
            );
        }
        assert_eq!(reach(&Facts { exe: None, class: Class::Other, app_id: &AppId::Unset }), Reach::RootOnly);
        assert!(is_shared_host(exe_base_name(r"c:\windows\explorer.exe")));
        assert!(is_shared_host(exe_base_name(r"C:\Windows\System32\ApplicationFrameHost.exe")));
        assert!(!is_shared_host(exe_base_name(r"c:\program files\google\chrome\application\chrome.exe")));
        assert!(!is_shared_host(exe_base_name(r"c:\tools\explorer.exe.bak")));
        assert_eq!(exe_base_name("notepad.exe"), "notepad.exe");
        assert_eq!(exe_base_name("c:/apps/code.exe"), "code.exe");
    }

    #[test]
    fn what_each_reach_refuses() {
        use AppOp::*;
        for op in [Quit, CloseWindows, Hide, HideOthers, MinimizeWindows, CycleWindows { reverse: false }] {
            assert_eq!(refusal(op, Reach::App), None, "{op:?}");
            assert_eq!(refusal(op, Reach::RootOnly), None, "{op:?}");
            assert_eq!(refusal(op, Reach::Shell).is_none(), op == HideOthers, "{op:?}");
            assert_eq!(refusal(op, Reach::Folders).is_none(), op != Quit, "{op:?}: Finder has no Quit");
            assert_eq!(refusal(op, Reach::Console).is_none(), !matches!(op, Quit | CloseWindows), "{op:?}");
        }
        assert!(refusal(CycleWindows { reverse: true }, Reach::Shell).is_some());
    }

    #[test]
    fn op_names_are_the_builtin_names() {
        assert_eq!(op_name(AppOp::Quit), "quit_app");
        assert_eq!(op_name(AppOp::CloseWindows), "close_app_windows");
        assert_eq!(op_name(AppOp::Hide), "hide_app");
        assert_eq!(op_name(AppOp::HideOthers), "hide_others");
        assert_eq!(op_name(AppOp::MinimizeWindows), "minimize_app_windows");
        assert_eq!(op_name(AppOp::CycleWindows { reverse: false }), "cycle_app_windows");
    }
}
