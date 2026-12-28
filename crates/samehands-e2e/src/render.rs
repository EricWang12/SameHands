//! Turn the recorder's raw events into the testkit's stream notation so they can be compared with
//! the engine's prediction, and strip the tokens that never appear as input events.
//!
//! Notation (same as `samehands_testkit`): `=X` passed through, `+X↓` / `-X↑` injected by Same Hands,
//! `Mask` a mask tap, `U↓` / `U↑` an injected Unicode unit. A physical event Same Hands re-injected
//! behind its own injections (the echo barrier) counts as passed through, exactly as the OS sees it.

use samehands_core::marker::{Marker, flags, is_e2e_tag};
use samehands_core::normalize::{KbdRaw, is_phantom, llkhf, os_key_of};
use samehands_testkit::short;

/// One keyboard event the recorder captured, exactly as the low-level hook reported it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub vk: u32,
    /// Low byte of the scan code (the extended bit is in `flags`).
    pub scan: u32,
    /// `KBDLLHOOKSTRUCT.flags` (see [`llkhf`]).
    pub flags: u32,
    pub extra: u64,
}

impl Recorded {
    fn up(&self) -> bool {
        self.flags & llkhf::UP != 0
    }
    fn arrow(&self) -> &'static str {
        if self.up() { "↑" } else { "↓" }
    }
}

/// Render one recorded event as a stream token, or `None` to drop it (the up half of a mask tap, a
/// phantom).
pub fn render_event(ev: &Recorded) -> Option<String> {
    let marker = Marker::decode(ev.extra);
    // Same Hands' mask tap is a down+up pair; the engine notation shows one `Mask` per pair.
    if let Some(m) = marker
        && m.flags & flags::MASK != 0
    {
        return if ev.up() { None } else { Some("Mask".into()) };
    }
    // Our injected Unicode unit comes through the hook as a packet (vk 0 or VK_PACKET) with our tag.
    if marker.is_some() && (ev.vk == 0 || ev.vk == 0xE7) {
        return Some(if ev.up() { "U↑".into() } else { "U↓".into() });
    }
    let raw = KbdRaw { vk: ev.vk, scan: ev.scan, flags: ev.flags, extra: ev.extra, t_ms: 0 };
    if is_phantom(&raw) {
        return None;
    }
    let name = os_key_of(&raw).map(short).unwrap_or_else(|| "?".into());
    let passthrough = is_e2e_tag(ev.extra) || marker.is_some_and(|m| m.flags & flags::REINJECT != 0);
    Some(if passthrough {
        format!("={name}{}", ev.arrow())
    } else if marker.is_some() {
        if ev.up() { format!("-{name}↑") } else { format!("+{name}↓") }
    } else {
        // Unmarked and untagged: something the OS saw that Same Hands passed; render as native.
        format!("={name}{}", ev.arrow())
    })
}

/// Render a whole recorded stream.
pub fn render_stream(events: &[Recorded]) -> String {
    events.iter().filter_map(render_event).collect::<Vec<_>>().join(" ")
}

