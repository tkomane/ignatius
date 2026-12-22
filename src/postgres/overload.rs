//! Which routine a call would run, asked of the server before it is sent.
//!
//! A call is SQL text, so PostgreSQL chooses the overload. Its first rule is that
//! a routine with exactly the types of the call wins, and [`is_only_exact_match`]
//! checks that one. The others are not copied here. With `debug_print_parse` on,
//! the server sends the client the parse tree, which holds the OID of the routine
//! it chose. Parsing runs nothing, needs no right to write, and covers `CALL`,
//! which `PREPARE` and `EXPLAIN` do not. Before PostgreSQL 16 the tree leaves a
//! `CALL` out, so there a procedure needs the first rule.
//!
//! The tree also goes to the server's log, so it is asked for only when nothing
//! else decides, and with `NULL` in place of every value given.

#[cfg(test)]
mod tests;

use super::error::from_query_error;
use super::metadata::discover_routines;
use super::notices::Notices;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::identifiers::quote_identifier;
use crate::query::value::sanitize_for_display;
use crate::routine::{
    RoutineArgument, RoutineKind, RoutineSignature, build_routine_call_sql, typed_nulls,
};
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use tokio_postgres::Client;
use tokio_postgres::error::{Severity, SqlState};

/// The settings end with the transaction, and so does anything they print.
const BEGIN_LISTENING: &str = "BEGIN READ ONLY; \
    SET LOCAL debug_pretty_print = off; \
    SET LOCAL client_min_messages = log; \
    SET LOCAL debug_print_parse = on";

/// What the server's parse tree says about a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParsedCall {
    /// No parse tree has arrived.
    Unanswered,
    /// The call runs the routine with this OID.
    Routine(u32),
    /// The text is not a call. PostgreSQL reads `s.mood('ok')` as a cast when
    /// `s.mood` is also a type.
    NoRoutine,
}

/// Picks the parse tree out of the connection's notices while a call is asked
/// about.
#[derive(Debug, Default)]
pub(super) struct ParseListener(Mutex<Option<ParsedCall>>);

impl ParseListener {
    /// Takes a log message meant for a question that is open, and says whether
    /// it did. Such a message is not a notice the user's SQL raised.
    pub(super) fn take(
        &self,
        severity: Option<Severity>,
        message: &str,
        detail: Option<&str>,
    ) -> bool {
        let mut heard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(answer) = heard
            .as_mut()
            .filter(|_| matches!(severity, Some(Severity::Log)))
        else {
            return false;
        };
        // The `ROLLBACK` that follows the call prints a tree as well.
        if *answer == ParsedCall::Unanswered && message == "parse tree:" {
            *answer = called_routine(detail.unwrap_or_default());
        }
        true
    }

    fn open(&self) -> Listening<'_> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(ParsedCall::Unanswered);
        Listening(self)
    }
}

/// An open question, closed when dropped, so an abandoned one hides nothing.
struct Listening<'a>(&'a ParseListener);

impl Listening<'_> {
    fn answer(&self) -> ParsedCall {
        let heard = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        heard.unwrap_or(ParsedCall::Unanswered)
    }
}

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Reads the outermost call from a parse tree. A call is written before its
/// arguments, so it is the first one there.
///
/// PostgreSQL puts a backslash before a space or a line break inside a name,
/// and breaks long lines at the others. No name can therefore look like a field.
fn called_routine(tree: &str) -> ParsedCall {
    let mut words = tree.split([' ', '\n']).filter(|word| !word.is_empty());
    while let Some(word) = words.next() {
        if matches!(word, ":funcid" | ":aggfnoid" | ":winfnoid")
            && let Some(oid) = words.next().and_then(|oid| oid.parse().ok())
        {
            return ParsedCall::Routine(oid);
        }
    }
    ParsedCall::NoRoutine
}

