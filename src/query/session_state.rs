//! What typed SQL leaves on the server session.
//!
//! A direct connection has its server session to itself, so nothing here matters
//! there. A proxy that pools by transaction gives the session to another client
//! after each transaction, with whatever was left on it. This finds that out from
//! the statement, so that the client can say so once it is certain to stay.
//!
//! Like [`classify`](crate::query::classify), it is advisory. It cannot see into a
//! function, a procedure or a `DO` block.

use crate::query::lexer::{Kind, lexemes};

/// Something that outlasts the transaction it was made in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Left {
    /// A setting, by its name in lower case. `None` if the statement works it out.
    Setting(Option<String>),
    /// `RESET ALL` and `DISCARD ALL`.
    EverySetting,
    Role,
    /// `LISTEN` and `UNLISTEN`, by the channel.
    Subscription(String),
    /// By its name, as are the next two.
    PreparedStatement(String),
    TemporaryObject(String),
    /// `DECLARE ... WITH HOLD`.
    HeldCursor(String),
    /// By the arguments that chose it.
    AdvisoryLock(String),
}

impl Left {
    fn setting(name: &str) -> Self {
        Self::Setting(Some(name.to_ascii_lowercase()))
    }

    /// Whether a rollback takes it back.
    const fn is_transactional(&self) -> bool {
        !matches!(self, Self::PreparedStatement(_) | Self::AdvisoryLock(_))
    }

    /// What to call it in a message.
    pub(crate) fn words(&self) -> String {
        match self {
            Self::Setting(Some(name)) => name.clone(),
            Self::Setting(None) => "a setting".to_owned(),
            Self::EverySetting => "the reset of every setting".to_owned(),
            Self::Role => "the role".to_owned(),
            Self::Subscription(_) => "the subscription to a channel".to_owned(),
            Self::PreparedStatement(_) => "a prepared statement".to_owned(),
            Self::TemporaryObject(_) => "a temporary object".to_owned(),
            Self::AdvisoryLock(_) => "an advisory lock".to_owned(),
            Self::HeldCursor(_) => "a cursor".to_owned(),
        }
    }
}

/// One thing that a statement does about it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    Leaves(Left),
    /// Puts something back to what the server starts with. On its own this is a
    /// change as well: another client can have set it.
    Resets(Left),
    /// Takes back what was made before, and does nothing else.
    Removes(Left),
    RemovesAll(Kinds),
    Savepoint(String),
    /// `RELEASE`. The savepoint is gone, and what came after it is not.
    Releases(String),
}

/// What `DEALLOCATE ALL`, `CLOSE ALL`, `pg_advisory_unlock_all()` and `DISCARD TEMP`
/// remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kinds {
    PreparedStatements,
    Cursors,
    Locks,
    TemporaryObjects,
}

impl Kinds {
    const fn hold(self, left: &Left) -> bool {
        matches!(
            (self, left),
            (Self::PreparedStatements, Left::PreparedStatement(_))
                | (Self::Cursors, Left::HeldCursor(_))
                | (Self::Locks, Left::AdvisoryLock(_))
                | (Self::TemporaryObjects, Left::TemporaryObject(_))
        )
    }
}

impl Act {
    /// Whether a rollback takes it back.
    const fn is_transactional(&self) -> bool {
        match self {
            // PostgreSQL does not open a closed cursor again.
            Self::Removes(Left::HeldCursor(_)) => false,
            Self::Leaves(left) | Self::Resets(left) | Self::Removes(left) => {
                left.is_transactional()
            }
            Self::RemovesAll(kinds) => matches!(kinds, Kinds::TemporaryObjects),
            Self::Savepoint(_) | Self::Releases(_) => true,
        }
    }
}

/// One word, name, literal or sign. White space and comments are left out.
#[derive(Debug, Clone, Copy)]
struct Piece<'a> {
    kind: Kind,
    text: &'a str,
}

impl Piece<'_> {
    /// Whether this is the keyword or sign `word`, which is in lower case.
    fn is(self, word: &str) -> bool {
        matches!(self.kind, Kind::Word | Kind::Symbol | Kind::Operator)
            && self.text.eq_ignore_ascii_case(word)
    }

    fn is_any(self, words: &[&str]) -> bool {
        words.iter().any(|word| self.is(word))
    }

    /// The name this stands for: folded to lower case, or as it was quoted.
    fn name(self) -> Option<String> {
        match self.kind {
            Kind::Word => Some(self.text.to_ascii_lowercase()),
            Kind::QuotedIdentifier => {
                let quoted = self.text.strip_prefix('"')?.strip_suffix('"')?;
                Some(quoted.replace("\"\"", "\""))
            }
            _ => None,
        }
    }

    /// The value of a plain `'...'` literal.
    fn literal(self) -> Option<String> {
        let quoted = self.text.strip_prefix('\'')?.strip_suffix('\'')?;
        (self.kind == Kind::String).then(|| quoted.replace("''", "'"))
    }
}