/// Drop the tokens that are not visible as input events — `Call(...)` (balanced parens, may contain
/// spaces) and a bare `Notify` — from an expected stream, and collapse the whitespace. The driver
/// verifies those side effects separately.
pub fn strip_invisible(expected: &str) -> String {
    let s: Vec<char> = expected.chars().collect();
    let call: Vec<char> = "Call(".chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(call.as_slice()) {
            // Skip through the matching close paren (the '(' is at i + 4).
            let mut depth = 0i32;
            let mut j = i + call.len();
            while j < s.len() {
                match s[j] {
                    '(' => depth += 1,
                    ')' => {
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
                j += 1;
            }
            i = j;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out.split_whitespace().filter(|t| *t != "Notify").collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_core::marker::{Marker, flags};

    const EXT: u32 = llkhf::EXTENDED;
    const INJ: u32 = llkhf::INJECTED;
    const UP: u32 = llkhf::UP;

    fn mk(flags_: u8, seq: u32) -> u64 {
        Marker { flags: flags_, nonce: 5, seq }.encode()
    }

    #[test]
    fn tagged_event_is_passed_through() {
        let ev = Recorded { vk: 0xA3, scan: 0x1D, flags: EXT, extra: samehands_core::marker::E2E_TAG };
        assert_eq!(render_event(&ev).as_deref(), Some("=RCtrl↓"));
        let up = Recorded { flags: EXT | UP, ..ev };
        assert_eq!(render_event(&up).as_deref(), Some("=RCtrl↑"));
    }

    #[test]
    fn samehands_injection_renders_plus_minus() {
        let down = Recorded { vk: 0x24, scan: 0x47, flags: EXT | INJ, extra: mk(0, 7) };
        assert_eq!(render_event(&down).as_deref(), Some("+Home↓"));
        let up = Recorded { flags: EXT | INJ | UP, ..down };
        assert_eq!(render_event(&up).as_deref(), Some("-Home↑"));
    }

    #[test]
    fn reinjected_physical_event_counts_as_passed_through() {
        let ev = Recorded { vk: 0xA0, scan: 0x2A, flags: INJ, extra: mk(flags::REINJECT, 3) };
        assert_eq!(render_event(&ev).as_deref(), Some("=LShift↓"));
    }

    #[test]
    fn mask_pair_is_one_token() {
        let down = Recorded { vk: 0xE8, scan: 0, flags: INJ, extra: mk(flags::MASK, 1) };
        let up = Recorded { flags: INJ | UP, ..down };
        assert_eq!(render_event(&down).as_deref(), Some("Mask"));
        assert_eq!(render_event(&up), None);
        assert_eq!(render_stream(&[down, up]), "Mask");
    }

    #[test]
    fn unicode_injection_renders_u() {
        let down = Recorded { vk: 0, scan: 0x41, flags: INJ, extra: mk(0, 2) };
        assert_eq!(render_event(&down).as_deref(), Some("U↓"));
        let up = Recorded { flags: INJ | UP, ..down };
        assert_eq!(render_event(&up).as_deref(), Some("U↑"));
    }

    #[test]
    fn phantoms_are_dropped() {
        // AltGr's synthetic LCtrl (scan bit 0x200) and an extended fake shift.
        assert_eq!(render_event(&Recorded { vk: 0xA2, scan: 0x21D, flags: 0, extra: 0 }), None);
        assert_eq!(render_event(&Recorded { vk: 0xA0, scan: 0x2A, flags: EXT, extra: 0 }), None);
        // The right Shift has the extended flag too, and is real.
        let right = Recorded { vk: 0xA1, scan: 0x36, flags: EXT, extra: 0 };
        assert_eq!(render_event(&right).as_deref(), Some("=RShift↓"));
    }

    #[test]
    fn renders_a_whole_cmd_c_stream() {
        // What the recorder would capture for ⌘C: the driver's tagged RCtrl and C pass through.
        let evs = [
            Recorded { vk: 0xA3, scan: 0x1D, flags: EXT, extra: samehands_core::marker::E2E_TAG },
            Recorded { vk: 0x43, scan: 0x2E, flags: 0, extra: samehands_core::marker::E2E_TAG },
            Recorded { vk: 0x43, scan: 0x2E, flags: UP, extra: samehands_core::marker::E2E_TAG },
            Recorded { vk: 0xA3, scan: 0x1D, flags: EXT | UP, extra: samehands_core::marker::E2E_TAG },
        ];
        assert_eq!(render_stream(&evs), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
    }

    #[test]
    fn strip_invisible_removes_calls_and_notify() {
        assert_eq!(strip_invisible("=RCtrl↓ =RCtrl↑"), "=RCtrl↓ =RCtrl↑");
        assert_eq!(
            strip_invisible("=RCtrl↓ Call(App(CycleWindows { reverse: false })) =RCtrl↑"),
            "=RCtrl↓ =RCtrl↑"
        );
        assert_eq!(
            strip_invisible("=LCtrl↓ =RCtrl↓ =RCtrl↑ =LCtrl↑ Call(Lock)"),
            "=LCtrl↓ =RCtrl↓ =RCtrl↑ =LCtrl↑"
        );
        assert_eq!(strip_invisible("Call(EnsureNumLock)"), "");
        assert_eq!(strip_invisible("+Sleep↓ Notify -Sleep↑"), "+Sleep↓ -Sleep↑");
        // Nested parens in a Call are matched fully.
        assert_eq!(strip_invisible("a Call(Syscommand(Minimize)) Mask b"), "a Mask b");
    }
}
