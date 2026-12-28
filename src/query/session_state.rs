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
    /// `LISTEN` and `UNLISTEN`.
    Subscription,
    PreparedStatement,
    TemporaryObject,
    AdvisoryLock,
    /// `DECLARE ... WITH HOLD`.
    HeldCursor,
}

impl Left {
    fn setting(name: &str) -> Self {
        Self::Setting(Some(name.to_ascii_lowercase()))
    }

    /// Whether a rollback takes it back.
    const fn is_transactional(&self) -> bool {
        !matches!(self, Self::PreparedStatement | Self::AdvisoryLock)
    }

    /// What to call it in a message.
    pub(crate) fn words(&self) -> String {
        match self {
            Self::Setting(Some(name)) => name.clone(),
            Self::Setting(None) => "a setting".to_owned(),
            Self::EverySetting => "the reset of every setting".to_owned(),
            Self::Role => "the role".to_owned(),
            Self::Subscription => "the subscription to a channel".to_owned(),
            Self::PreparedStatement => "a prepared statement".to_owned(),
            Self::TemporaryObject => "a temporary object".to_owned(),
            Self::AdvisoryLock => "an advisory lock".to_owned(),
            Self::HeldCursor => "a cursor".to_owned(),
        }
    }
}

/// What one statement does about it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Leaves(Vec<Left>),
    /// Puts something back to what the server starts with.
    Resets(Left),
    Savepoint(String),
    RollsBackTo(String),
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

fn step(sql: &str) -> Step {
    let all = pieces(sql);
    let Some((first, rest)) = all.split_first() else {
        return Step::Leaves(Vec::new());
    };
    let starts = |words: &[&str]| {
        rest.len() >= words.len() && rest.iter().zip(words).all(|(piece, word)| piece.is(word))
    };
    let left = match first.text.to_ascii_lowercase().as_str() {
        "set" => changed_setting(rest),
        "reset" => {
            return if starts(&["all"]) {
                Step::Leaves(vec![Left::EverySetting])
            } else {
                changed_setting(rest).map_or(Step::Leaves(Vec::new()), Step::Resets)
            };
        }
        "discard" => starts(&["all"]).then_some(Left::EverySetting),
        "listen" => Some(Left::Subscription),
        "unlisten" => return Step::Resets(Left::Subscription),
        "prepare" => (!starts(&["transaction"])).then_some(Left::PreparedStatement),
        "declare" => has(rest, &["with", "hold"]).then_some(Left::HeldCursor),
        "create" => makes_temporary_object(rest).then_some(Left::TemporaryObject),
        "savepoint" => {
            return Step::Savepoint(
                rest.first()
                    .and_then(|name| name.name())
                    .unwrap_or_default(),
            );
        }
        "rollback" => {
            // ROLLBACK [WORK | TRANSACTION] TO [SAVEPOINT] name
            let Some(to) = rest.iter().position(|piece| piece.is("to")) else {
                return Step::Leaves(Vec::new());
            };
            let name = rest[to + 1..].last().and_then(|name| name.name());
            return Step::RollsBackTo(name.unwrap_or_default());
        }
        "select" | "with" | "values" | "insert" | "update" | "delete" | "merge" | "call" | "("
        | "table" => return Step::Leaves(left_by_calls(&all)),
        _ => None,
    };
    Step::Leaves(left.into_iter().collect())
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
    Some(Left::setting(&name))
}

