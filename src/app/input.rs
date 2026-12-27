use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Default)]
pub struct InputBuffer {
    chars: Vec<char>,
    cursor: usize,
}

impl InputBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub fn from_str(s: &str) -> Self {
        let chars: Vec<char> = s.chars().collect();
        let cursor = chars.len();
        Self { chars, cursor }
    }

    pub fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    #[allow(dead_code)]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn as_string(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn set(&mut self, s: &str) {
        self.chars = s.chars().collect();
        self.cursor = self.chars.len();
    }

    /// Hard line count (at least 1, even when empty).
    pub fn line_count(&self) -> usize {
        self.chars.iter().filter(|&&c| c == '\n').count() + 1
    }

    /// (line_index, column) for the cursor. Column is chars from start of line.
    pub fn cursor_line_col(&self) -> (usize, usize) {
        let mut line = 0usize;
        let mut col = 0usize;
        for (i, &c) in self.chars.iter().enumerate() {
            if i == self.cursor {
                return (line, col);
            }
            if c == '\n' {
                line += 1;
                col = 0;
            } else {
                col += 1;
            }
        }
        (line, col)
    }

    /// True when the cursor sits on the first line.
    pub fn cursor_on_first_line(&self) -> bool {
        self.cursor_line_col().0 == 0
    }

    /// True when the cursor sits on the last line.
    pub fn cursor_on_last_line(&self) -> bool {
        self.cursor_line_col().0 + 1 >= self.line_count()
    }

    /// Lines as owned strings (no trailing `\n` on each).
    pub fn lines(&self) -> Vec<String> {
        if self.chars.is_empty() {
            return vec![String::new()];
        }
        let s: String = self.chars.iter().collect();
        // Keep a trailing empty line when the buffer ends with `\n`.
        let mut out: Vec<String> = s.split('\n').map(str::to_string).collect();
        if out.is_empty() {
            out.push(String::new());
        }
        out
    }

    pub fn insert(&mut self, c: char) {
        // Normalize CR to LF so pasted Windows text stays one newline.
        let c = if c == '\r' { '\n' } else { c };
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    pub fn insert_newline(&mut self) {
        self.insert('\n');
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        if self.cursor < self.chars.len() {
            self.cursor += 1;
        }
    }

    fn line_start(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        let mut seen = 0usize;
        for (i, &c) in self.chars.iter().enumerate() {
            if c == '\n' {
                seen += 1;
                if seen == line {
                    return i + 1;
                }
            }
        }
        self.chars.len()
    }

    fn line_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        self.chars[start..]
            .iter()
            .position(|&c| c == '\n')
            .map(|p| start + p)
            .unwrap_or(self.chars.len())
    }

    pub fn move_home(&mut self) {
        let (line, _) = self.cursor_line_col();
        self.cursor = self.line_start(line);
    }

    pub fn move_end(&mut self) {
        let (line, _) = self.cursor_line_col();
        self.cursor = self.line_end(line);
    }

    pub fn move_buffer_home(&mut self) {
        self.cursor = 0;
    }

    pub fn move_buffer_end(&mut self) {
        self.cursor = self.chars.len();
    }

    pub fn move_up(&mut self) -> bool {
        let (line, col) = self.cursor_line_col();
        if line == 0 {
            return false;
        }
        let target = line - 1;
        let start = self.line_start(target);
        let end = self.line_end(target);
        let len = end - start;
        self.cursor = start + col.min(len);
        true
    }

    pub fn move_down(&mut self) -> bool {
        let (line, col) = self.cursor_line_col();
        if line + 1 >= self.line_count() {
            return false;
        }
        let target = line + 1;
        let start = self.line_start(target);
        let end = self.line_end(target);
        let len = end - start;
        self.cursor = start + col.min(len);
        true
    }

    pub fn delete_word(&mut self) {
        if self.cursor == 0 {
            return;
        }

        while self.cursor > 0 && self.chars[self.cursor - 1].is_whitespace() {
            self.backspace();
        }
        while self.cursor > 0 && !self.chars[self.cursor - 1].is_whitespace() {
            self.backspace();
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        match key.code {
            KeyCode::Char(c) if ctrl && (c == 'a' || c == 'A') => {
                self.move_home();
                true
            }
            KeyCode::Char(c) if ctrl && (c == 'e' || c == 'E') => {
                self.move_end();
                true
            }
            KeyCode::Char(c) if ctrl && (c == 'u' || c == 'U') => {
                // Clear current line only in multi-line buffers.
                if self.line_count() > 1 {
                    let (line, _) = self.cursor_line_col();
                    let start = self.line_start(line);
                    let end = self.line_end(line);
                    let remove_end = if end < self.chars.len() && line + 1 < self.line_count() {
                        // Drop the trailing newline with the line when not last.
                        end + 1
                    } else {
                        end
                    };
                    self.chars.drain(start..remove_end);
                    self.cursor = start.min(self.chars.len());
                } else {
                    self.clear();
                }
                true
            }
            KeyCode::Char(c) if ctrl && (c == 'w' || c == 'W') => {
                self.delete_word();
                true
            }
            // Ctrl+J / Alt+Enter path handled by caller; Ctrl+J as char:
            KeyCode::Char(c) if ctrl && (c == 'j' || c == 'J') => {
                self.insert_newline();
                true
            }
            KeyCode::Char('\n') | KeyCode::Char('\r') => {
                self.insert_newline();
                true
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.insert(c);
                true
            }
            KeyCode::Backspace => {
                self.backspace();
                true
            }
            KeyCode::Delete => {
                self.delete();
                true
            }
            KeyCode::Left => {
                self.move_left();
                true
            }
            KeyCode::Right => {
                self.move_right();
                true
            }
            KeyCode::Home if ctrl => {
                self.move_buffer_home();
                true
            }
            KeyCode::End if ctrl => {
                self.move_buffer_end();
                true
            }
            KeyCode::Home => {
                self.move_home();
                true
            }
            KeyCode::End => {
                self.move_end();
                true
            }
            KeyCode::Up => self.move_up(),
            KeyCode::Down => self.move_down(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_and_backspace() {
        let mut buf = InputBuffer::new();
        buf.insert('a');
        buf.insert('b');
        assert_eq!(buf.as_string(), "ab");
        buf.backspace();
        assert_eq!(buf.as_string(), "a");
        assert_eq!(buf.cursor(), 1);
    }

    #[test]
    fn mid_line_insert() {
        let mut buf = InputBuffer::from_str("ac");
        buf.move_left();
        buf.insert('b');
        assert_eq!(buf.as_string(), "abc");
        assert_eq!(buf.cursor(), 2);
    }

    #[test]
    fn delete_word() {
        let mut buf = InputBuffer::from_str("hello world");
        buf.delete_word();
        assert_eq!(buf.as_string(), "hello ");
        buf.delete_word();
        assert_eq!(buf.as_string(), "");
    }

    #[test]
    fn multiline_newline_and_nav() {
        let mut buf = InputBuffer::new();
        buf.insert('a');
        buf.insert_newline();
        buf.insert('b');
        assert_eq!(buf.as_string(), "a\nb");
        assert_eq!(buf.line_count(), 2);
        assert!(buf.move_up());
        assert_eq!(buf.cursor_line_col(), (0, 1));
        assert!(buf.move_down());
        assert_eq!(buf.cursor_line_col(), (1, 1));
    }

    #[test]
    fn lines_keeps_trailing_blank() {
        let buf = InputBuffer::from_str("hi\n");
        assert_eq!(buf.lines(), vec!["hi".to_string(), String::new()]);
    }
}
