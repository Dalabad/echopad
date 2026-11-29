//! Single-line text field state for renaming: cursor, selection, word moves,
//! clipboard and undo/redo. Indices are char positions.

use std::cell::Cell;

pub const MAX_LEN: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
enum EditKind {
    Typing,
    Deleting,
    Other,
}

#[derive(Clone, Debug)]
pub struct TextEdit {
    chars: Vec<char>,
    /// Caret position, 0..=len.
    pub cursor: usize,
    /// Other end of the selection, if any (selection is anchor..cursor, either order).
    anchor: Option<usize>,
    undo: Vec<(Vec<char>, usize)>,
    redo: Vec<(Vec<char>, usize)>,
    last_kind: Option<EditKind>,
    /// First visible char, kept so the view scrolls only when the caret leaves it.
    scroll: Cell<usize>,
}

fn is_word(c: char) -> bool {
    !c.is_whitespace()
}

impl TextEdit {
    /// Start editing `text` with everything selected, so typing replaces it.
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let len = chars.len();
        Self {
            chars,
            cursor: len,
            anchor: (len > 0).then_some(0),
            undo: vec![],
            redo: vec![],
            last_kind: None,
            scroll: Cell::new(0),
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Selected range (start, end), only when non-empty.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.cursor).then(|| (a.min(self.cursor), a.max(self.cursor)))
    }

    // ---------- editing ----------

    fn snapshot(&mut self, kind: EditKind) {
        if kind == EditKind::Other || self.last_kind != Some(kind) {
            self.undo.push((self.chars.clone(), self.cursor));
            self.redo.clear();
        }
        self.last_kind = Some(kind);
    }

    /// Remove the selection, if any. Returns whether something was removed.
    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection() else {
            self.anchor = None;
            return false;
        };
        self.chars.drain(s..e);
        self.cursor = s;
        self.anchor = None;
        true
    }

    /// Insert typed or pasted text at the caret, replacing the selection.
    /// Control chars (newlines, tabs) are dropped; total length is capped.
    pub fn insert(&mut self, s: &str) {
        let new: Vec<char> = s.chars().filter(|c| !c.is_control()).collect();
        if new.is_empty() && self.selection().is_none() {
            return;
        }
        // Single typed chars group into one undo step; pastes are their own step.
        self.snapshot(if new.len() == 1 { EditKind::Typing } else { EditKind::Other });
        self.delete_selection();
        let room = MAX_LEN.saturating_sub(self.chars.len());
        let new = &new[..new.len().min(room)];
        self.chars.splice(self.cursor..self.cursor, new.iter().copied());
        self.cursor += new.len();
    }

    /// Backspace; with `word` (Ctrl) deletes to the previous word start.
    pub fn backspace(&mut self, word: bool) {
        if self.selection().is_none() && self.cursor == 0 {
            return;
        }
        self.snapshot(EditKind::Deleting);
        if self.delete_selection() {
            return;
        }
        let to = if word { self.word_left(self.cursor) } else { self.cursor - 1 };
        self.chars.drain(to..self.cursor);
        self.cursor = to;
    }

    /// Delete; with `word` (Ctrl) deletes to the next word boundary.
    pub fn delete(&mut self, word: bool) {
        if self.selection().is_none() && self.cursor == self.chars.len() {
            return;
        }
        self.snapshot(EditKind::Deleting);
        if self.delete_selection() {
            return;
        }
        let to = if word { self.word_right(self.cursor) } else { self.cursor + 1 };
        self.chars.drain(self.cursor..to);
    }

    pub fn undo(&mut self) {
        if let Some((chars, cursor)) = self.undo.pop() {
            self.redo.push((std::mem::replace(&mut self.chars, chars), self.cursor));
            self.cursor = cursor;
            self.anchor = None;
            self.last_kind = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some((chars, cursor)) = self.redo.pop() {
            self.undo.push((std::mem::replace(&mut self.chars, chars), self.cursor));
            self.cursor = cursor;
            self.anchor = None;
            self.last_kind = None;
        }
    }

    // ---------- clipboard ----------

    pub fn copy(&self) -> Option<String> {
        self.selection().map(|(s, e)| self.chars[s..e].iter().collect())
    }

    pub fn cut(&mut self) -> Option<String> {
        let out = self.copy()?;
        self.snapshot(EditKind::Other);
        self.delete_selection();
        Some(out)
    }

    // ---------- movement ----------

    fn word_left(&self, mut i: usize) -> usize {
        while i > 0 && !is_word(self.chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(self.chars[i - 1]) {
            i -= 1;
        }
        i
    }

    /// Windows-style: skip the rest of this word, then the spaces after it.
    fn word_right(&self, mut i: usize) -> usize {
        let n = self.chars.len();
        while i < n && is_word(self.chars[i]) {
            i += 1;
        }
        while i < n && !is_word(self.chars[i]) {
            i += 1;
        }
        i
    }

    /// Move the caret to `to`; with `select` (Shift) extend the selection.
    fn move_to(&mut self, to: usize, select: bool) {
        if select {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = to.min(self.chars.len());
        self.last_kind = None;
    }

    pub fn left(&mut self, select: bool, word: bool) {
        let to = match self.selection() {
            // Plain Left on a selection collapses it to its start.
            Some((s, _)) if !select && !word => s,
            _ if word => self.word_left(self.cursor),
            _ => self.cursor.saturating_sub(1),
        };
        self.move_to(to, select);
    }

    pub fn right(&mut self, select: bool, word: bool) {
        let to = match self.selection() {
            Some((_, e)) if !select && !word => e,
            _ if word => self.word_right(self.cursor),
            _ => self.cursor + 1,
        };
        self.move_to(to, select);
    }

    pub fn home(&mut self, select: bool) {
        self.move_to(0, select);
    }

    pub fn end(&mut self, select: bool) {
        self.move_to(self.chars.len(), select);
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.chars.len();
        self.last_kind = None;
    }

    // ---------- view ----------

    /// Visible char range for a field `fit` chars wide, scrolled so the caret stays in view.
    /// Takes `&self` so rendering can call it; the scroll offset lives in a Cell.
    pub fn view(&self, fit: usize) -> (usize, usize) {
        let fit = fit.max(1);
        let n = self.chars.len();
        let mut scroll = self.scroll.get();
        if self.cursor < scroll {
            scroll = self.cursor;
        } else if self.cursor > scroll + fit {
            scroll = self.cursor - fit;
        }
        scroll = scroll.min(n.saturating_sub(fit));
        self.scroll.set(scroll);
        (scroll, (scroll + fit).min(n))
    }

    /// Text in `start..end` as a String (for rendering).
    pub fn slice(&self, start: usize, end: usize) -> String {
        self.chars[start.min(end)..end.min(self.chars.len())].iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> TextEdit {
        let mut t = TextEdit::new("");
        for c in s.chars() {
            t.insert(&c.to_string());
        }
        t
    }

    #[test]
    fn starts_selected_and_typing_replaces() {
        let mut t = TextEdit::new("old name");
        assert_eq!(t.selection(), Some((0, 8)));
        t.insert("N");
        t.insert("ew");
        assert_eq!(t.text(), "New");
        assert_eq!(t.selection(), None);
    }

    #[test]
    fn insert_in_middle() {
        let mut t = typed("ac");
        t.left(false, false);
        t.insert("b");
        assert_eq!(t.text(), "abc");
        assert_eq!(t.cursor, 2);
    }

    #[test]
    fn home_end_and_shift_selection() {
        let mut t = typed("hello world");
        t.home(false);
        assert_eq!(t.cursor, 0);
        t.right(true, true); // Ctrl+Shift+Right
        assert_eq!(t.copy(), Some("hello ".into()));
        t.end(true);
        assert_eq!(t.copy(), Some("hello world".into()));
        t.end(false);
        assert_eq!(t.selection(), None);
        t.left(true, false);
        t.left(true, false);
        assert_eq!(t.copy(), Some("ld".into()));
    }

    #[test]
    fn plain_arrow_collapses_selection() {
        let mut t = TextEdit::new("abcdef");
        t.left(false, false);
        assert_eq!((t.cursor, t.selection()), (0, None));
        t.select_all();
        t.right(false, false);
        assert_eq!((t.cursor, t.selection()), (6, None));
    }

    #[test]
    fn word_moves() {
        let mut t = typed("air  horn blast");
        t.left(false, true);
        assert_eq!(t.cursor, 10);
        t.left(false, true);
        assert_eq!(t.cursor, 5);
        t.left(false, true);
        assert_eq!(t.cursor, 0);
        t.right(false, true);
        assert_eq!(t.cursor, 5);
    }

    #[test]
    fn backspace_and_delete() {
        let mut t = typed("abcd");
        t.backspace(false);
        assert_eq!(t.text(), "abc");
        t.home(false);
        t.delete(false);
        assert_eq!(t.text(), "bc");
        t.backspace(false); // at start: no-op
        assert_eq!(t.text(), "bc");
        t.end(false);
        t.delete(false); // at end: no-op
        assert_eq!(t.text(), "bc");
    }

    #[test]
    fn word_deletes() {
        let mut t = typed("air horn blast");
        t.backspace(true);
        assert_eq!(t.text(), "air horn ");
        t.home(false);
        t.delete(true);
        assert_eq!(t.text(), "horn ");
    }

    #[test]
    fn delete_removes_selection() {
        let mut t = typed("abcdef");
        t.left(true, false);
        t.left(true, false);
        t.delete(false);
        assert_eq!(t.text(), "abcd");
    }

    #[test]
    fn cut_copy_paste_replace_selection() {
        let mut t = TextEdit::new("abc");
        assert_eq!(t.cut(), Some("abc".into()));
        assert_eq!(t.text(), "");
        assert_eq!(t.copy(), None);
        t.insert("line1\nline2");
        assert_eq!(t.text(), "line1line2");
        t.home(false);
        t.right(true, false);
        t.insert("X");
        assert_eq!(t.text(), "Xine1line2");
    }

    #[test]
    fn undo_redo_groups_typing() {
        let mut t = TextEdit::new("");
        for c in "abc".chars() {
            t.insert(&c.to_string());
        }
        t.backspace(false);
        t.backspace(false);
        assert_eq!(t.text(), "a");
        t.undo();
        assert_eq!(t.text(), "abc");
        t.undo();
        assert_eq!(t.text(), "");
        t.redo();
        assert_eq!(t.text(), "abc");
        t.redo();
        assert_eq!(t.text(), "a");
        t.insert("z");
        t.redo(); // new edit cleared redo
        assert_eq!(t.text(), "az");
    }

    #[test]
    fn caps_length_and_handles_unicode() {
        let mut t = TextEdit::new("");
        t.insert(&"x".repeat(100));
        assert_eq!(t.text().chars().count(), MAX_LEN);
        let mut u = TextEdit::new("äöü€");
        u.end(false);
        u.backspace(false);
        assert_eq!(u.text(), "äöü");
    }

    #[test]
    fn view_scrolls_with_caret() {
        let mut t = typed("0123456789");
        assert_eq!(t.view(4), (6, 10));
        t.home(false);
        assert_eq!(t.view(4), (0, 4));
        t.right(false, false);
        t.right(false, false);
        assert_eq!(t.view(4), (0, 4)); // still visible: no scroll
        let short = typed("ab");
        assert_eq!(short.view(10), (0, 2));
    }
}