fn has(pieces: &[Piece<'_>], words: &[&str]) -> bool {
    pieces
        .windows(words.len())
        .any(|found| found.iter().zip(words).all(|(piece, word)| piece.is(word)))
}

/// `CREATE [OR REPLACE] [GLOBAL | LOCAL] { TEMP | TEMPORARY } ...`
fn makes_temporary_object(rest: &[Piece<'_>]) -> bool {
    rest.iter()
        .find(|piece| !piece.is_any(&["or", "replace", "global", "local"]))
        .is_some_and(|piece| piece.is_any(&["temp", "temporary"]))
        && !has(rest, &["on", "commit", "drop"])
}

/// What the functions that a data statement calls leave, and `SELECT INTO TEMP`.
fn left_by_calls(all: &[Piece<'_>]) -> Vec<Left> {
    let mut left = Vec::new();
    for (at, piece) in all.iter().enumerate() {
        let rest = &all[at + 1..];
        // After INSERT and MERGE it is a table of that name.
        let names_a_target = at > 0 && all[at - 1].is_any(&["insert", "merge"]);
        if piece.is("into")
            && !names_a_target
            && rest
                .iter()
                .find(|piece| !piece.is_any(&["global", "local"]))
                .is_some_and(|piece| piece.is_any(&["temp", "temporary"]))
        {
            left.push(Left::TemporaryObject);
        }
        let [open, arguments @ ..] = rest else {
            continue;
        };
        if !open.is("(") {
            continue;
        }
        match piece.name().as_deref() {
            Some("set_config") => left.extend(left_by_set_config(arguments)),
            Some(
                "pg_advisory_lock"
                | "pg_advisory_lock_shared"
                | "pg_try_advisory_lock"
                | "pg_try_advisory_lock_shared",
            ) => left.push(Left::AdvisoryLock),
            _ => {}
        }
    }
    left
}

/// `set_config(name, value, is_local)`, from after its parenthesis.
fn left_by_set_config(arguments: &[Piece<'_>]) -> Option<Left> {
    let mut depth = 0_usize;
    let mut commas = 0;
    let mut third = Vec::new();
    for piece in arguments {
        match piece.text {
            "(" | "[" => depth += 1,
            ")" if depth == 0 => break,
            ")" | "]" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                commas += 1;
                continue;
            }
            _ => {}
        }
        if commas == 2 {
            third.push(*piece);
        }
    }
    // Written by position or by name: `true`, `'t'`, `is_local => true`.
    let local = third.last().is_some_and(|value| {
        value.is("true")
            || value.literal().is_some_and(|value| {
                ["t", "true", "y", "yes", "on", "1"].contains(&&*value.to_ascii_lowercase())
            })
    });
    let name = match arguments {
        [name, comma, ..] if comma.is(",") => name.literal(),
        _ => None,
    };
    (!local).then(|| Left::Setting(name.map(|name| name.to_ascii_lowercase())))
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

#[derive(Debug)]
enum Entry {
    Left(Left),
    Savepoint(String),
}

/// Follows a session, and holds what an open transaction may still take back.
#[derive(Debug, Default)]
pub(crate) struct SessionTrace {
    open: Vec<Entry>,
    stays: Vec<Left>,
    /// Whether any of it came from SQL that holds values of parameters.
    private: bool,
    /// Whether a transaction is open.
    busy: bool,
}

/// What is certain to stay.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Traced {
    pub(crate) left: Vec<Left>,
    /// Whether a name in it can be the value of a parameter.
    pub(crate) private: bool,
}

impl SessionTrace {
    /// Notes a statement that the server carried out.
    pub(crate) fn ran(&mut self, sql: &str, answered: Answered, private: bool) {
        self.busy = !answered.idle;
        self.private |= private;
        let step = step(sql);
        if let Step::RollsBackTo(name) = &step {
            let from = self
                .open
                .iter()
                .rposition(|entry| matches!(entry, Entry::Savepoint(made) if made == name))
                .map_or(self.open.len(), |at| at + 1);
            self.undo(from);
            return;
        }
        if answered.rolled_back {
            self.undo(0);
            self.settle();
            return;
        }
        match step {
            Step::Leaves(left) => self.open.extend(left.into_iter().map(Entry::Left)),
            Step::Resets(left) => {
                let before = self.open.len();
                self.open
                    .retain(|entry| !matches!(entry, Entry::Left(made) if *made == left));
                // Set and reset in one transaction leaves nothing.
                if self.open.len() == before {
                    self.open.push(Entry::Left(left));
                }
            }
            Step::Savepoint(name) => self.open.push(Entry::Savepoint(name)),
            Step::RollsBackTo(_) => {}
        }
        if answered.idle || answered.committed {
            self.settle();
        }
    }

    /// Takes what is certain to stay, each thing once. `None` if that is nothing, or
    /// while a transaction is open.
    pub(crate) fn take(&mut self) -> Option<Traced> {
        if self.busy {
            return None;
        }
        let private = std::mem::take(&mut self.private);
        let left = std::mem::take(&mut self.stays);
        (!left.is_empty()).then_some(Traced { left, private })
    }

    fn undo(&mut self, from: usize) {
        let undone = self.open.split_off(from);
        self.open.extend(
            undone
                .into_iter()
                .filter(|entry| matches!(entry, Entry::Left(left) if !left.is_transactional())),
        );
    }

    fn settle(&mut self) {
        for entry in self.open.drain(..) {
            if let Entry::Left(left) = entry
                && !self.stays.contains(&left)
            {
                self.stays.push(left);
            }
        }
    }
}

#[cfg(test)]
mod tests;
