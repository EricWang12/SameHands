//! A few things have to wait, such as a key for a menu that is still opening, and nothing may overtake
//! them. Pure.

use crate::event::Raw;
use crate::translate::Out;
use std::collections::VecDeque;

#[derive(Default)]
pub struct Line {
    waiting: VecDeque<Out>,
    until: u64,
}

impl Line {
    /// Takes in what comes of the event `raw`, and gives back what can go out now.
    pub fn go(&mut self, new: Vec<Out>, raw: Option<&Raw>, now_ms: u64) -> Vec<Out> {
        if self.waiting.is_empty() && !new.iter().any(|o| matches!(o, Out::Wait(_))) {
            return new;
        }
        // The event itself is gone when its turn comes.
        self.waiting.extend(new.into_iter().filter_map(|o| match (o, raw) {
            (Out::Same, raw) => raw.map(Raw::itself),
            (o, _) => Some(o),
        }));
        let mut out = Vec::new();
        while now_ms >= self.until {
            match self.waiting.pop_front() {
                Some(Out::Wait(ms)) => self.until = now_ms + u64::from(ms),
                Some(o) => out.push(o),
                None => break,
            }
        }
        out
    }

    /// What waits does not come any more, but a key that is down has to come up.
    pub fn end(&mut self) -> Vec<Out> {
        self.waiting.drain(..).filter(|o| matches!(o, Out::Key { down: false, .. })).collect()
    }

    /// When to ask again.
    pub fn until(&self) -> Option<u64> {
        (!self.waiting.is_empty()).then_some(self.until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Kind;

    fn key(code: u16) -> Out {
        Out::Key { code, down: true, flags: 0x100, repeats: false }
    }

    fn raw(code: u16) -> Raw {
        Raw { code, kind: Kind::Down, flags: 0x100, t_ms: 0 }
    }

    #[test]
    fn nothing_waits_without_a_reason() {
        let mut line = Line::default();
        assert_eq!(line.go(vec![Out::Same, key(1)], Some(&raw(7)), 1000), [Out::Same, key(1)]);
        assert_eq!(line.until(), None);
    }

    #[test]
    fn what_comes_later_goes_out_later() {
        let mut line = Line::default();
        assert_eq!(line.go(vec![key(1), Out::Wait(150), key(2)], Some(&raw(7)), 1000), [key(1)]);
        assert_eq!(line.until(), Some(1150));
        // The next key of the keyboard waits its turn, and by then its event is gone.
        assert_eq!(line.go(vec![Out::Same], Some(&raw(8)), 1050), []);
        assert_eq!(line.go(vec![], None, 1149), []);
        assert_eq!(line.until(), Some(1150));
        assert_eq!(line.go(vec![], None, 1150), [key(2), key(8)]);
        assert_eq!(line.until(), None);
        assert_eq!(line.go(vec![Out::Same], Some(&raw(9)), 1151), [Out::Same]);
    }

    #[test]
    fn one_wait_after_the_other() {
        let mut line = Line::default();
        let all = vec![Out::Wait(100), key(1), Out::Wait(50), key(2)];
        assert_eq!(line.go(all, None, 0), []);
        assert_eq!(line.go(vec![], None, 120), [key(1)]);
        assert_eq!(line.until(), Some(170), "it starts when it is its turn");
        assert_eq!(line.go(vec![], None, 170), [key(2)]);
    }

    /// The event of a key that comes when the wait is over, but before anybody looked.
    #[test]
    fn late_but_in_order() {
        let mut line = Line::default();
        line.go(vec![Out::Wait(100), key(1)], None, 0);
        assert_eq!(line.go(vec![Out::Same], Some(&raw(8)), 500), [key(1), key(8)]);
    }

    #[test]
    fn the_end_leaves_no_key_down() {
        let mut line = Line::default();
        let up = |code| Out::Key { code, down: false, flags: 0x100, repeats: false };
        // The first one is down while the others wait.
        line.go(vec![key(1), Out::Wait(100), key(2), Out::Text("a".into()), up(2), up(1)], None, 0);
        assert_eq!(line.end(), [up(2), up(1)]);
        assert_eq!(line.until(), None);
        assert_eq!(line.go(vec![key(3)], None, 10), [key(3)], "and a new one starts at once");
    }
}
