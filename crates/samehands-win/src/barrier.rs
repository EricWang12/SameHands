//! The echo barrier decision (design §4.12), pure so it can be unit-tested.
//!
//! A physical event may pass natively only when every injected event emitted before it has come
//! back through our own hook (`echo_through == emitted_through`). Otherwise it is re-injected
//! behind the pending batch. Lost echoes (another hook ate them, UIPI, the secure desktop) are
//! written off once the injector has sent everything and `timeout` has passed; an injector that
//! has not caught up for 5 s is written off too, so the keyboard can never die behind it.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Every echo is back: pass natively.
    Clear,
    /// Injections are pending: re-inject behind them.
    Pending,
    /// Echoes were lost: treat as clear (and count it).
    WrittenOff,
    /// The injector is stuck: treat as clear (and report it).
    Stalled,
}

impl Verdict {
    pub fn passes(self) -> bool {
        !matches!(self, Verdict::Pending)
    }
}

pub const STALL_MS: u64 = 5_000;

/// `emitted`: last sequence number handed to the injector; `echoed`: last own echo seen;
/// `injected`/`injected_at`: what the injector has actually sent and when; `last_push`: when the
/// hook last pushed work.
pub fn verdict(
    emitted: u32,
    echoed: u32,
    injected: u32,
    injected_at: u64,
    last_push: u64,
    now: u64,
    timeout: u64,
) -> Verdict {
    if echoed == emitted {
        return Verdict::Clear;
    }
    if injected == emitted {
        if now.saturating_sub(injected_at) >= timeout { Verdict::WrittenOff } else { Verdict::Pending }
    } else if now.saturating_sub(last_push) > STALL_MS {
        Verdict::Stalled
    } else {
        Verdict::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_when_all_echoes_are_back() {
        assert_eq!(verdict(10, 10, 10, 0, 0, 5, 50), Verdict::Clear);
    }

    #[test]
    fn pending_while_injector_works_or_echoes_fly() {
        // The injector has not sent seq 10 yet.
        assert_eq!(verdict(10, 7, 8, 100, 100, 120, 50), Verdict::Pending);
        // Sent, echo not back yet, within the timeout.
        assert_eq!(verdict(10, 9, 10, 100, 100, 120, 50), Verdict::Pending);
    }

    #[test]
    fn lost_echoes_are_written_off_after_the_timeout() {
        assert_eq!(verdict(10, 9, 10, 100, 100, 150, 50), Verdict::WrittenOff);
    }

    #[test]
    fn a_long_script_wait_keeps_the_barrier_closed() {
        // The injector is sleeping inside a script (injected < emitted) for 900 ms: still pending.
        assert_eq!(verdict(40, 12, 12, 100, 100, 1000, 50), Verdict::Pending);
    }

    #[test]
    fn a_stuck_injector_never_kills_the_keyboard() {
        assert_eq!(verdict(40, 12, 12, 100, 100, 100 + STALL_MS + 1, 50), Verdict::Stalled);
        assert!(Verdict::Stalled.passes());
    }

    #[test]
    fn wrapping_sequence_numbers_compare_by_equality() {
        assert_eq!(verdict(2, 2, 2, 0, 0, 0, 50), Verdict::Clear);
        assert_eq!(verdict(1, u32::MAX, 0, 0, 0, 10, 50), Verdict::Pending);
    }
}
