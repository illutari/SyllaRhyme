use std::time::{Duration, Instant};

const MAX_HISTORY_ENTRIES: usize = 500;
const COALESCE_WINDOW: Duration = Duration::from_millis(750);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySnapshot {
    pub text: String,
    pub caret_char: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Insert,
    Delete,
    Discrete,
}

/// Native, platform-independent document Undo/Redo stack with smart typing coalescing
/// and saved-revision tracking so undoing back to the saved state clears the dirty flag.
pub struct UndoHistory {
    stack: Vec<HistorySnapshot>,
    revisions: Vec<u64>,
    cursor: usize,
    next_rev: u64,
    saved_rev: u64,
    last_edit_time: Option<Instant>,
    last_edit_kind: Option<EditKind>,
}

impl UndoHistory {
    pub fn new(initial_text: String, initial_caret: usize) -> Self {
        Self {
            stack: vec![HistorySnapshot {
                text: initial_text,
                caret_char: initial_caret,
            }],
            revisions: vec![0],
            cursor: 0,
            next_rev: 1,
            saved_rev: 0,
            last_edit_time: None,
            last_edit_kind: None,
        }
    }

    pub fn reset(&mut self, text: String, caret_char: usize) {
        self.stack.clear();
        self.revisions.clear();
        let rev = self.alloc_rev();
        self.stack.push(HistorySnapshot { text, caret_char });
        self.revisions.push(rev);
        self.cursor = 0;
        self.saved_rev = rev;
        self.last_edit_time = None;
        self.last_edit_kind = None;
    }

    pub fn mark_saved(&mut self) {
        self.saved_rev = self.revisions[self.cursor];
        self.last_edit_kind = None;
    }

    pub fn is_at_saved_state(&self) -> bool {
        self.revisions[self.cursor] == self.saved_rev
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.stack.len()
    }

    /// Record an interactive edit from the editor, coalescing rapid single-character typing
    /// within the same word while breaking cleanly on word boundaries, newlines, pastes, or pauses.
    pub fn record_interactive(&mut self, new_text: &str, caret_char: usize) {
        self.record_interactive_at(new_text, caret_char, Instant::now());
    }

    fn record_interactive_at(&mut self, new_text: &str, caret_char: usize, now: Instant) {
        let prev = &self.stack[self.cursor].text;
        if prev == new_text {
            return;
        }

        let prev_chars = prev.chars().count();
        let new_chars = new_text.chars().count();
        let delta = new_chars as isize - prev_chars as isize;
        let newline_changed = new_text.matches('\n').count() != prev.matches('\n').count();

        let kind = if newline_changed || delta.abs() > 1 {
            EditKind::Discrete
        } else if delta == 1 {
            EditKind::Insert
        } else {
            EditKind::Delete
        };

        // Break coalescing when starting a new word (space typed after non-space) so
        // Ctrl+Z undoes word-by-word cleanly during fluent writing.
        let typed_word_break = kind == EditKind::Insert
            && caret_char > 0
            && new_text
                .chars()
                .nth(caret_char.saturating_sub(1))
                .is_some_and(|c| c == ' ' || c == '\t');

        let can_coalesce = self.cursor > 0
            && self.revisions[self.cursor] != self.saved_rev
            && kind != EditKind::Discrete
            && !typed_word_break
            && self.last_edit_kind == Some(kind)
            && self
                .last_edit_time
                .is_some_and(|t| now.saturating_duration_since(t) < COALESCE_WINDOW);

        if can_coalesce {
            let rev = self.alloc_rev();
            self.stack[self.cursor] = HistorySnapshot {
                text: new_text.to_string(),
                caret_char,
            };
            self.revisions[self.cursor] = rev;
            self.last_edit_time = Some(now);
            return;
        }

        self.push_entry(new_text.to_string(), caret_char, Some(kind), Some(now));
    }

    /// Record a discrete non-coalescing change (e.g. accepting a rhyme suggestion).
    pub fn push_discrete(&mut self, new_text: &str, caret_char: usize) {
        if self.stack[self.cursor].text == new_text {
            return;
        }
        self.push_entry(new_text.to_string(), caret_char, None, None);
    }

    pub fn undo(&mut self) -> Option<&HistorySnapshot> {
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        self.last_edit_kind = None;
        self.last_edit_time = None;
        Some(&self.stack[self.cursor])
    }

