//! Reconstructs the workbench in the alternate screen from its ASCII PTY
//! output. Relative and absolute cursor moves preserve text unchanged between
//! frames. The last workbench frame is kept after terminal restoration.

pub fn rendered_screen(transcript: &str, width: usize, height: usize) -> Vec<String> {
    if width == 0 || height == 0 {
        return Vec::new();
    }

    let mut screen = vec![vec![' '; width]; height];
    let mut row = 0;
    let mut column = 0;
    let bytes = transcript.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == 0x1b {
            index += 1;
            if index >= bytes.len() {
                break;
            }
            match bytes[index] {
                b'[' => {
                    index += 1;
                    let parameter_start = index;
                    while index < bytes.len() && !(0x40..=0x7e).contains(&bytes[index]) {
                        index += 1;
                    }
                    if index == bytes.len() {
                        break;
                    }
                    let parameters =
                        std::str::from_utf8(&bytes[parameter_start..index]).unwrap_or_default();
                    let final_byte = bytes[index];
                    let mut values = parameters.split(';');
                    let first = values
                        .next()
                        .and_then(|value| value.trim_start_matches('?').parse::<usize>().ok())
                        .unwrap_or(1);
                    match final_byte {
                        b'H' | b'f' => {
                            let target_row = first;
                            let target_column = values
                                .next()
                                .and_then(|value| value.parse::<usize>().ok())
                                .unwrap_or(1);
                            row = target_row.saturating_sub(1).min(height - 1);
                            column = target_column.saturating_sub(1).min(width - 1);
                        }
                        b'A' => row = row.saturating_sub(first),
                        b'B' => row = row.saturating_add(first).min(height - 1),
                        b'C' => column = column.saturating_add(first).min(width - 1),
                        b'D' => column = column.saturating_sub(first),
                        b'G' => column = first.saturating_sub(1).min(width - 1),
                        b'J' => match first {
                            2 | 3 => {
                                for line in &mut screen {
                                    line.fill(' ');
                                }
                            }
                            1 => {
                                for line in screen.iter_mut().take(row + 1) {
                                    line.fill(' ');
                                }
                            }
                            _ => {
                                screen[row][column..].fill(' ');
                                for line in screen.iter_mut().skip(row + 1) {
                                    line.fill(' ');
                                }
                            }
                        },
                        b'K' => match first {
                            1 => screen[row][..=column].fill(' '),
                            2 => screen[row].fill(' '),
                            _ => screen[row][column..].fill(' '),
                        },
                        _ => {}
                    }
                    index += 1;
                }
                b']' => {
                    index += 1;
                    while index < bytes.len() {
                        if bytes[index] == 0x07 {
                            index += 1;
                            break;
                        }
                        if bytes[index] == 0x1b && bytes.get(index + 1).copied() == Some(b'\\') {
                            index += 2;
                            break;
                        }
                        index += 1;
                    }
                }
                _ => index += 1,
            }
        } else if bytes[index] == b'\r' {
            column = 0;
            index += 1;
        } else if bytes[index] == b'\n' {
            row = row.saturating_add(1).min(height - 1);
            index += 1;
        } else if bytes[index] < 0x20 {
            index += 1;
        } else {
            let Some(character) = transcript[index..].chars().next() else {
                break;
            };
            screen[row][column] = character;
            column = column.saturating_add(1).min(width - 1);
            index += character.len_utf8();
        }
    }

    screen
        .into_iter()
        .map(|line| line.into_iter().collect())
        .collect()
}