/// Refuses a call that would not run `routine`. Nothing is run to find out.
///
/// Any other error is one the call would meet as well.
pub(super) async fn check(
    client: &Client,
    notices: &Notices,
    routine: &RoutineSignature,
    args: &BTreeMap<String, RoutineArgument>,
) -> Result<(), Diagnostic> {
    match refusal(client, notices, routine, args).await? {
        None => Ok(()),
        Some(reason) => Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("the routine was not called: {reason}"),
            "executing routine",
        )),
    }
}

/// Why this call would not run `routine`, or `None` when it would.
async fn refusal(
    client: &Client,
    notices: &Notices,
    routine: &RoutineSignature,
    args: &BTreeMap<String, RoutineArgument>,
) -> Result<Option<String>, Diagnostic> {
    let overloads = discover_routines(client, Some(&routine.schema), Some(&routine.name)).await?;
    // One dropped and created again since it was listed has a new OID.
    let chosen = overloads
        .iter()
        .find(|overload| overload.oid == routine.oid)
        .or_else(|| {
            overloads
                .iter()
                .find(|overload| overload.identity == routine.identity)
        })
        .map(|overload| overload.oid);
    let others: Vec<_> = overloads
        .iter()
        .filter(|overload| Some(overload.oid) != chosen)
        .map(|overload| overload.identity.as_str())
        .collect();
    if others.is_empty() && !is_also_a_type(client, routine).await? {
        return Ok(None);
    }

    let settled = match chosen {
        Some(oid) => is_only_exact_match(client, routine, oid).await?,
        None => false,
    };
    let begin = if settled {
        "BEGIN READ ONLY"
    } else {
        BEGIN_LISTENING
    };
    let call = question(routine, args);
    let listening = notices.parsed_call.open();
    // Polled in this order, so the three go out together and nothing the driver
    // asks afterwards is printed.
    let (began, parsed, ended) = tokio::join!(
        biased;
        client.batch_execute(begin),
        client.prepare(&call),
        client.batch_execute("ROLLBACK"),
    );
    let answer = listening.answer();
    drop(listening);

    ended.map_err(|error| from_query_error(&error, 1))?;
    let answer = match (began, parsed) {
        (Ok(()), Ok(_)) if settled => return Ok(None),
        (Ok(()), Ok(_)) => answer,
        (Ok(()), Err(error)) if error.code() == Some(&SqlState::AMBIGUOUS_FUNCTION) => {
            return Ok(Some(ambiguous(routine, &others)));
        }
        (Ok(()), Err(error)) => {
            let mut diagnostic = from_query_error(&error, 1);
            // It points into the question, which is not shown.
            diagnostic.position = None;
            return Err(diagnostic);
        }
        (Err(error), _) => {
            let diagnostic = from_query_error(&error, 1);
            if error.as_db_error().is_none() || diagnostic.kind == DiagnosticKind::Cancelled {
                return Err(diagnostic);
            }
            // A server without the settings cannot be asked.
            ParsedCall::Unanswered
        }
    };
    Ok(match answer {
        ParsedCall::Routine(oid) if Some(oid) == chosen => None,
        ParsedCall::Routine(oid) => Some(
            overloads
                .iter()
                .find(|overload| overload.oid == oid)
                .map_or_else(
                    // A call inside an argument of the cast.
                    || read_as_cast(routine),
                    |other| runs_another(routine, &other.identity),
                ),
        ),
        // `CALL` is never a cast, so the server left the call out.
        ParsedCall::NoRoutine if routine.kind == RoutineKind::Procedure => {
            Some(unanswered(routine))
        }
        ParsedCall::NoRoutine => Some(read_as_cast(routine)),
        ParsedCall::Unanswered => Some(unanswered(routine)),
    })
}

/// The call as the server is asked about it. Only types decide which routine
/// runs, so each value is a `NULL` of the same type and stays out of the log.
fn question(routine: &RoutineSignature, args: &BTreeMap<String, RoutineArgument>) -> String {
    let nulls = args
        .keys()
        .map(|key| (key.clone(), RoutineArgument::Null))
        .collect();
    build_routine_call_sql(routine, &nulls)
}

