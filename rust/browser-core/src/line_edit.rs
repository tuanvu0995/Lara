//! The text of a one-line field: the address bar. Positions count characters, as the fixed-width font does.

#[derive(Debug, Default)]
pub struct LineEdit {
    text: Vec<char>,
    cursor: usize,
    all_selected: bool,
}

impl LineEdit {
    /// The longest text the field takes, in characters.
    pub const MAX: usize = 4096;

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn all_selected(&self) -> bool {
        self.all_selected
    }

    /// Replaces the text; the caret goes to the end.
    pub fn set(&mut self, text: &str) {
        self.text = text.chars().take(Self::MAX).collect();
        self.cursor = self.text.len();
        self.all_selected = false;
    }

    pub fn select_all(&mut self) {
        self.cursor = self.text.len();
        self.all_selected = !self.text.is_empty();
    }

    /// The selected text. The field selects all of its text or none.
    pub fn selected(&self) -> Option<String> {
        self.all_selected.then(|| self.text())
    }

    /// Removes the selection and hands it over.
    pub fn cut(&mut self) -> Option<String> {
        let selected = self.selected()?;
        self.delete_selection();
        Some(selected)
    }

    /// Types `text`, without the line breaks and other controls it may carry.
    pub fn insert_str(&mut self, text: &str) {
        for c in text.chars().take(Self::MAX) {
            self.insert(c);
        }
    }

    /// Removes the selection, if any, and says whether there was one.
    fn delete_selection(&mut self) -> bool {
        let selected = std::mem::take(&mut self.all_selected);
        if selected {
            self.text.clear();
            self.cursor = 0;
        }
        selected
    }

    pub fn insert(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        self.delete_selection();
        if self.text.len() < Self::MAX {
            self.text.insert(self.cursor, c);
            self.cursor += 1;
        }
    }

    pub fn backspace(&mut self) {
        if !self.delete_selection() && self.cursor > 0 {
            self.cursor -= 1;
            self.text.remove(self.cursor);
        }
    }

    pub fn delete(&mut self) {
        if !self.delete_selection() && self.cursor < self.text.len() {
            self.text.remove(self.cursor);
        }
    }

    pub fn left(&mut self) {
        self.cursor = if std::mem::take(&mut self.all_selected) {
            0
        } else {
            self.cursor.saturating_sub(1)
        };
    }

    pub fn right(&mut self) {
        self.all_selected = false;
        self.cursor = (self.cursor + 1).min(self.text.len());
    }

    pub fn home(&mut self) {
        self.all_selected = false;
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.all_selected = false;
        self.cursor = self.text.len();
    }

    /// The first character to show in a field of `cells` characters, so that the caret stays visible.
    pub fn scroll(&self, cells: usize) -> usize {
        if self.all_selected {
            0
        } else {
            self.cursor.saturating_sub(cells.saturating_sub(1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LineEdit;

    #[test]
    fn edits_at_the_caret() {
        let mut line = LineEdit::default();
        line.set("ab");
        line.left();
        line.insert('é');
        assert_eq!((line.text().as_str(), line.cursor()), ("aéb", 2));
        line.backspace();
        line.delete();
        assert_eq!(line.text(), "a");
        line.delete();
        line.home();
        line.backspace();
        assert_eq!(line.text(), "a");
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut line = LineEdit::default();
        line.set("https://old");
        line.select_all();
        assert!(line.all_selected());
        line.insert('n');
        assert_eq!(line.text(), "n");
        line.select_all();
        line.backspace();
        assert!(line.is_empty());
        line.select_all();
        assert!(!line.all_selected());
    }

    #[test]
    fn cuts_the_selection_and_pastes_one_line() {
        let mut line = LineEdit::default();
        line.set("old");
        assert_eq!((line.selected(), line.cut()), (None, None));
        line.select_all();
        assert_eq!(line.cut().as_deref(), Some("old"));
        line.insert_str("a\r\nb\tc");
        assert_eq!(line.text(), "abc");
    }

    #[test]
    fn scrolls_to_the_caret() {
        let mut line = LineEdit::default();
        line.set("0123456789");
        assert_eq!(line.scroll(4), 7);
        line.home();
        assert_eq!(line.scroll(4), 0);
    }
}
