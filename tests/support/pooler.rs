//! A proxy that lends a few server sessions to many clients, as PgBouncer does.
//!
//! CI has no PgBouncer. What matters here is what it does to a session: the next
//! client gets the one that the last client used, with whatever was set on it.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};

/// How long a client has the server session that answers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lends {
    /// `pool_mode = transaction`: until its transaction ends.
    PerTransaction,
    /// `pool_mode = session`: until it disconnects, and then it is reset.
    #[allow(dead_code)] // Not every test file that includes this one needs both.
    PerClient,
}

struct Pool {
    lends: Lends,
    limit: usize,
    state: Mutex<State>,
    returned: Condvar,
}

#[derive(Default)]
struct State {
    /// The one that waited longest is lent first, so a client moves about.
    idle: VecDeque<TcpStream>,
    open: usize,
}

/// A server session in use. One that is not given back is closed.
struct Lent<'a> {
    pool: &'a Pool,
    session: Option<TcpStream>,
}

impl Pool {
    /// Adds a session that has just logged in, unless there are enough.
    fn add(&self, session: TcpStream) {
        let mut state = self.state.lock().expect("pool");
        if state.open < self.limit {
            state.open += 1;
            state.idle.push_back(session);
            self.returned.notify_one();
        }
    }

    fn lend(&self) -> Lent<'_> {
        let mut state = self
            .returned
            .wait_while(self.state.lock().expect("pool"), |state| {
                state.idle.is_empty()
            })
            .expect("pool");
        Lent {
            pool: self,
            session: state.idle.pop_front(),
        }
    }
}

impl Lent<'_> {
    fn session(&mut self) -> &mut TcpStream {
        self.session.as_mut().expect("lent until it is dropped")
    }

    fn give_back(mut self) {
        let session = self.session.take().expect("given back once");
        self.pool
            .state
            .lock()
            .expect("pool")
            .idle
            .push_back(session);
        self.pool.returned.notify_one();
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        if self.session.is_some() {
            self.pool.state.lock().expect("pool").open -= 1;
        }
    }
}

/// Starts a pooler of at most `sessions` server sessions in front of `server`.
pub(crate) fn start(server: &str, sessions: usize, lends: Lends) -> SocketAddr {
    let pool = Arc::new(Pool {
        lends,
        limit: sessions,
        state: Mutex::default(),
        returned: Condvar::new(),
    });
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the pooler");
    let address = listener.local_addr().expect("pooler address");
    let server = server.to_owned();
    std::thread::spawn(move || {
        while let Ok((client, _)) = listener.accept() {
            let session = TcpStream::connect(&server).expect("reach the fixture");
            let pool = Arc::clone(&pool);
            std::thread::spawn(move || serve(client, session, &pool));
        }
    });
    address
}

fn serve(mut client: TcpStream, mut session: TcpStream, pool: &Pool) -> Option<()> {
    log_in(&mut client, &mut session)?;
    pool.add(session);
    let mut lent: Option<Lent<'_>> = None;
    let mut idle = true;
    while let Some(mut request) = message(&mut client).filter(|request| request[0] != b'X') {
        let mut current = lent.take().unwrap_or_else(|| pool.lend());
        // The server answers a query or a sync with "ready".
        while !matches!(request[0], b'Q' | b'S') {
            current.session().write_all(&request).ok()?;
            request = message(&mut client)?;
        }
        current.session().write_all(&request).ok()?;
        idle = answers(current.session(), &mut client)?;
        if idle && pool.lends == Lends::PerTransaction {
            current.give_back();
        } else {
            lent = Some(current);
        }
    }
    if let Some(mut last) = lent.filter(|_| idle) {
        last.session().write_all(b"Q\0\0\0\x10DISCARD ALL\0").ok()?;
        answers(last.session(), &mut std::io::sink())?;
        last.give_back();
    }
    Some(())
}

/// Passes the login on, and replaces the process ID in the cancellation key as a
/// proxy that lends out sessions does.
fn log_in(client: &mut TcpStream, session: &mut TcpStream) -> Option<()> {
    // The first message has a length and no type byte.
    let mut startup = vec![0; 4];
    client.read_exact(&mut startup).ok()?;
    let length = u32::from_be_bytes(startup[..].try_into().expect("four bytes"));
    startup.resize(length as usize, 0);
    client.read_exact(&mut startup[4..]).ok()?;
    session.write_all(&startup).ok()?;
    loop {
        let mut answer = message(session)?;
        if answer[0] == b'K' {
            answer[5] ^= 0x40;
        }
        client.write_all(&answer).ok()?;
        match answer[0] {
            b'Z' => return Some(()),
            // Every authentication request but "ok" (0) and the last SASL message
            // (12) waits for the client.
            b'R' if !matches!(answer[8], 0 | 12) => {
                session.write_all(&message(client)?).ok()?;
            }
            _ => {}
        }
    }
}

/// Passes on answers until the server is ready, and says whether it is idle.
fn answers(session: &mut impl Read, client: &mut impl Write) -> Option<bool> {
    loop {
        let answer = message(session)?;
        client.write_all(&answer).ok()?;
        if answer[0] == b'Z' {
            return Some(answer[5] == b'I');
        }
    }
}

/// One message with its type byte and length, or `None` at the end.
fn message(from: &mut impl Read) -> Option<Vec<u8>> {
    let mut whole = vec![0; 5];
    from.read_exact(&mut whole).ok()?;
    let length = u32::from_be_bytes(whole[1..5].try_into().expect("four bytes"));
    whole.resize(1 + length as usize, 0);
    from.read_exact(&mut whole[5..]).ok()?;
    Some(whole)
}