/// Whether the routine with this OID is the only one that has exactly the types
/// the call sends, which makes PostgreSQL choose it.
///
/// Two can have them: a `CALL` also passes a place for each `OUT` parameter, so
/// `OUT b text` and `INOUT b text` look alike. The session reads the type names,
/// because its search path decides what they mean in the call.
async fn is_only_exact_match(
    client: &Client,
    routine: &RoutineSignature,
    oid: u32,
) -> Result<bool, Diagnostic> {
    let Some(nulls) = typed_nulls(routine) else {
        return Ok(false);
    };
    let sent: Vec<_> = nulls
        .iter()
        .map(|null| format!("pg_catalog.pg_typeof({null})::pg_catalog.oid"))
        .collect();
    let types = if routine.kind == RoutineKind::Procedure {
        "coalesce(p.proallargtypes, p.proargtypes::pg_catalog.oid[])"
    } else {
        "p.proargtypes::pg_catalog.oid[]"
    };
    let sql = format!(
        "SELECT pg_catalog.array_agg(p.oid) FROM pg_catalog.pg_proc p \
         JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
         WHERE n.nspname = $1::text AND p.proname = $2::text \
         AND pg_catalog.array_to_string({types}, ',') \
             = pg_catalog.array_to_string(ARRAY[{}]::pg_catalog.oid[], ',')",
        sent.join(", ")
    );
    let row = client
        .query_one(&sql, &[&routine.schema, &routine.name])
        .await
        .map_err(|error| from_query_error(&error, 1))?;
    let exact: Option<Vec<u32>> = row.get(0);
    Ok(exact.is_some_and(|exact| exact == [oid]))
}

/// Whether a type that a call could be read as a cast to has the routine's
/// name. A table's row type is never read that way.
async fn is_also_a_type(client: &Client, routine: &RoutineSignature) -> Result<bool, Diagnostic> {
    let sql = "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_type t \
        JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace \
        WHERE n.nspname = $1::text AND t.typname = $2::text AND t.typrelid = 0)";
    client
        .query_one(sql, &[&routine.schema, &routine.name])
        .await
        .map(|row| row.get(0))
        .map_err(|error| from_query_error(&error, 1))
}

fn runs_another(routine: &RoutineSignature, other: &str) -> String {
    format!(
        "PostgreSQL would run {} instead of {}. {}",
        sanitize_for_display(other),
        sanitize_for_display(&routine.identity),
        advice(routine)
    )
}

fn ambiguous(routine: &RoutineSignature, others: &[&str]) -> String {
    format!(
        "PostgreSQL cannot tell {} from {} in this call. {}",
        sanitize_for_display(&routine.identity),
        sanitize_for_display(&others.join("; ")),
        advice(routine)
    )
}

fn read_as_cast(routine: &RoutineSignature) -> String {
    let name = format!(
        "{}.{}",
        quote_identifier(&routine.schema),
        quote_identifier(&routine.name)
    );
    format!(
        "PostgreSQL would read this as a cast to the type {}, not as a call to {}. Write the call \
         in SQL with a typed value, such as 5::integer",
        sanitize_for_display(&name),
        sanitize_for_display(&routine.identity)
    )
}

fn unanswered(routine: &RoutineSignature) -> String {
    format!(
        "something else is also called {}.{}, and PostgreSQL did not say which one this call would \
         run. Write the call in SQL",
        sanitize_for_display(&routine.schema),
        sanitize_for_display(&routine.name)
    )
}

/// What to do instead. A typed value only helps where the type was open.
fn advice(routine: &RoutineSignature) -> &'static str {
    if typed_nulls(routine).is_none() {
        "Write the call in SQL and give the value a type the other does not take, as in 5::integer"
    } else {
        "Their arguments read the same here, so rename one of them"
    }
}
