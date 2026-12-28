//! Which control of the app in front has the keyboard (design §4.13): it tells the terminal in an
//! editor from the rest of the editor's window. Only apps with a rule for one of their controls
//! are asked, and the one the user clicks into to add a terminal ([`crate::front`]), through UI
//! Automation (Windows' accessibility interface), and only for the control's class name, never for
//! its text. An app may take its time to answer, so the questions are asked on a thread of their
//! own, started with the first one.

use crate::util::{ComApartment, from_wide};
use samehands_core::context::{AppFacts, AppResolver};
use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use windows_sys::Win32::Foundation::{SysFreeString, SysStringLen, VARIANT_TRUE};
use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_sys::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL};
use windows_sys::Win32::UI::Accessibility::{TreeScope_Subtree, UIA_HasKeyboardFocusPropertyId};
use windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
use windows_sys::core::{BSTR, GUID, HRESULT, IUnknown_Vtbl};

/// Which control of `window` has the keyboard? `pid`: the window's process.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Question {
    pub window: isize,
    pub pid: u32,
}

/// The control's class name as the app reports it: for web content the names of the element's
/// classes, separated by spaces.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Answer {
    pub window: isize,
    pub class: String,
}

/// The app in front, and what its control with the keyboard is as far as known.
#[derive(Default)]
pub struct Front {
    window: isize,
    pub facts: AppFacts,
    /// A rule depends on the control.
    asks: bool,
    /// Windows that had an answer, the latest last: what they were is the first guess when they
    /// come back.
    known: Vec<Answer>,
}

const KNOWN: usize = 32;

impl Front {
    /// `window` came to the front. Returns whether its app is to be asked.
    pub fn show(&mut self, window: isize, facts: AppFacts, resolver: &AppResolver) -> bool {
        self.asks = resolver.reads_focus(&facts);
        (self.window, self.facts) = (window, facts);
        if self.asks
            && let Some(a) = self.known.iter().find(|a| a.window == window)
        {
            self.facts.focus_class.clone_from(&a.class);
        }
        self.asks
    }

    /// An app answered. Returns whether that is news about the window in front.
    pub fn learn(&mut self, a: Answer) -> bool {
        let news = self.asks && a.window == self.window && a.class != self.facts.focus_class;
        if news {
            self.facts.focus_class.clone_from(&a.class);
        }
        self.known.retain(|k| k.window != a.window);
        if self.known.len() == KNOWN {
            self.known.remove(0);
        }
        self.known.push(a);
        news
    }
}

/// Asks apps on a thread of its own.
pub struct Reader {
    ask: Sender<Question>,
    pub answers: Receiver<Answer>,
}

impl Reader {
    /// Every answer posts `message` to the thread `wake`.
    pub fn start(wake: u32, message: u32) -> Reader {
        let ((ask, asked), (tell, answers)) = (channel(), channel());
        let spawned = std::thread::Builder::new().name("ku-focus".into()).spawn(move || {
            let _com = ComApartment::join();
            let Some(uia) = Uia::new() else {
                crate::log_warn!(
                    "UI Automation is not available: terminals inside other apps get the app's own rules"
                );
                return;
            };
            serve(
                &asked,
                Duration::from_millis(150),
                |q| uia.class_with_focus(q),
                |a| {
                    let _ = tell.send(a);
                    // SAFETY: posting a message to a thread id; harmless if the thread is gone.
                    unsafe { PostThreadMessageW(wake, message, 0, 0) };
                },
            );
        });
        if let Err(e) = spawned {
            crate::log_warn!("starting the focus thread failed: {e}");
        }
        Reader { ask, answers }
    }

    pub fn ask(&self, q: Question) {
        let _ = self.ask.send(q);
    }
}

/// How often an app is asked that cannot say: Electron apps start reporting a moment after the
/// first question they ever get.
const TRIES: usize = 8;