    pub fn redo(&mut self) -> Option<&HistorySnapshot> {
        if self.cursor + 1 >= self.stack.len() {
            return None;
        }
        self.cursor += 1;
        self.last_edit_kind = None;
        self.last_edit_time = None;
        Some(&self.stack[self.cursor])
    }

    fn alloc_rev(&mut self) -> u64 {
        let rev = self.next_rev;
        self.next_rev = self.next_rev.wrapping_add(1);
        rev
    }

    fn push_entry(
        &mut self,
        text: String,
        caret_char: usize,
        kind: Option<EditKind>,
        now: Option<Instant>,
    ) {
        // Drop any redo branch ahead of the current cursor.
        self.stack.truncate(self.cursor + 1);
        self.revisions.truncate(self.cursor + 1);

        let rev = self.alloc_rev();
        self.stack.push(HistorySnapshot { text, caret_char });
        self.revisions.push(rev);
        self.cursor += 1;

        if self.stack.len() > MAX_HISTORY_ENTRIES {
            let excess = self.stack.len() - MAX_HISTORY_ENTRIES;
            self.stack.drain(0..excess);
            self.revisions.drain(0..excess);
            self.cursor = self.cursor.saturating_sub(excess);
        }

        self.last_edit_kind = kind;
        self.last_edit_time = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_restore_text_caret_and_saved_state() {
        let mut hist = UndoHistory::new("Start".to_string(), 5);
        assert!(hist.is_at_saved_state());
        assert!(!hist.can_undo());
        assert!(!hist.can_redo());

        hist.push_discrete("Start light", 11);
        assert!(!hist.is_at_saved_state());
        assert!(hist.can_undo());

        hist.push_discrete("Start bright", 12);
        let s1 = hist.undo().unwrap();
        assert_eq!(s1.text, "Start light");
        assert_eq!(s1.caret_char, 11);
        assert!(!hist.is_at_saved_state());
        assert!(hist.can_redo());

        let s0 = hist.undo().unwrap();
        assert_eq!(s0.text, "Start");
        assert_eq!(s0.caret_char, 5);
        assert!(hist.is_at_saved_state());
        assert!(!hist.can_undo());

        let r1 = hist.redo().unwrap();
        assert_eq!(r1.text, "Start light");
        assert!(!hist.is_at_saved_state());

        let r2 = hist.redo().unwrap();
        assert_eq!(r2.text, "Start bright");
        assert!(!hist.can_redo());
    }

    #[test]
    fn typing_coalesces_within_word_and_splits_on_space_or_pause() {
        let mut hist = UndoHistory::new(String::new(), 0);
        let t0 = Instant::now();

        hist.record_interactive_at("c", 1, t0);
        hist.record_interactive_at("ca", 2, t0 + Duration::from_millis(80));
        hist.record_interactive_at("cat", 3, t0 + Duration::from_millis(160));
        // Rapid single-word typing coalesced into 1 undo step.
        assert_eq!(hist.stack.len(), 2);

        // Space starts a fresh word step so typing " hat" coalesces into one undo unit.
        hist.record_interactive_at("cat ", 4, t0 + Duration::from_millis(220));
        hist.record_interactive_at("cat h", 5, t0 + Duration::from_millis(280));
        hist.record_interactive_at("cat ha", 6, t0 + Duration::from_millis(340));
        hist.record_interactive_at("cat hat", 7, t0 + Duration::from_millis(400));

        // Pause > 750ms starts another distinct undo step.
        hist.record_interactive_at("cat hats", 8, t0 + Duration::from_millis(1500));

        assert_eq!(hist.undo().unwrap().text, "cat hat");
        assert_eq!(hist.undo().unwrap().text, "cat");
        assert_eq!(hist.undo().unwrap().text, "");
    }

    #[test]
    fn new_edit_after_undo_clears_redo_branch() {
        let mut hist = UndoHistory::new("a".to_string(), 1);
        hist.push_discrete("ab", 2);
        hist.push_discrete("abc", 3);
        hist.undo();
        assert!(hist.can_redo());

        hist.push_discrete("abx", 3);
        assert!(!hist.can_redo());
        assert_eq!(hist.undo().unwrap().text, "ab");
    }
}
