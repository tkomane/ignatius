//! What a person types in plain mode, a line at a time, and Ctrl+C.
//!
//! A blocking read cannot be stopped, and once a program listens for Ctrl+C the
//! key no longer ends it. So the lines of a terminal are read on a thread of
//! their own, and the prompt waits for a line or for Ctrl+C, whichever comes
//! first. A pipe or a file has no such key, and is read where it is used.

use super::super::{Interrupts, interrupts};
use crate::diagnostics::Diagnostic;
use futures_util::FutureExt as _;
use std::io::{BufRead, IsTerminal, StdinLock};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How long a complete statement waits for a Ctrl+C that was typed before it.
/// Hearing of a signal takes far less, and nobody notices this.
const SIGNAL_LAG: std::time::Duration = std::time::Duration::from_millis(10);

/// What the wait for a line ended with.
#[derive(Debug)]
pub(super) enum Typed {
    Line(std::io::Result<String>),
    /// Ctrl+D, or the end of a pipe or file.
    End,
    /// Ctrl+C at a terminal. Nothing that was typed before it is kept.
    Interrupted,
    /// The reading thread stopped without reporting the end of input.
    Failed,
}

/// Where the lines come from.
#[derive(Debug)]
pub(super) enum Lines {
    Terminal(Terminal),
    /// A pipe or a file. Ctrl+C keeps its default until the first statement
    /// runs, and from then on only cancels a running statement.
    Stream(std::io::Lines<StdinLock<'static>>),
}

/// One answer of the reading thread, and how many drops there had been when the
/// terminal handed it over.
type Read = (usize, Option<std::io::Result<String>>);

/// The reading thread and the Ctrl+C that competes with it.
#[derive(Debug)]
pub(super) struct Terminal {
    interrupts: Interrupts,
    /// Asks the thread for one line. It reads nothing that was not asked for,
    /// because a hidden prompt reads the same terminal.
    ask: std::sync::mpsc::Sender<()>,
    lines: tokio::sync::mpsc::UnboundedReceiver<Read>,
    /// Whether the thread still owes a line. Ctrl+C leaves its read waiting,
    /// and the next prompt takes what that read returns.
    owed: bool,
    /// How many times the typed text was dropped.
    drops: Arc<AtomicUsize>,
}

impl Lines {
    /// Must be called inside a tokio runtime, and once in a process.
    pub(super) fn open() -> Result<Self, Diagnostic> {
        let stdin = std::io::stdin();
        if !stdin.is_terminal() {
            return Ok(Self::Stream(stdin.lock().lines()));
        }
        let interrupts = interrupts()?;
        let (ask, asked) = std::sync::mpsc::channel();
        let (send, lines) = tokio::sync::mpsc::unbounded_channel();
        let drops = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&drops);
        std::thread::spawn(move || {
            let mut stdin = stdin.lock();
            while asked.recv().is_ok() {
                if send.send(read_line(&mut stdin, &seen)).is_err() {
                    break;
                }
            }
        });
        Ok(Self::Terminal(Terminal {
            interrupts,
            ask,
            lines,
            owed: false,
            drops,
        }))
    }

    /// Waits for the next line.
    pub(super) async fn next(&mut self) -> Typed {
        match self {
            Self::Terminal(terminal) => terminal.next().await,
            Self::Stream(lines) => lines.next().map_or(Typed::End, Typed::Line),
        }
    }

    /// Waits for the Ctrl+C that asks to cancel a running statement.
    pub(super) async fn interrupted(&mut self) {
        let heard = match self {
            Self::Terminal(terminal) => terminal.interrupts.recv().await.is_some(),
            Self::Stream(_) => tokio::signal::ctrl_c().await.is_ok(),
        };
        if !heard {
            std::future::pending::<()>().await;
        }
    }

    /// Whether Ctrl+C was pressed at a terminal just before the last line, or after it.
    ///
    /// The terminal sends the signal before the line, but this side can hear of
    /// it after the line. A connection that stalls delivers Ctrl+C, a semicolon
    /// and Enter at once, and the statement that Ctrl+C dropped would run.
    pub(super) async fn interrupted_before_sending(&mut self) -> bool {
        match self {
            Self::Terminal(terminal) => {
                let heard = tokio::time::timeout(SIGNAL_LAG, terminal.interrupts.recv()).await;
                matches!(heard, Ok(Some(())))
            }
            Self::Stream(_) => false,
        }
    }

    /// Whether Ctrl+C was pressed at a terminal and nothing has acted on it yet.
    pub(super) fn take_interrupt(&mut self) -> bool {
        match self {
            Self::Terminal(terminal) => {
                matches!(terminal.interrupts.recv().now_or_never(), Some(Some(())))
            }
            Self::Stream(_) => false,
        }
    }
}

impl Terminal {
    async fn next(&mut self) -> Typed {
        loop {
            if !self.owed {
                if self.ask.send(()).is_err() {
                    return Typed::Failed;
                }
                self.owed = true;
            }
            tokio::select! {
                biased;
                _ = self.interrupts.recv() => {
                    self.drops.fetch_add(1, Ordering::SeqCst);
                    return Typed::Interrupted;
                }
                read = self.lines.recv() => {
                    self.owed = false;
                    match read {
                        // Typed before Ctrl+C was heard. Keeping it could run
                        // what the person was just told is gone.
                        Some((drops, Some(Ok(_))))
                            if drops != self.drops.load(Ordering::SeqCst) => {}
                        Some((_, Some(line))) => return Typed::Line(line),
                        Some((_, None)) => return Typed::End,
                        None => return Typed::Failed,
                    }
                }
            }
        }
    }
}

/// Reads one line without its ending, or nothing at the end of the input.
///
/// The terminal driver throws a half-typed line away on Ctrl+C, but it has
/// already handed over what stood before a Ctrl+D in the middle of a line. That
/// part is dropped here when `drops` has moved on since it was read.
fn read_line(input: &mut impl BufRead, drops: &AtomicUsize) -> Read {
    let mut line = Vec::new();
    let mut read_at = drops.load(Ordering::SeqCst);
    loop {
        let bytes = match input.fill_buf() {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return (read_at, Some(Err(error))),
        };
        let now = drops.load(Ordering::SeqCst);
        if now != read_at {
            line.clear();
            read_at = now;
        }
        if bytes.is_empty() && line.is_empty() {
            return (read_at, None);
        }
        let newline = bytes.iter().position(|&byte| byte == b'\n');
        let ended = newline.is_some() || bytes.is_empty();
        let used = newline.map_or(bytes.len(), |at| at + 1);
        line.extend_from_slice(&bytes[..newline.unwrap_or(used)]);
        input.consume(used);
        if newline.is_some() && line.last() == Some(&b'\r') {
            line.pop();
        }
        if ended {
            let text = String::from_utf8(line)
                .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error));
            return (read_at, Some(text));
        }
    }
}

#[cfg(test)]
mod tests;
