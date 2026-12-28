//! Pure expectations for the `windows` suite, so the runtime only has to observe the real
//! foreground and compare against a predicted sequence.
//!
//! ⌘\` (`cycle_app_windows`) brings the next of the app's open windows forward, so repeated presses
//! visit every window in turn (A→B→C→A); ⇧⌘\` goes the other way (A→C→B→A) and undoes forward
//! presses. This mirrors `samehands_win::winops::cycle_plan`, expressed as *which* of the app's
//! windows (by its original top-to-bottom index) is foreground after each press.

/// The original index (0 = the window that started in front) that is foreground after each of
/// `presses` presses of ⌘\` (`reverse` = ⇧⌘\`), for an app with `windows` open windows. Empty when
/// there is nothing to cycle (fewer than two windows).
pub fn cycle_expected(windows: usize, presses: usize, reverse: bool) -> Vec<usize> {
    if windows < 2 {
        return Vec::new();
    }
    (1..=presses)
        .map(|p| {
            let step = p % windows;
            if reverse { (windows - step) % windows } else { step }
        })
        .collect()
}

/// After ⌘H / ⌥⌘M (minimize the app's windows), every one of the app's `windows` windows should be
/// minimized.
pub fn all_minimized(windows: usize) -> usize {
    windows
}

/// After ⌥⌘H (hide others), the app's own windows stay, and the `others` windows of other apps are
/// minimized.
pub fn hide_others_minimized(others: usize) -> usize {
    others
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_visits_every_window_in_turn() {
        // Three windows, two full rounds: B C A B C A, i.e. indices 1 2 0 1 2 0.
        assert_eq!(cycle_expected(3, 6, false), vec![1, 2, 0, 1, 2, 0]);
        assert_eq!(cycle_expected(5, 5, false), vec![1, 2, 3, 4, 0]);
    }

    #[test]
    fn reverse_visits_every_window_backwards() {
        // Three windows: C B A C B A, i.e. 2 1 0 2 1 0.
        assert_eq!(cycle_expected(3, 6, true), vec![2, 1, 0, 2, 1, 0]);
        assert_eq!(cycle_expected(5, 5, true), vec![4, 3, 2, 1, 0]);
    }

    #[test]
    fn reverse_undoes_forward() {
        let f = cycle_expected(4, 2, false); // 1, 2
        let r = cycle_expected(4, 2, true); // 3, 2
        assert_eq!(f, vec![1, 2]);
        assert_eq!(r, vec![3, 2]);
        // After 1 forward (at index 1) then 1 reverse, you are back at index 0.
        assert_eq!(cycle_expected(4, 1, false), vec![1]);
    }

    #[test]
    fn nothing_to_cycle_for_fewer_than_two() {
        assert!(cycle_expected(0, 3, false).is_empty());
        assert!(cycle_expected(1, 3, false).is_empty());
        assert!(cycle_expected(1, 3, true).is_empty());
    }

    #[test]
    fn minimize_and_hide_others_counts() {
        assert_eq!(all_minimized(3), 3);
        assert_eq!(hide_others_minimized(2), 2);
    }
}
