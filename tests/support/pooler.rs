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
    /// The same from version 1.26, which keeps read-only for each client.
    #[allow(dead_code)] // Not every test file that includes this one needs it.
    PerTransactionKeepingReadOnly,
    /// `pool_mode = session`: until it disconnects, and then it is reset.
    #[allow(dead_code)] // As above.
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
    let mut read_only = log_in(&mut client, &mut session, pool.lends)?;
    pool.add(session);
    let mut lent: Option<Lent<'_>> = None;
    let mut idle = true;
    while let Some(mut request) = message(&mut client).filter(|request| request[0] != b'X') {
        let mut current = lent.take().unwrap_or_else(|| pool.lend());
        if idle && pool.lends == Lends::PerTransactionKeepingReadOnly {
            let value = if read_only { "on" } else { "off" };
            query(
                current.session(),
                &format!("SET default_transaction_read_only = {value}"),
            )?;
        }
        // The server answers a query or a sync with "ready".
        while !matches!(request[0], b'Q' | b'S') {
            current.session().write_all(&request).ok()?;
            request = message(&mut client)?;
        }
        current.session().write_all(&request).ok()?;
        idle = answers(current.session(), &mut client, &mut read_only)?;
        if idle && pool.lends != Lends::PerClient {
            current.give_back();
        } else {
            lent = Some(current);
        }
    }
    if let Some(mut last) = lent.filter(|_| idle) {
        query(last.session(), "DISCARD ALL")?;
        last.give_back();
    }
    Some(())
}

/// Runs `sql` on a session for the pooler itself.
fn query(session: &mut TcpStream, sql: &str) -> Option<bool> {
    let length = u32::try_from(4 + sql.len() + 1).expect("a short query");
    let request = [b"Q", &length.to_be_bytes()[..], sql.as_bytes(), b"\0"].concat();
    session.write_all(&request).ok()?;
    answers(session, &mut std::io::sink(), &mut false)
}

const READ_ONLY: &[u8] = b"default_transaction_read_only";

/// Passes the login on, and replaces the process ID in the cancellation key as a
/// proxy that lends out sessions does. Says whether the client asked for
/// read-only, which only a pooler that keeps it for each client lets through.
fn log_in(client: &mut TcpStream, session: &mut TcpStream, lends: Lends) -> Option<bool> {
    // The first message has a length and no type byte.
    let mut startup = vec![0; 4];
    client.read_exact(&mut startup).ok()?;
    let length = u32::from_be_bytes(startup[..].try_into().expect("four bytes"));
    startup.resize(length as usize, 0);
    client.read_exact(&mut startup[4..]).ok()?;
    let read_only = startup
        .windows(READ_ONLY.len())
        .any(|part| part == READ_ONLY);
    if read_only && lends != Lends::PerTransactionKeepingReadOnly {
        let fields = b"SFATAL\0VFATAL\0C08P01\0Munsupported startup parameter in options\0\0";
        let length = u32::try_from(4 + fields.len()).expect("a short refusal");
        let refusal = [b"E", &length.to_be_bytes()[..], fields].concat();
        client.write_all(&refusal).ok()?;
        return None;
    }
    session.write_all(&startup).ok()?;
    loop {
        let mut answer = message(session)?;
        if answer[0] == b'K' {
            answer[5] ^= 0x40;
        }
        client.write_all(&answer).ok()?;
        match answer[0] {
            b'Z' => return Some(read_only),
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
/// The server reports a change of read-only on the way.
fn answers(session: &mut impl Read, client: &mut impl Write, read_only: &mut bool) -> Option<bool> {
    loop {
        let answer = message(session)?;
        if answer[0] == b'S' && answer[5..].starts_with(READ_ONLY) {
            *read_only = answer.ends_with(b"\0on\0");
        }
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