fn pieces(sql: &str) -> Vec<Piece<'_>> {
    lexemes(sql)
        .filter(|found| {
            !matches!(
                found.kind,
                Kind::Space | Kind::LineComment | Kind::BlockComment
            )
        })
        .map(|found| Piece {
            kind: found.kind,
            text: &sql[found.start..found.end],
        })
        .collect()
}

/// The savepoint that a `ROLLBACK TO` names.
fn rolls_back_to(sql: &str) -> Option<String> {
    let all = pieces(sql);
    // ROLLBACK [WORK | TRANSACTION] TO [SAVEPOINT] name
    let rest = all
        .split_first()
        .filter(|(first, _)| first.is("rollback"))?
        .1;
    rest.iter().find(|piece| piece.is("to"))?;
    rest.last()?.name()
}

fn acts(sql: &str) -> Vec<Act> {
    let all = pieces(sql);
    let Some((first, rest)) = all.split_first() else {
        return Vec::new();
    };
    let next_is = |word| rest.first().is_some_and(|piece| piece.is(word));
    let act = match first.text.to_ascii_lowercase().as_str() {
        "set" => changed_setting(rest).map(|left| {
            if back_to_the_start(&left, rest) {
                Act::Resets(left)
            } else {
                Act::Leaves(left)
            }
        }),
        "reset" if next_is("all") => Some(Act::Leaves(Left::EverySetting)),
        "reset" => changed_setting(rest).map(Act::Resets),
        "discard" if next_is("temp") || next_is("temporary") => {
            Some(Act::RemovesAll(Kinds::TemporaryObjects))
        }
        "discard" => next_is("all").then_some(Act::Leaves(Left::EverySetting)),
        "listen" => Some(Act::Leaves(Left::Subscription(first_name(rest, &[])))),
        // `*` has no name, and stands for every channel.
        "unlisten" => Some(Act::Resets(Left::Subscription(first_name(rest, &[])))),
        "prepare" => (!next_is("transaction"))
            .then(|| Act::Leaves(Left::PreparedStatement(first_name(rest, &[])))),
        "deallocate" => Some(if rest.last().is_some_and(|piece| piece.is("all")) {
            Act::RemovesAll(Kinds::PreparedStatements)
        } else {
            Act::Removes(Left::PreparedStatement(first_name(rest, &["prepare"])))
        }),
        "declare" => has(rest, &["with", "hold"])
            .then(|| Act::Leaves(Left::HeldCursor(first_name(rest, &[])))),
        "close" if next_is("all") => Some(Act::RemovesAll(Kinds::Cursors)),
        "close" => Some(Act::Removes(Left::HeldCursor(first_name(rest, &[])))),
        "drop" => return dropped_objects(rest),
        "create" => {
            // A query fills the table, and can call a function.
            let filled = rest
                .iter()
                .find(|piece| !piece.is_any(BEFORE_TABLE))
                .is_some_and(|piece| piece.is("table"));
            let mut acts = if filled || next_is("materialized") {
                acts_of_calls(&all)
            } else {
                Vec::new()
            };
            acts.extend(temporary_object(rest).map(Act::Leaves));
            return acts;
        }
        "release" => Some(Act::Releases(first_name(rest, &["savepoint"]))),
        "savepoint" => Some(Act::Savepoint(first_name(rest, &[]))),
        "explain" if explain_executes(rest) => return acts_of_calls(&all),
        "select" | "with" | "values" | "insert" | "update" | "delete" | "merge" | "call"
        | "copy" | "table" | "(" => return acts_of_calls(&all),
        _ => None,
    };
    act.into_iter().collect()
}

