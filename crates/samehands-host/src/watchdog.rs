//! Telling a thread that hangs from one that had no chance to run (design §4.16).
//!
//! The clock cannot tell: it goes on while the PC sleeps and while the program is held, when nobody
//! runs. Right after that every sign of life is old, and nothing is wrong. So whoever watches counts
//! its own looks, which stop and go on together with the thread it watches.

/// Counts the looks in a row that found no new sign of life.
#[derive(Debug, Default)]
pub struct Silence {
    sign: u64,
    looks: u32,
}

impl Silence {
    /// One look, to be taken at regular intervals. `sign` changes with every sign of life.
    pub fn look(&mut self, sign: u64) -> u32 {
        self.looks = if sign == self.sign { self.looks.saturating_add(1) } else { 0 };
        self.sign = sign;
        self.looks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;

    /// A thread that is asked at every look and answers before the next one, until it hangs. Returns
    /// the look that finds ten without an answer. `clock`: how far the PC's clock, whose readings the
    /// answers carry, goes on before each look.
    fn found(looks: u32, hangs_at: u32, clock: impl Fn(u32) -> u64) -> Option<u32> {
        let mut silence = Silence::default();
        let (mut now, mut answered) = (1_000, 1_000);
        (0..looks).find(|look| {
            now += clock(*look);
            let silent = silence.look(answered) >= 10;
            if *look < hangs_at {
                answered = now;
            }
            silent
        })
    }

    #[test]
    fn a_thread_that_hangs_is_found() {
        assert_eq!(found(100, 40, |_| 500), Some(50));
    }

    #[test]
    fn a_thread_that_never_answers_is_found() {
        assert_eq!(found(100, 0, |_| 500), Some(10));
    }

    #[test]
    fn a_thread_that_answers_is_left_alone() {
        assert_eq!(found(10_000, u32::MAX, |_| 500), None);
    }

    /// The clock goes on while the PC sleeps, but nobody could answer.
    #[test]
    fn a_pc_that_slept_is_no_silence() {
        assert_eq!(found(100, u32::MAX, |look| if look == 60 { 10 * HOUR } else { 500 }), None);
    }

    /// The looks before and after a sleep still add up.
    #[test]
    fn a_thread_that_hangs_around_a_sleep_is_found_all_the_same() {
        assert_eq!(found(100, 40, |look| if look == 45 { 10 * HOUR } else { 500 }), Some(50));
    }
}
