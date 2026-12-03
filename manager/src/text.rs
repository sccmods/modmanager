//! The text box's editing model: a value, a caret and an optional selection, all in chars.
//!
//! The INI files are Latin-1, so only printable Latin-1 characters (space to `~`, and U+00A0 to
//! U+00FF) are accepted: anything else could not be written back, and control characters (line
//! breaks in particular) would let a pasted value spill into new INI lines.

/// Longest value the box accepts.
pub const MAX_LEN: usize = 255;

/// GPUI reports Space as a named key without `key_char` on Windows.
/// Text editors need its literal space, while system shortcuts must keep propagating.
pub fn key_char(key: &gpui::Keystroke) -> Option<&str> {
    key.key_char.as_deref().or_else(|| {
        (key.key == "space" && !key.modifiers.alt && !key.modifiers.control && !key.modifiers.platform).then_some(" ")
    })
}

pub fn allowed(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{A0}'..='\u{FF}')
}

/// True if `s` can be written to an INI value and read back (trimmed): `//` at the start or
/// after a blank would start a note.
pub fn valid_value(s: &str) -> bool {
    let t = s.trim();
    s.chars().count() <= MAX_LEN
        && s.chars().all(allowed)
        && !t.match_indices("//").any(|(i, _)| i == 0 || t[..i].ends_with([' ', '\t']))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    chars: Vec<char>,
    /// Caret position, 0..=len.
    pub cursor: usize,
    /// Other end of the selection, if any (may equal `cursor`, meaning empty).
    pub anchor: Option<usize>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl TextEdit {
    pub fn new(s: &str) -> Self {
        let chars: Vec<char> = s.chars().collect();
        TextEdit { cursor: chars.len(), chars, anchor: None }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// Selected range (start, end), or None when nothing is selected.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.cursor).then(|| (a.min(self.cursor), a.max(self.cursor)))
    }

    pub fn selected_text(&self) -> String {
        self.selection().map(|(s, e)| self.chars[s..e].iter().collect()).unwrap_or_default()
    }

    /// The text split around the selection: (before, selected, after).
    pub fn parts(&self) -> (String, String, String) {
        let (s, e) = self.selection().unwrap_or((self.cursor, self.cursor));
        (self.chars[..s].iter().collect(), self.chars[s..e].iter().collect(), self.chars[e..].iter().collect())
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.chars.len();
    }

    fn word_left(&self, mut i: usize) -> usize {
        while i > 0 && !is_word(self.chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(self.chars[i - 1]) {
            i -= 1;
        }
        i
    }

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

    /// Moves the caret. `word` jumps by words, `select` extends the selection.
    pub fn move_to(&mut self, target: usize, select: bool) {
        if select {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = target.min(self.chars.len());
    }

    pub fn left(&mut self, word: bool, select: bool) {
        // Without shift, a selection collapses to its start.
        if let (false, Some((s, _))) = (select, self.selection()) {
            return self.move_to(s, false);
        }
        let t = if word { self.word_left(self.cursor) } else { self.cursor.saturating_sub(1) };
        self.move_to(t, select);
    }

    pub fn right(&mut self, word: bool, select: bool) {
        if let (false, Some((_, e))) = (select, self.selection()) {
            return self.move_to(e, false);
        }
        let t = if word { self.word_right(self.cursor) } else { self.cursor + 1 };
        self.move_to(t, select);
    }

    pub fn home(&mut self, select: bool) {
        self.move_to(0, select);
    }

    pub fn end(&mut self, select: bool) {
        self.move_to(self.chars.len(), select);
    }

    fn delete_range(&mut self, s: usize, e: usize) {
        self.chars.drain(s..e);
        self.cursor = s;
        self.anchor = None;
    }

    /// Deletes the selection; returns false if there was none.
    pub fn delete_selection(&mut self) -> bool {
        match self.selection() {
            Some((s, e)) => {
                self.delete_range(s, e);
                true
            }
            None => false,
        }
    }

    pub fn backspace(&mut self, word: bool) {
        if self.delete_selection() || self.cursor == 0 {
            return;
        }
        let s = if word { self.word_left(self.cursor) } else { self.cursor - 1 };
        self.delete_range(s, self.cursor);
    }

    pub fn delete(&mut self, word: bool) {
        if self.delete_selection() || self.cursor == self.chars.len() {
            return;
        }
        let e = if word { self.word_right(self.cursor) } else { self.cursor + 1 };
        let s = self.cursor;
        self.delete_range(s, e);
    }

    /// Inserts `s` in place of the selection. Characters the INI can't hold are dropped and the
    /// result is capped at MAX_LEN. Returns false if anything had to be dropped.
    pub fn insert(&mut self, s: &str) -> bool {
        self.delete_selection();
        let mut clean = true;
        let mut add: Vec<char> = Vec::new();
        for c in s.chars() {
            if allowed(c) {
                add.push(c);
            } else if c != '\r' && c != '\n' {
                clean = false;
            }
        }
        let room = MAX_LEN.saturating_sub(self.chars.len());
        if add.len() > room {
            add.truncate(room);
            clean = false;
        }
        let n = add.len();
        self.chars.splice(self.cursor..self.cursor, add);
        self.cursor += n;
        self.anchor = None;
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_space_key_is_inserted_between_words() {
        let space = gpui::Keystroke { key: "space".into(), key_char: None, modifiers: Default::default() };
        let enter = gpui::Keystroke { key: "enter".into(), key_char: None, modifiers: Default::default() };
        let mut edit = TextEdit::new("Sam");
        edit.insert(key_char(&space).unwrap());
        edit.insert("Fisher");
        assert_eq!(edit.text(), "Sam Fisher");
        assert_eq!(key_char(&enter), None);
        for modifiers in [
            gpui::Modifiers { alt: true, ..Default::default() },
            gpui::Modifiers { control: true, ..Default::default() },
            gpui::Modifiers { platform: true, ..Default::default() },
        ] {
            let shortcut = gpui::Keystroke { modifiers, ..space.clone() };
            assert_eq!(key_char(&shortcut), None);
        }
        let shifted = gpui::Keystroke { modifiers: gpui::Modifiers { shift: true, ..Default::default() }, ..space };
        assert_eq!(key_char(&shifted), Some(" "));
    }

    #[test]
    fn words_and_selection() {
        let mut t = TextEdit::new("abc def_1 x");
        t.left(true, false);
        assert_eq!(t.cursor, 10);
        t.left(true, false);
        assert_eq!(t.cursor, 4);
        t.right(true, true);
        assert_eq!(t.selected_text(), "def_1 ");
        t.left(false, true);
        assert_eq!(t.selected_text(), "def_1");
        t.left(false, false); // collapses to the start
        assert_eq!((t.cursor, t.selection()), (4, None));
        t.select_all();
        assert_eq!(t.selected_text(), "abc def_1 x");
        t.insert("9");
        assert_eq!(t.text(), "9");
    }

    #[test]
    fn deleting() {
        let mut t = TextEdit::new("one two");
        t.backspace(true);
        assert_eq!(t.text(), "one ");
        t.home(false);
        t.delete(true);
        assert_eq!(t.text(), "");
        let mut t = TextEdit::new("abc");
        t.left(false, true);
        t.backspace(false);
        assert_eq!(t.text(), "ab");
    }

    #[test]
    fn only_latin1_and_no_line_breaks() {
        let mut t = TextEdit::new("");
        assert!(t.insert("Café 1.5"));
        assert!(!t.insert("\u{1F600}x\u{200B}"));
        assert!(t.insert("\r\n")); // line breaks from a paste are dropped quietly
        assert_eq!(t.text(), "Café 1.5x");
        assert!(!t.insert("1\n[Other]\nKey=2\u{7}"));
        assert!(!t.text().contains('\n') && !t.text().contains('\u{7}'));
        let mut t = TextEdit::new("");
        assert!(!t.insert(&"a".repeat(400)));
        assert_eq!(t.len(), MAX_LEN);
        assert!(valid_value("Rookie") && !valid_value("a\tb") && !valid_value("\u{100}"));
    }
}
