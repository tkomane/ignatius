//! Replays the ASCII workbench's visible cells, retaining its last frame after
//! alternate-screen exit. The Unix resize fixtures start with wrapping off;
//! the fixed-size ConPTY transcript starts with normal delayed autowrap.

struct Screen {
    lines: Vec<Vec<char>>,
    row: usize,
    column: usize,
    autowrap: bool,
    pending_wrap: bool,
}

impl Screen {
    fn line_feed(&mut self, scroll: bool) {
        if self.row + 1 < self.lines.len() {
            self.row += 1;
        } else if scroll {
            self.lines.rotate_left(1);
            self.lines[self.row].fill(' ');
        }
        self.pending_wrap = false;
    }

    fn print(&mut self, character: char) {
        if self.pending_wrap {
            self.line_feed(true);
            self.column = 0;
        }
        let line = &mut self.lines[self.row];
        line[self.column] = character;
        if self.column + 1 < line.len() {
            self.column += 1;
        } else {
            self.pending_wrap = self.autowrap;
        }
    }

    fn control(&mut self, parameters: &str, command: u8) {
        if let Some(modes) = parameters.strip_prefix('?') {
            if matches!(command, b'h' | b'l') && modes.split(';').any(|mode| mode == "7") {
                self.autowrap = command == b'h';
                if !self.autowrap {
                    self.pending_wrap = false;
                }
            }
            return;
        }
        // Unrelated private and intermediate CSI sequences have their own
        // meanings even when they share a final character with a cursor move.
        if !parameters.bytes().all(|b| b.is_ascii_digit() || b == b';') {
            return;
        }
        let mut values = parameters.split(';');
        let first = values
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let count = first.max(1);
        let right = self.lines[self.row].len() - 1;
        let bottom = self.lines.len() - 1;
        match command {
            b'H' | b'f' => {
                self.row = (count - 1).min(bottom);
                let column = values
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1);
                self.column = column.saturating_sub(1).min(right);
            }
            b'd' => self.row = (count - 1).min(bottom),
            b'G' => self.column = (count - 1).min(right),
            b'A' => self.row = self.row.saturating_sub(count),
            b'B' => self.row = self.row.saturating_add(count).min(bottom),
            b'C' => self.column = self.column.saturating_add(count).min(right),
            b'D' => self.column = self.column.saturating_sub(count),
            b'E' => {
                self.row = self.row.saturating_add(count).min(bottom);
                self.column = 0;
            }
            b'F' => {
                self.row = self.row.saturating_sub(count);
                self.column = 0;
            }
            b'X' => {
                let end = self.column.saturating_add(count).min(right + 1);
                self.lines[self.row][self.column..end].fill(' ');
            }
            b'K' => match first {
                0 => self.lines[self.row][self.column..].fill(' '),
                1 => self.lines[self.row][..=self.column].fill(' '),
                2 => self.lines[self.row].fill(' '),
                _ => return,
            },
            b'J' => match first {
                0 => {
                    self.lines[self.row][self.column..].fill(' ');
                    for line in &mut self.lines[self.row + 1..] {
                        line.fill(' ');
                    }
                }
                1 => {
                    for line in &mut self.lines[..self.row] {
                        line.fill(' ');
                    }
                    self.lines[self.row][..=self.column].fill(' ');
                }
                2 => {
                    for line in &mut self.lines {
                        line.fill(' ');
                    }
                }
                // ED 3 erases saved scrollback, outside this visible screen.
                _ => return,
            },
            // SGR changes presentation without consuming a pending wrap.
            _ => return,
        }
        // Positioning and erase commands cancel the delayed right-margin wrap.
        self.pending_wrap = false;
    }
}

/// Whether the first quit stayed, to ask about SQL that was never run or saved.
///
/// Larger than any fixture, because a quit can come after a resize.
#[allow(dead_code)]
pub fn asks_about_a_draft(transcript: &str) -> bool {
    rendered_screen(transcript, 240, 70, false)
        .iter()
        .any(|line| line.contains(" Not saved  "))
}

pub fn rendered_screen(
    transcript: &str,
    width: usize,
    height: usize,
    initial_wrap: bool,
) -> Vec<String> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let mut screen = Screen {
        lines: vec![vec![' '; width]; height],
        row: 0,
        column: 0,
        autowrap: initial_wrap,
        pending_wrap: false,
    };
    let bytes = transcript.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        match bytes[index] {
            0x1b => {
                index += 1;
                match bytes.get(index) {
                    Some(b'[') => {
                        index += 1;
                        let start = index;
                        while index < bytes.len() && !(0x40..=0x7e).contains(&bytes[index]) {
                            index += 1;
                        }
                        if let Some(&command) = bytes.get(index) {
                            if let Ok(parameters) = std::str::from_utf8(&bytes[start..index]) {
                                screen.control(parameters, command);
                            }
                            index += 1;
                        }
                    }
                    Some(b']') => {
                        index += 1;
                        while index < bytes.len() {
                            if bytes[index] == 0x07 {
                                index += 1;
                                break;
                            }
                            if bytes[index..].starts_with(b"\x1b\\") {
                                index += 2;
                                break;
                            }
                            index += 1;
                        }
                    }
                    _ => {
                        // Consume all intermediates and the final byte, e.g.
                        // the default character-set designation ESC ( B.
                        while bytes.get(index).is_some_and(|b| (0x20..=0x2f).contains(b)) {
                            index += 1;
                        }
                        if bytes.get(index).is_some_and(|b| (0x30..=0x7e).contains(b)) {
                            index += 1;
                        }
                    }
                }
            }
            b'\r' => {
                screen.column = 0;
                screen.pending_wrap = false;
                index += 1;
            }
            b'\n' => {
                // A fixed window scrolls at its bottom margin. Unix resize
                // fixtures replay earlier output into the newly requested size.
                screen.line_feed(initial_wrap);
                index += 1;
            }
            0x08 => {
                screen.column = screen.column.saturating_sub(1);
                screen.pending_wrap = false;
                index += 1;
            }
            0x00..=0x1f | 0x7f => index += 1,
            _ => {
                let character = transcript[index..].chars().next().expect("remaining text");
                screen.print(character);
                index += character.len_utf8();
            }
        }
    }
    screen
        .lines
        .into_iter()
        .map(|line| line.into_iter().collect())
        .collect()
}