/// `ANALYZE` among the options, unless it is switched off there.
fn explain_executes(rest: &[Piece<'_>]) -> bool {
    rest.iter()
        .position(|piece| piece.is_any(&["analyze", "analyse"]))
        .is_some_and(|at| {
            !rest.get(at + 1).is_some_and(|value| {
                value.is_any(&["false", "off", "no"]) || matches!(value.text, "0" | "'off'")
            })
        })
}

/// The first name after any of `skipped`, without its schema.
fn first_name(rest: &[Piece<'_>], skipped: &[&str]) -> String {
    let from = rest
        .iter()
        .position(|piece| !piece.is_any(skipped))
        .unwrap_or(rest.len());
    let mut rest = &rest[from..];
    while let [_, dot, more @ ..] = rest
        && dot.is(".")
        && !more.is_empty()
    {
        rest = more;
    }
    rest.first()
        .and_then(|name| name.name())
        .unwrap_or_default()
}

fn in_pg_temp(piece: Piece<'_>) -> bool {
    piece.name().is_some_and(|name| name == "pg_temp")
}

/// `DROP TABLE [IF EXISTS] a, b`. A temporary object is dropped like any other.
fn dropped_objects(rest: &[Piece<'_>]) -> Vec<Act> {
    let Some((kind, names)) = rest.split_first() else {
        return Vec::new();
    };
    if !kind.is_any(TEMPORARY_KINDS) {
        return Vec::new();
    }
    names
        .split(|piece| piece.is(","))
        // With another schema it is another object.
        .filter(|name| {
            !name.iter().any(|piece| piece.is(".")) || name.iter().any(|piece| in_pg_temp(*piece))
        })
        .map(|name| Act::Removes(Left::TemporaryObject(first_name(name, &["if", "exists"]))))
        .collect()
}

/// What follows `SET` or `RESET`. `None` if it ends with the transaction.
fn changed_setting(rest: &[Piece<'_>]) -> Option<Left> {
    let rest = match rest {
        [first, ..] if first.is("local") => return None,
        [first, second, ..] if first.is("session") && second.is("authorization") => {
            return Some(Left::Role);
        }
        [first, second, rest @ ..] if first.is("session") && second.is("characteristics") => {
            let isolation = rest.iter().any(|piece| piece.is("isolation"));
            return Some(Left::setting(if isolation {
                "default_transaction_isolation"
            } else if rest.iter().any(|piece| piece.is("deferrable")) {
                "default_transaction_deferrable"
            } else {
                "default_transaction_read_only"
            }));
        }
        [first, rest @ ..] if first.is("session") => rest,
        _ => rest,
    };
    let (first, rest) = rest.split_first()?;
    let next_is = |word| rest.first().is_some_and(|piece| piece.is(word));
    let plain = !next_is("=") && !next_is("to");
    if plain && first.is_any(&["transaction", "constraints"]) {
        return None;
    }
    if first.is("role") {
        return Some(Left::Role);
    }
    if first.is("time") && next_is("zone") {
        return Some(Left::setting("timezone"));
    }
    if plain && first.is("names") {
        return Some(Left::setting("client_encoding"));
    }
    if plain && first.is("schema") {
        return Some(Left::setting("search_path"));
    }
    let mut name = first.name()?;
    let mut rest = rest;
    while let [dot, part, more @ ..] = rest
        && dot.is(".")
    {
        name = format!("{name}.{}", part.name()?);
        rest = more;
    }
    // These belong to the transaction, whichever way they are set.
    if ["isolation", "read_only", "deferrable"]
        .iter()
        .any(|end| name.strip_prefix("transaction_") == Some(end))
    {
        return None;
    }
    Some(Left::setting(&name))
}

/// Whether `SET` gives back what the server starts with, as `RESET` does.
fn back_to_the_start(left: &Left, rest: &[Piece<'_>]) -> bool {
    rest.last().is_some_and(|value| {
        value.is("default")
            || *left == Left::Role
                && (value.is("none") || value.literal().is_some_and(|role| role == "none"))
            || value.is("local") && has(rest, &["time", "zone"])
    })
}

fn has(pieces: &[Piece<'_>], words: &[&str]) -> bool {
    pieces
        .windows(words.len())
        .any(|found| found.iter().zip(words).all(|(piece, word)| piece.is(word)))
}

/// The words that can stand between `CREATE` and `TABLE` or `VIEW`.
const BEFORE_TABLE: &[&str] = &[
    "or",
    "replace",
    "global",
    "local",
    "temp",
    "temporary",
    "unlogged",
];

/// What can be made in `pg_temp`, and is gone with the session.
const TEMPORARY_KINDS: &[&str] = &[
    "table",
    "view",
    "sequence",
    "function",
    "procedure",
    "aggregate",
    "type",
    "domain",
];

/// `CREATE [OR REPLACE] [GLOBAL | LOCAL] { TEMP | TEMPORARY } ...`, or a name in
/// `pg_temp`.
fn temporary_object(rest: &[Piece<'_>]) -> Option<Left> {
    let kind = rest.iter().position(|piece| !piece.is_any(BEFORE_TABLE))?;
    // After INTO the name comes at once.
    let name = rest[kind..].iter().position(|piece| {
        !piece.is_any(TEMPORARY_KINDS) && !piece.is_any(&["recursive", "if", "not", "exists"])
    })?;
    let name = &rest[kind + name..];
    let temporary = rest[..kind]
        .iter()
        .any(|piece| piece.is_any(&["temp", "temporary"]))
        || matches!(name, [schema, dot, ..] if in_pg_temp(*schema) && dot.is("."));
    if !temporary || has(rest, &["on", "commit", "drop"]) {
        return None;
    }
    Some(Left::TemporaryObject(first_name(name, &[])))
}

/// What the functions that a statement calls do, and `SELECT INTO TEMP`.
fn acts_of_calls(all: &[Piece<'_>]) -> Vec<Act> {
    let mut acts = Vec::new();
    for (at, piece) in all.iter().enumerate() {
        let rest = &all[at + 1..];
        // After INSERT and MERGE it is a table of that name.
        let names_a_target = at > 0 && all[at - 1].is_any(&["insert", "merge"]);
        if piece.is("into") && !names_a_target {
            acts.extend(temporary_object(rest).map(Act::Leaves));
        }
        let [open, rest @ ..] = rest else {
            continue;
        };
        if !open.is("(") {
            continue;
        }
        let lock = || Left::AdvisoryLock(texts(&arguments(rest).concat()));
        match piece.name().as_deref() {
            Some("set_config") => {
                acts.extend(left_by_set_config(&arguments(rest)).map(Act::Leaves));
            }
            Some(
                "pg_advisory_lock"
                | "pg_advisory_lock_shared"
                | "pg_try_advisory_lock"
                | "pg_try_advisory_lock_shared",
            ) => acts.push(Act::Leaves(lock())),
            Some("pg_advisory_unlock" | "pg_advisory_unlock_shared") => {
                acts.push(Act::Removes(lock()));
            }
            Some("pg_advisory_unlock_all") => acts.push(Act::RemovesAll(Kinds::Locks)),
            _ => {}
        }
    }
    acts
}

fn texts(pieces: &[Piece<'_>]) -> String {
    let texts: Vec<_> = pieces.iter().map(|piece| piece.text).collect();
    texts.join(" ")
}

/// The arguments of a call, from after its opening parenthesis.
fn arguments<'a>(rest: &[Piece<'a>]) -> Vec<Vec<Piece<'a>>> {
    let mut depth = 0_usize;
    let mut found = vec![Vec::new()];
    for piece in rest {
        match piece.text {
            "(" | "[" => depth += 1,
            ")" if depth == 0 => break,
            ")" | "]" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                found.push(Vec::new());
                continue;
            }
            _ => {}
        }
        if let Some(last) = found.last_mut() {
            last.push(*piece);
        }
    }
    found
}

/// `set_config(name, value, is_local)`.
fn left_by_set_config(arguments: &[Vec<Piece<'_>>]) -> Option<Left> {
    // Written as `true`, `'t'`, `true::boolean` or `is_local => true`. Anything
    // that has to be worked out counts as false.
    let local = arguments.get(2).is_some_and(|value| {
        let named = value.iter().position(|piece| piece.is_any(&["=>", ":="]));
        let value = &value[named.map_or(0, |at| at + 1)..];
        let cast = value.iter().position(|piece| piece.is("::"));
        matches!(&value[..cast.unwrap_or(value.len())], [value]
        if value.is("true")
            || value.literal().is_some_and(|value| {
                ["t", "true", "y", "yes", "on", "1"]
                    .contains(&&*value.to_ascii_lowercase())
            }))
    });
    let name = match arguments.first().map(Vec::as_slice) {
        Some([name]) => name.literal(),
        _ => None,
    };
    (!local).then(|| Left::Setting(name.map(|name| name.to_ascii_lowercase())))
}

/// Whether any statement in `sql` can leave something.
pub(crate) fn leaves_something(sql: &str) -> bool {
    crate::query::split(sql)
        .iter()
        .any(|statement| !acts(&statement.text).is_empty())
}

/// How the server answered a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Answered {
    /// Whether no transaction is open any more.
    pub(crate) idle: bool,
    /// Whether the command tag was `COMMIT`, which `COMMIT AND CHAIN` gives too.
    pub(crate) committed: bool,
    /// Whether the command tag was `ROLLBACK`.
    pub(crate) rolled_back: bool,
}

/// Follows a session, and holds what an open transaction may still take back.
#[derive(Debug, Default)]
pub(crate) struct SessionTrace {
    open: Vec<Act>,
    stays: Vec<Left>,
    /// Whether any of it came from SQL that holds values of parameters.
    private: bool,
    /// Whether a transaction is open.
    busy: bool,
    /// Whether some of it had not ended when it was noted.
    unsure: bool,
}

/// What stays.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Traced {
    pub(crate) left: Vec<Left>,
    /// Whether a name in it can be the value of a parameter.
    pub(crate) private: bool,
    /// Whether the server may still take some of it back.
    pub(crate) unsure: bool,
}

impl SessionTrace {
    /// Notes a statement that the server carried out.
    pub(crate) fn ran(&mut self, sql: &str, answered: Answered, private: bool) {
        self.busy = !answered.idle;
        self.private |= private;
        if let Some(name) = rolls_back_to(sql) {
            let from = self.savepoint(&name).map_or(self.open.len(), |at| at + 1);
            self.undo(from);
            return;
        }
        if answered.rolled_back {
            self.undo(0);
        } else {
            for act in acts(sql) {
                match act {
                    Act::Releases(name) => self.release(&name),
                    act => self.open.push(act),
                }
            }
        }
        if answered.idle || answered.committed || answered.rolled_back {
            self.settle();
        }
    }

    /// Whether a transaction is open.
    pub(crate) const fn is_open(&self) -> bool {
        self.busy
    }

    /// Notes that the server had not ended what was noted last.
    pub(crate) const fn is_unsure(&mut self) {
        self.unsure = true;
    }

    /// Notes the first `ran` of the statements that were sent as one request. They
    /// share a transaction where the text does not end it.
    pub(crate) fn ran_together(&mut self, sql: &str, ran: usize, idle: bool, private: bool) {
        for statement in crate::query::split(sql).into_iter().take(ran) {
            let first = pieces(&statement.text).first().copied();
            let is = |words: &[&str]| first.is_some_and(|word| word.is_any(words));
            let answered = Answered {
                idle: false,
                committed: is(&["commit", "end"]),
                rolled_back: is(&["rollback", "abort"]),
            };
            self.ran(&statement.text, answered, private);
        }
        self.busy = !idle;
        if idle {
            self.settle();
        }
    }

    /// Notes that a statement failed and that no transaction is open after it, as
    /// when a `COMMIT` finds a deferred constraint broken.
    pub(crate) fn failed_and_idle(&mut self) {
        self.busy = false;
        self.undo(0);
        self.settle();
    }

    /// Takes what is certain to stay, each thing once. `None` if that is nothing, or
    /// while a transaction is open.
    pub(crate) fn take(&mut self) -> Option<Traced> {
        if self.busy {
            return None;
        }
        let private = std::mem::take(&mut self.private);
        let unsure = std::mem::take(&mut self.unsure);
        let left = std::mem::take(&mut self.stays);
        (!left.is_empty()).then_some(Traced {
            left,
            private,
            unsure,
        })
    }

    fn savepoint(&self, name: &str) -> Option<usize> {
        self.open
            .iter()
            .rposition(|act| matches!(act, Act::Savepoint(made) if made == name))
    }

    /// Forgets a savepoint and those made after it.
    fn release(&mut self, name: &str) {
        if let Some(at) = self.savepoint(name) {
            let after = self.open.split_off(at);
            self.open.extend(
                after
                    .into_iter()
                    .filter(|act| !matches!(act, Act::Savepoint(_))),
            );
        }
    }

    fn undo(&mut self, from: usize) {
        let undone = self.open.split_off(from);
        self.open
            .extend(undone.into_iter().filter(|act| !act.is_transactional()));
    }

    fn settle(&mut self) {
        let mut left: Vec<Left> = Vec::new();
        for act in self.open.drain(..) {
            match act {
                Act::Leaves(one) => left.push(one),
                // Set and reset in one transaction leaves nothing.
                Act::Resets(one) => {
                    let before = left.len();
                    let every = one == Left::Subscription(String::new());
                    left.retain(|made| {
                        *made != one && !(every && matches!(made, Left::Subscription(_)))
                    });
                    if left.len() == before {
                        left.push(one);
                    }
                }
                Act::Removes(one) => {
                    if let Some(at) = left.iter().rposition(|made| *made == one) {
                        left.remove(at);
                    }
                }
                Act::RemovesAll(kinds) => left.retain(|made| !kinds.hold(made)),
                Act::Savepoint(_) | Act::Releases(_) => {}
            }
        }
        for one in left {
            if !self.stays.contains(&one) {
                self.stays.push(one);
            }
        }
    }
}

#[cfg(test)]
mod tests;
