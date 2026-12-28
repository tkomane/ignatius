use super::*;
use std::collections::VecDeque;

/// Hands over one piece per read, as a terminal does, and counts a Ctrl+C
/// while it waits for the pieces that are marked.
struct Pieces {
    pieces: VecDeque<(bool, &'static str)>,
    drops: Arc<AtomicUsize>,
    current: Vec<u8>,
}

impl Pieces {
    fn new(pieces: &[(bool, &'static str)]) -> (Self, Arc<AtomicUsize>) {
        let drops = Arc::new(AtomicUsize::new(0));
        let input = Self {
            pieces: pieces.iter().copied().collect(),
            drops: Arc::clone(&drops),
            current: Vec::new(),
        };
        (input, drops)
    }
}

impl std::io::Read for Pieces {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = self.fill_buf()?.read(into)?;
        self.consume(read);
        Ok(read)
    }
}

impl BufRead for Pieces {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.current.is_empty()
            && let Some((interrupted, piece)) = self.pieces.pop_front()
        {
            if interrupted {
                self.drops.fetch_add(1, Ordering::SeqCst);
            }
            self.current = piece.as_bytes().to_vec();
        }
        Ok(&self.current)
    }

    fn consume(&mut self, amount: usize) {
        self.current.drain(..amount);
    }
}

fn next(input: &mut Pieces, drops: &AtomicUsize) -> (usize, Option<String>) {
    let (at, line) = read_line(input, drops);
    (at, line.map(|line| line.expect("text")))
}

#[test]
fn lines_come_without_their_endings_and_the_last_may_have_none() {
    let (mut input, drops) =
        Pieces::new(&[(false, "one\n\ntwo\r\n"), (false, "th"), (false, "ree")]);
    for line in ["one", "", "two", "three"] {
        assert_eq!(next(&mut input, &drops), (0, Some(line.to_owned())));
    }
    assert_eq!(next(&mut input, &drops), (0, None));
}

#[test]
fn ctrl_c_drops_the_part_of_a_line_that_was_already_read() {
    let (mut input, drops) = Pieces::new(&[
        (false, "DELETE FROM t"),
        (true, ";\n"),
        (false, "SELECT 1;\n"),
    ]);
    assert_eq!(next(&mut input, &drops), (1, Some(";".to_owned())));
    assert_eq!(next(&mut input, &drops), (1, Some("SELECT 1;".to_owned())));
}

#[test]
fn input_that_is_not_text_is_an_error_and_not_a_line() {
    let (_, line) = read_line(&mut &b"\xff\n"[..], &AtomicUsize::new(0));
    let error = line.expect("a line").expect_err("not UTF-8");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}
