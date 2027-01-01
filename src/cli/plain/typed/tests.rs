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

#[test]
fn terminal_distinguishes_eof_from_a_stopped_reader_thread() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let make_terminal = || {
            let (ask, asked) = std::sync::mpsc::channel();
            let (send, lines) = tokio::sync::mpsc::unbounded_channel();
            let drops = Arc::new(AtomicUsize::new(0));
            let terminal = Terminal {
                interrupts: interrupts().expect("interrupts"),
                ask,
                lines,
                owed: false,
                drops: Arc::clone(&drops),
            };
            (terminal, asked, send, drops)
        };

        // Explicit None from the reader thread is a normal EOF (Ctrl+D).
        let (mut terminal, asked, send, _) = make_terminal();
        send.send((0, None)).expect("send eof");
        assert!(matches!(terminal.next().await, Typed::End));
        assert!(asked.try_recv().is_ok());

        // Closing the response channel without sending None means the reader stopped.
        let (mut terminal, _asked, send, _) = make_terminal();
        drop(send);
        assert!(matches!(terminal.next().await, Typed::Failed));

        // Dropping the request channel before next() asks also reports failure immediately.
        let (mut terminal, asked, _send, _) = make_terminal();
        drop(asked);
        assert!(matches!(terminal.next().await, Typed::Failed));

        // An I/O error is returned even if Ctrl+C incremented drops.
        let (mut terminal, _asked, send, drops) = make_terminal();
        drops.store(1, Ordering::SeqCst);
        send.send((0, Some(Err(std::io::Error::other("read failed")))))
            .expect("send error");
        assert!(matches!(
            terminal.next().await,
            Typed::Line(Err(error)) if error.to_string() == "read failed"
        ));
    });
}

#[test]
fn a_panicking_reader_thread_reports_failed_instead_of_eof() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let (ask, asked) = std::sync::mpsc::channel();
        let (send, lines) = tokio::sync::mpsc::unbounded_channel::<Read>();
        let drops = Arc::new(AtomicUsize::new(0));
        let mut terminal = Terminal {
            interrupts: interrupts().expect("interrupts"),
            ask,
            lines,
            owed: false,
            drops,
        };

        let thread = std::thread::spawn(move || {
            let _keep_send = send;
            let _ = asked.recv();
            panic!("synthetic reader fault");
        });

        let result = terminal.next().await;
        assert!(thread.join().is_err());
        assert!(matches!(result, Typed::Failed), "got {result:?}");
    });
}
