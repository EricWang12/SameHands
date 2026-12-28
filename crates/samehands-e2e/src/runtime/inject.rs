//! Tagged injection: send the keys a real keyboard would deliver under the active Scancode Map,
//! each stamped with [`E2E_TAG`] so the e2e daemon treats them as physical input, one event at a
//! time with a short delay so the daemon's hook and injector stay in order.

use samehands_core::marker::E2E_TAG;
use samehands_core::{EngineConfig, Key};
use samehands_testkit::os_key_for;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
};

/// Inject one physical key event. `physical` is a logical key (as the user's keyboard has it); it is
/// mapped through the compiled below-hook map to the scan the hardware would actually deliver, which
/// is what the e2e daemon's hook expects to see.
pub fn phys(cfg: &EngineConfig, physical: Key, up: bool) {
    let os = os_key_for(cfg, physical);
    let mut flags = 0u32;
    if os.is_extended() {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: os.vk() as u16,
                wScan: (os.scan() & 0xFF) as u16,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: E2E_TAG as usize,
            },
        },
    };
    // SAFETY: one valid INPUT structure of the declared size.
    unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    super::winutil::pump_messages(12);
}

/// Inject a down then up for one physical key (a tap), with the inter-event delay on each.
pub fn tap(cfg: &EngineConfig, physical: Key) {
    phys(cfg, physical, false);
    phys(cfg, physical, true);
}