/// Put questions to `look` until nobody asks any more. Only the newest counts, also over one that is
/// to be asked again after `pause`.
fn serve(
    asked: &Receiver<Question>,
    pause: Duration,
    mut look: impl FnMut(Question) -> Option<String>,
    mut tell: impl FnMut(Answer),
) {
    while let Ok(mut q) = asked.recv() {
        let mut tries = TRIES;
        while tries > 0 {
            if let Some(newer) = asked.try_iter().last() {
                (q, tries) = (newer, TRIES);
            }
            if let Some(class) = look(q) {
                tell(Answer { window: q.window, class });
                break;
            }
            tries -= 1;
            if tries > 0 {
                match asked.recv_timeout(pause) {
                    Ok(newer) => (q, tries) = (newer, TRIES),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------
// UI Automation (UIAutomationClient.h). windows-sys has no COM interfaces, so the method tables are
// written out here as far as they are used; the numbers count the methods in between.
// ------------------------------------------------------------------------------------------------

/// `CLSID_CUIAutomation8`
const CUIAUTOMATION8: GUID = GUID::from_u128(0xe22ad333_b25f_460c_83d0_0581107395c9);
/// `IID_IUIAutomation2`
const IUIAUTOMATION2: GUID = GUID::from_u128(0x34723aff_0c9d_49d0_9896_7ab52df8cd8a);
/// An app that hangs does not keep the thread for long.
const TIMEOUT_MS: u32 = 1000;
/// Class names are short; a web page may put anything there.
const MAX_CLASS: usize = 4096;

/// `IUIAutomation2`
#[repr(C)]
struct ClientVtbl {
    base: IUnknown_Vtbl,
    _3: [usize; 3],
    element_from_handle: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    _7: usize,
    get_focused_element: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    _9: [usize; 14],
    create_property_condition:
        unsafe extern "system" fn(*mut c_void, i32, VARIANT, *mut *mut c_void) -> HRESULT,
    _24: [usize; 37],
    put_connection_timeout: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    _62: usize,
    put_transaction_timeout: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
}

/// `IUIAutomationElement`
#[repr(C)]
struct ElementVtbl {
    base: IUnknown_Vtbl,
    _3: [usize; 2],
    find_first: unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut *mut c_void) -> HRESULT,
    _6: [usize; 14],
    get_current_process_id: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    _21: [usize; 9],
    get_current_class_name: GetText,
    _31: [usize; 9],
    get_current_framework_id: GetText,
}

type GetText = unsafe extern "system" fn(*mut c_void, *mut BSTR) -> HRESULT;

const _: () = {
    const SLOT: usize = size_of::<usize>();
    assert!(std::mem::offset_of!(ClientVtbl, element_from_handle) == 6 * SLOT);
    assert!(std::mem::offset_of!(ClientVtbl, get_focused_element) == 8 * SLOT);
    assert!(std::mem::offset_of!(ClientVtbl, create_property_condition) == 23 * SLOT);
    assert!(std::mem::offset_of!(ClientVtbl, put_connection_timeout) == 61 * SLOT);
    assert!(std::mem::offset_of!(ClientVtbl, put_transaction_timeout) == 63 * SLOT);
    assert!(std::mem::offset_of!(ElementVtbl, find_first) == 5 * SLOT);
    assert!(std::mem::offset_of!(ElementVtbl, get_current_process_id) == 20 * SLOT);
    assert!(std::mem::offset_of!(ElementVtbl, get_current_class_name) == 30 * SLOT);
    assert!(std::mem::offset_of!(ElementVtbl, get_current_framework_id) == 40 * SLOT);
};

/// One owned reference to a COM object whose method table is a `V`, released on drop. `V` is
/// `#[repr(C)]` and starts with IUnknown's methods.
struct Com<V>(NonNull<*const V>);

impl<V> Com<V> {
    /// What a method stored through its last argument.
    ///
    /// # Safety
    /// `object` is null or a reference this value may own, to an object with the interface of `V`.
    unsafe fn owned(hr: HRESULT, object: *mut c_void) -> Option<Self> {
        let object = NonNull::new(object.cast()).map(Self)?;
        (hr >= 0).then_some(object)
    }

    fn methods(&self) -> &V {
        // SAFETY: a COM object starts with the pointer to its method table, which is there for as
        // long as the object, and this value holds a reference to it.
        unsafe { &**self.0.as_ptr() }
    }

    fn this(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
}

impl<V> Drop for Com<V> {
    fn drop(&mut self) {
        // SAFETY: every `V` starts with IUnknown's methods.
        let base = unsafe { &**self.0.as_ptr().cast::<*const IUnknown_Vtbl>() };
        // SAFETY: gives back the one reference this value owns, once.
        unsafe { (base.Release)(self.this()) };
    }
}

pub(crate) struct Uia {
    client: Com<ClientVtbl>,
    /// Matches the element that has the keyboard.
    has_keyboard: Com<IUnknown_Vtbl>,
}

impl Uia {
    /// On a thread that joined COM.
    pub(crate) fn new() -> Option<Uia> {
        // The first connection sets UI Automation up in this process. Another thread that connects
        // in the meantime gets an error from Windows.
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let mut p = null_mut();
        // SAFETY: valid class and interface ids and out pointer; the calling thread joined COM.
        let hr = unsafe {
            CoCreateInstance(&CUIAUTOMATION8, null_mut(), CLSCTX_INPROC_SERVER, &IUIAUTOMATION2, &mut p)
        };
        // SAFETY: on success `p` is our reference to an IUIAutomation2.
        let client: Com<ClientVtbl> = unsafe { Com::owned(hr, p) }?;
        let m = client.methods();
        // SAFETY: plain setters of a live object. Without them only a hung app would hold us longer.
        unsafe {
            (m.put_connection_timeout)(client.this(), TIMEOUT_MS);
            (m.put_transaction_timeout)(client.this(), TIMEOUT_MS);
        }
        let yes = VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: VARIANT_0_0 {
                    vt: VT_BOOL,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 { boolVal: VARIANT_TRUE },
                },
            },
        };
        let mut p = null_mut();
        // SAFETY: a live object, a BOOL for a BOOL property and a valid out pointer.
        let hr = unsafe {
            (m.create_property_condition)(client.this(), UIA_HasKeyboardFocusPropertyId, yes, &mut p)
        };
        // SAFETY: on success `p` is our reference to the condition, used only as an argument.
        let has_keyboard = unsafe { Com::owned(hr, p) }?;
        Some(Uia { client, has_keyboard })
    }

    /// `None`: the app cannot say (yet).
    fn class_with_focus(&self, q: Question) -> Option<String> {
        class_of(&self.with_focus(q)?)
    }

    /// The same, and whether the control is one of a web page or of an app built like one.
    pub(crate) fn control(&self, q: Question) -> Option<(String, bool)> {
        let e = self.with_focus(q)?;
        Some((class_of(&e)?, matches!(framework_of(&e)?.as_str(), "Chrome" | "Gecko")))
    }

    fn with_focus(&self, q: Question) -> Option<Com<ElementVtbl>> {
        // The control with the keyboard in the whole system; right after a switch it may still be
        // one of another app. Then the window is searched, which takes longer.
        self.focused().filter(|e| pid_of(e) == q.pid).or_else(|| self.focused_in(q.window))
    }

    fn focused(&self) -> Option<Com<ElementVtbl>> {
        let mut p = null_mut();
        // SAFETY: a live object and a valid out pointer.
        let hr = unsafe { (self.client.methods().get_focused_element)(self.client.this(), &mut p) };
        // SAFETY: on success `p` is null or our reference to an IUIAutomationElement.
        unsafe { Com::owned(hr, p) }
    }

    fn element(&self, window: isize) -> Option<Com<ElementVtbl>> {
        let mut p = null_mut();
        // SAFETY: a live object and a valid out pointer; a window that is gone is an error.
        let hr = unsafe {
            (self.client.methods().element_from_handle)(self.client.this(), window as *mut c_void, &mut p)
        };
        // SAFETY: as in `focused`.
        unsafe { Com::owned(hr, p) }
    }

    fn focused_in(&self, window: isize) -> Option<Com<ElementVtbl>> {
        let root = self.element(window)?;
        let mut p = null_mut();
        // SAFETY: live objects and a valid out pointer.
        let hr = unsafe {
            (root.methods().find_first)(root.this(), TreeScope_Subtree, self.has_keyboard.this(), &mut p)
        };
        // SAFETY: as in `focused`.
        unsafe { Com::owned(hr, p) }
    }
}

/// 0 when unknown.
fn pid_of(e: &Com<ElementVtbl>) -> u32 {
    let mut pid = 0;
    // SAFETY: a live object and a valid out pointer.
    let hr = unsafe { (e.methods().get_current_process_id)(e.this(), &mut pid) };
    if hr < 0 { 0 } else { pid as u32 }
}

fn class_of(e: &Com<ElementVtbl>) -> Option<String> {
    // SAFETY: a method of `e`.
    unsafe { text(e, e.methods().get_current_class_name) }
}

/// What the app is built with: "Win32", "Chrome" for everything that is a web page inside.
fn framework_of(e: &Com<ElementVtbl>) -> Option<String> {
    // SAFETY: a method of `e`.
    unsafe { text(e, e.methods().get_current_framework_id) }
}

/// # Safety
/// `get` is a method of `e`.
unsafe fn text(e: &Com<ElementVtbl>, get: GetText) -> Option<String> {
    let mut text: BSTR = std::ptr::null();
    // SAFETY: a live object and a valid out pointer.
    let hr = unsafe { get(e.this(), &mut text) };
    if hr < 0 {
        return None;
    }
    if text.is_null() {
        return Some(String::new());
    }
    // SAFETY: a BSTR we own, of this many UTF-16 units.
    let units = unsafe { std::slice::from_raw_parts(text, (SysStringLen(text) as usize).min(MAX_CLASS)) };
    let said = from_wide(units);
    // SAFETY: frees the string we own, once; `units` is not used any more.
    unsafe { SysFreeString(text) };
    Some(said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_core::EngineConfig;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    const TERMINAL: &str = "xterm-helper-textarea";

    fn shipped() -> Arc<EngineConfig> {
        let (facts, coexist) = Default::default();
        samehands_config::compile(&samehands_config::builtin::sources(), &facts, &coexist, 1, false).config
    }

    fn app(exe: &str) -> AppFacts {
        AppFacts { exe_name: exe.into(), window_class: "Chrome_WidgetWin_1".into(), ..Default::default() }
    }

    fn answer(window: isize, class: &str) -> Answer {
        Answer { window, class: class.into() }
    }

    fn rules<'a>(f: &Front, cfg: &'a EngineConfig) -> &'a str {
        cfg.resolver.resolve(&f.facts).3
    }

    #[test]
    fn the_terminal_in_an_editor_is_known_once_the_app_has_answered() {
        let (cfg, mut f) = (shipped(), Front::default());
        assert!(!f.show(1, app("chrome.exe"), &cfg.resolver), "nothing depends on Chrome's controls");
        assert!(f.show(2, app("cursor.exe"), &cfg.resolver));
        assert_eq!(rules(&f, &cfg), "global");
        assert!(f.learn(answer(2, TERMINAL)));
        assert_eq!(rules(&f, &cfg), "cursor-terminal");
        assert!(!f.learn(answer(2, TERMINAL)), "no news");
        // On to the editor beside it.
        assert!(f.learn(answer(2, "inputarea monaco-mouse-cursor-text")));
        assert_eq!(rules(&f, &cfg), "global");
    }

    #[test]
    fn a_window_that_comes_back_is_what_it_was_until_its_app_answers() {
        let (cfg, mut f) = (shipped(), Front::default());
        f.show(2, app("cursor.exe"), &cfg.resolver);
        f.learn(answer(2, TERMINAL));
        f.show(1, app("chrome.exe"), &cfg.resolver);
        // A late answer is about the window it was asked for, not about the one in front now.
        assert!(!f.learn(answer(2, TERMINAL)));
        assert_eq!(f.facts.focus_class, "");
        f.show(2, app("cursor.exe"), &cfg.resolver);
        assert_eq!(rules(&f, &cfg), "cursor-terminal");
        // Another window of the same app says nothing about this one.
        f.show(3, app("cursor.exe"), &cfg.resolver);
        assert_eq!(rules(&f, &cfg), "global");
    }

    #[test]
    fn windows_long_gone_are_forgotten() {
        let (cfg, mut f) = (shipped(), Front::default());
        for window in 1..1000 {
            f.show(window, app("cursor.exe"), &cfg.resolver);
            f.learn(answer(window, TERMINAL));
        }
        f.show(1, app("cursor.exe"), &cfg.resolver);
        assert_eq!(rules(&f, &cfg), "global");
        f.show(990, app("cursor.exe"), &cfg.resolver);
        assert_eq!(rules(&f, &cfg), "cursor-terminal");
    }

    /// An app that is asked beside the test, so that a missing answer fails it and does not block it.
    struct Asked {
        ask: Sender<Question>,
        told: Receiver<Answer>,
        windows: Arc<Mutex<Vec<isize>>>,
    }

    /// `look` gets the number of the question, from 1. `first`: asked before anyone listens.
    fn asked(first: &[isize], pause: Duration, look: fn(usize) -> Option<&'static str>) -> Asked {
        let ((ask, rx), (tx, told)) = (channel(), channel());
        first.iter().for_each(|w| ask.send(Question { window: *w, pid: 1 }).unwrap());
        let windows = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&windows);
        let look = move |q: Question| {
            let mut seen = seen.lock().unwrap();
            seen.push(q.window);
            look(seen.len()).map(String::from)
        };
        std::thread::spawn(move || serve(&rx, pause, look, |a| tx.send(a).unwrap()));
        Asked { ask, told, windows }
    }

    impl Asked {
        fn told(&self) -> Option<Answer> {
            self.told.recv_timeout(Duration::from_secs(5)).ok()
        }
        fn windows(&self) -> Vec<isize> {
            self.windows.lock().unwrap().clone()
        }
        /// Wait for the `n`th question, and a little for one too many.
        fn after(&self, n: usize) -> Vec<isize> {
            let end = Instant::now() + Duration::from_secs(5);
            while self.windows().len() < n && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(30));
            self.windows()
        }
    }

    const SOON: Duration = Duration::from_millis(1);

    #[test]
    fn only_the_newest_question_is_put_to_an_app() {
        let a = asked(&[1, 2, 3], SOON, |_| Some(TERMINAL));
        assert_eq!((a.told(), a.windows()), (Some(answer(3, TERMINAL)), vec![3]));
    }

    #[test]
    fn an_app_that_cannot_answer_yet_is_asked_again() {
        // Electron apps start reporting a moment after the first question ever.
        let a = asked(&[1], SOON, |n| (n == 3).then_some(TERMINAL));
        assert_eq!((a.told(), a.windows()), (Some(answer(1, TERMINAL)), vec![1, 1, 1]));
    }

    #[test]
    fn an_app_that_never_answers_is_left_in_peace() {
        let a = asked(&[1], SOON, |_| None);
        assert_eq!(a.after(TRIES), [1; TRIES]);
        // Until there is a new reason to ask.
        a.ask.send(Question { window: 1, pid: 1 }).unwrap();
        assert_eq!(a.after(2 * TRIES), [1; 2 * TRIES]);
    }

    /// The method tables above are written by hand: a wrong number would read something else.
    #[test]
    fn windows_answers_what_it_is_asked() {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
        let _com = ComApartment::join();
        let uia = Uia::new().expect("UI Automation");
        // SAFETY: no preconditions.
        let desktop = uia.element(unsafe { GetDesktopWindow() } as isize).expect("the desktop");
        assert_eq!(
            (class_of(&desktop).as_deref(), framework_of(&desktop).as_deref()),
            (Some("#32769"), Some("Win32"))
        );
    }

    /// The first connections of a process, all at the same moment.
    #[test]
    fn several_threads_can_connect_at_once() {
        let start = Arc::new(std::sync::Barrier::new(8));
        let all: Vec<_> = (0..8)
            .map(|_| {
                let start = Arc::clone(&start);
                std::thread::spawn(move || {
                    let _com = ComApartment::join();
                    start.wait();
                    Uia::new().is_some()
                })
            })
            .collect();
        let connected: Vec<bool> = all.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(connected, [true; 8]);
    }

    #[test]
    fn a_newer_question_does_not_wait_for_the_old_one() {
        let a = asked(&[1], Duration::from_secs(60), |n| (n == 2).then_some(TERMINAL));
        assert_eq!(a.after(1), [1]);
        a.ask.send(Question { window: 2, pid: 1 }).unwrap();
        assert_eq!((a.told(), a.windows()), (Some(answer(2, TERMINAL)), vec![1, 2]));
    }
}
