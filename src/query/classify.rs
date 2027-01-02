//! Advisory classification of what a statement will do.
//!
//! **This is not a security boundary and must never be described as one.**
//! PostgreSQL permissions, transaction control and server-side read-only
//! settings are the real controls. This exists so the interface can say "this
//! looks like it deletes rows" before it runs, which is a usability feature.
//!
//! What it can get wrong, stated plainly so nobody builds a guarantee on it:
//!
//! - A function call can do anything. `SELECT wipe_everything()` is classified
//!   as reading, because it is a `SELECT`.
//! - `WITH ... DELETE` and other statements that start with a harmless keyword
//!   are handled, but the list of shapes is finite and SQL is not.
//! - A statement built at runtime, or one hidden inside `DO $$ ... $$`, is not
//!   inspected beyond its first keyword.
//! - It over-warns where a string holds SQL after a backslash-quote, such as
//!   `'C:\dir\', 'x; DROP TABLE t; --'`: SQL is read both with
//!   `standard_conforming_strings` on and off, and the more dangerous reading
//!   wins, because the client does not know which the server will use.
//!
//! The classification is deliberately blunt: it looks at leading keywords only.
//! A cleverer version would be wrong in subtler ways, which is worse.

use crate::query::statements::{
    Statement, Strings, legacy_reading, single_statement, split, strip_comments_in, unquoted_text,
};

/// What a statement appears to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Impact {
    /// Appears to read only.
    Read,
    /// Appears to end another session, which undoes its open transaction.
    EndsSession,
    /// Appears to change rows.
    Write,
    /// Appears to change or remove a schema object, or grant rights.
    Structural,
    /// Appears to destroy data or objects outright.
    Destructive,
}

impl Impact {
    /// A short label for the interface. Always a word, never a colour alone.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Read => "reads",
            Self::EndsSession => "ends a session",
            Self::Write => "writes",
            Self::Structural => "changes structure",
            Self::Destructive => "destroys data",
        }
    }

    /// Whether this needs the user to say yes when protection is on.
    #[must_use]
    pub const fn needs_confirmation(self) -> bool {
        !matches!(self, Self::Read)
    }

    /// Whether this is severe enough to be worth typing a word to confirm.
    ///
    /// Reserved for the statements people regret, so that the confirmation stays
    /// meaningful. A prompt that appears constantly is one people learn to
    /// dismiss without reading, which is worse than no prompt.
    #[must_use]
    pub const fn needs_typed_confirmation(self) -> bool {
        matches!(self, Self::Destructive)
    }
}

/// Classifies one statement by its leading keywords, taking the more dangerous
/// of the two string readings.
#[must_use]
pub fn classify(statement: &Statement) -> Impact {
    classify_in(statement, Strings::Standard).max(legacy_impact(&statement.text))
}

/// The strongest impact the reading with `standard_conforming_strings` off adds.
fn legacy_impact(sql: &str) -> Impact {
    legacy_reading(sql)
        .into_iter()
        .flatten()
        .map(|statement| classify_in(&statement, Strings::Legacy))
        .max()
        .unwrap_or(Impact::Read)
}

fn classify_in(statement: &Statement, strings: Strings) -> Impact {
    let impact = classify_words(statement, strings);
    // The one function that is looked for by name, because the activity screen
    // drafts it. A statement that is only planned does not call it, and one that
    // EXPLAIN executes was judged on its own.
    if impact == Impact::Read
        && leading_words(&statement.text, strings)
            .first()
            .is_some_and(|first| first != "explain")
        && calls_terminate(&strip_comments_in(&statement.text, strings))
    {
        return Impact::EndsSession;
    }
    impact
}

/// Whether the text holds a call of `pg_terminate_backend`, quoted or not.
fn calls_terminate(text: &str) -> bool {
    let text = text.to_lowercase();
    text.match_indices("pg_terminate_backend")
        .any(|(at, name)| {
            let rest = &text[at + name.len()..];
            rest.strip_prefix('"')
                .unwrap_or(rest)
                .trim_start()
                .starts_with('(')
        })
}

fn classify_words(statement: &Statement, strings: Strings) -> Impact {
    let words = leading_words(&statement.text, strings);
    let Some(first) = words.first().map(String::as_str) else {
        return Impact::Read;
    };

    // `SELECT ... INTO orders_copy` creates a table. INTO is a reserved word, so
    // outside quotes a query has it nowhere else.
    let creates_a_table = matches!(first, "select" | "with")
        && contains_word(
            &unquoted_text(&statement.text, strings).to_lowercase(),
            "into",
        );

    // A CTE can hide a write in its tail, and that is common enough to handle.
    if first == "with" {
        let text = strip_comments_in(&statement.text, strings).to_lowercase();
        for keyword in ["delete", "update", "insert", "merge"] {
            if contains_word(&text, keyword) {
                return if keyword == "delete" {
                    Impact::Destructive
                } else {
                    Impact::Write
                };
            }
        }
    }
    if creates_a_table {
        return Impact::Structural;
    }
    if first == "with" {
        return Impact::Read;
    }

    // EXPLAIN only plans, unless ANALYZE makes it execute the statement it
    // describes: `EXPLAIN ANALYZE DELETE ...` deletes. Then the statement's
    // own impact applies. Anything the parser cannot read with confidence is
    // treated as a write, as for any unrecognised statement.
    if first == "explain" {
        return match explain_target(&statement.text, strings) {
            ExplainTarget::PlanOnly => Impact::Read,
            ExplainTarget::Executes(target) => classify_in(
                &Statement {
                    text: target,
                    ..statement.clone()
                },
                strings,
            ),
            ExplainTarget::Unclear => Impact::Write,
        };
    }

    match first {
        "drop" | "truncate" => Impact::Destructive,
        "delete" => Impact::Destructive,
        "insert" | "update" | "merge" | "copy" | "upsert" => Impact::Write,
        "alter" | "create" | "grant" | "revoke" | "comment" | "reindex" | "cluster" | "refresh"
        | "vacuum" | "analyze" => Impact::Structural,
        "select" | "show" | "explain" | "table" | "values" | "fetch" | "close" | "declare"
        | "prepare" | "deallocate" | "discard" | "listen" | "unlisten" | "reset" | "set"
        | "begin" | "start" | "commit" | "rollback" | "savepoint" | "release" | "end"
        | "checkpoint" | "do" | "call" => {
            // `do` and `call` can do anything, and are marked as writes for that
            // reason: their bodies are not inspected.
            if matches!(first, "do" | "call") {
                Impact::Write
            } else {
                Impact::Read
            }
        }
        // An unrecognised statement is treated as a write. Assuming the safer
        // reading of something we do not understand is the whole point.
        _ => Impact::Write,
    }
}

/// The strongest impact across a set of statements.
#[must_use]
pub fn classify_all(statements: &[Statement]) -> Impact {
    statements
        .iter()
        .map(classify)
        .max()
        .unwrap_or(Impact::Read)
}

/// The impact of everything PostgreSQL might run for `sql`: each statement, and
/// the whole text read as one message with `standard_conforming_strings` off.
/// Never lower than [`classify_all`] over [`split`].
#[must_use]
pub fn classify_sql(sql: &str) -> Impact {
    classify_all(&split(sql)).max(legacy_impact(sql))
}

/// Whether read-only keeps `sql`, run once, from changing data.
///
/// `query` and `export` run such a statement in a read-only transaction of its
/// own, which also holds behind a proxy that pools by transaction. For the rest,
/// read-only is only a session's default. A script can switch it off, a `DO` or
/// `CALL` can commit and start a writable transaction, and PostgreSQL runs
/// `VACUUM FULL`, `REINDEX` and `ALTER SYSTEM` under it. One data statement can
/// do none of that, so only those are listed, and anything else is `false`.
#[must_use]
pub fn read_only_session_binds(sql: &str) -> bool {
    // Read-only is about data. It does not stop a call that ends a session.
    if calls_terminate(&strip_comments_in(sql, Strings::Standard)) {
        return false;
    }
    single_statement(sql).is_some_and(|statement| {
        leading_words(&statement.text, Strings::Standard)
            .first()
            .is_some_and(|first| {
                matches!(
                    first.as_str(),
                    "with"
                        | "select"
                        | "table"
                        | "values"
                        | "insert"
                        | "update"
                        | "delete"
                        | "merge"
                )
            })
    })
}

/// The first command in `sql` that PostgreSQL carries out in a read-only session,
/// although it rewrites storage, statistics or the server's configuration, or ends
/// a prepared transaction that wrote.
///
/// Checked against PostgreSQL 14 and 18. Read-only is about the rows and the
/// catalogue, so the server refuses every other command that changes something,
/// but not these. Advisory like the rest of this module: it does not see what a
/// function or a `DO` block runs, or that `COPY TO` writes a file on the server.
///
/// `standard_strings` is the server's `standard_conforming_strings`. Without an
/// answer from it, either reading counts.
#[must_use]
pub fn runs_despite_read_only(sql: &str, standard_strings: Option<bool>) -> Option<&'static str> {
    let legacy = legacy_reading(sql).filter(|_| standard_strings != Some(true));
    let standard = (standard_strings != Some(false) || legacy.is_none()).then(|| split(sql));
    let standard = standard
        .into_iter()
        .flatten()
        .map(|statement| (statement, Strings::Standard));
    let legacy = legacy
        .into_iter()
        .flatten()
        .map(|statement| (statement, Strings::Legacy));
    standard.chain(legacy).find_map(|(statement, strings)| {
        let words = leading_words(&statement.text, strings);
        let mut words = words.iter().map(String::as_str);
        Some(match words.next()? {
            "vacuum" => "VACUUM",
            "analyze" | "analyse" => "ANALYZE",
            "reindex" => "REINDEX",
            "cluster" => "CLUSTER",
            "checkpoint" => "CHECKPOINT",
            "alter" if words.next() == Some("system") => "ALTER SYSTEM",
            "commit" if words.next() == Some("prepared") => "COMMIT PREPARED",
            "rollback" if words.next() == Some("prepared") => "ROLLBACK PREPARED",
            _ => return None,
        })
    })
}

/// The sentence a review or refusal of `sqls` adds when only the reading with
/// `standard_conforming_strings` off raised their impact, so that nobody is told
/// flatly that a `SELECT` destroys data.
#[must_use]
pub fn legacy_only_note(sqls: &[&str]) -> Option<String> {
    let standard = sqls
        .iter()
        .flat_map(|sql| split(sql))
        .map(|statement| classify_in(&statement, Strings::Standard))
        .max()
        .unwrap_or(Impact::Read);
    let either = sqls
        .iter()
        .map(|sql| classify_sql(sql))
        .max()
        .unwrap_or(Impact::Read);
    (either > standard).then(|| {
        format!(
            "It {} only if standard_conforming_strings is off; with it on, it {}.",
            either.label(),
            standard.label()
        )
    })
}

/// The leading words of a statement, with comments removed first.
///
/// Removing them first is the point: stopping at a comment would classify
/// `-- note\nDROP TABLE orders` as a read, which is exactly the mistake this
/// module exists to prevent.
fn leading_words(text: &str, strings: Strings) -> Vec<String> {
    let without_comments = strip_comments_in(text, strings);
    let mut words = Vec::new();
    for raw in without_comments.split_whitespace() {
        let word: String = raw
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !word.is_empty() {
            words.push(word.to_lowercase());
        }
        if words.len() >= 4 {
            break;
        }
    }
    words
}

/// Whether a statement asks for a rollback itself, by its first word. PostgreSQL
/// can also answer `COMMIT` with one.
pub(crate) fn asks_to_roll_back(sql: &str) -> bool {
    leading_words(sql, Strings::Standard)
        .first()
        .is_some_and(|word| matches!(word.as_str(), "rollback" | "abort"))
}

/// What an `EXPLAIN` will do with the statement it describes.
enum ExplainTarget {
    /// Plain `EXPLAIN`: the statement is planned, never executed.
    PlanOnly,
    /// `EXPLAIN ANALYZE`: this statement is executed.
    Executes(String),
    /// Syntax the parser cannot read with confidence.
    Unclear,
}

/// Options that only change how a plan is shown, never whether the statement
/// runs. Anything else in the option list, except an ANALYZE switched off, is
/// read as executing, so an unknown or oddly quoted option fails safe.
const PLAN_ONLY_OPTIONS: [&str; 11] = [
    "verbose",
    "costs",
    "settings",
    "generic_plan",
    "buffers",
    "serialize",
    "wal",
    "timing",
    "summary",
    "memory",
    "format",
];

/// Reads both forms PostgreSQL accepts: the legacy words
/// (`EXPLAIN ANALYZE VERBOSE ...`) and the parenthesised option list
/// (`EXPLAIN (ANALYZE, BUFFERS) ...`), where `ANALYZE false`, `off`, `no` or
/// `0` turns execution back off. Comments count as whitespace, as they do for
/// the server, so `EXPLAIN ANALYZE/* note */DELETE` is still read correctly.
fn explain_target(text: &str, strings: Strings) -> ExplainTarget {
    let spaced = strip_comments_in(text, strings);
    let Some(rest) = spaced.trim_start().get("explain".len()..) else {
        return ExplainTarget::Unclear;
    };
    let rest = rest.trim_start();

    if let Some(options) = rest.strip_prefix('(') {
        let Some(close) = options.find(')') else {
            return ExplainTarget::Unclear;
        };
        let (list, tail) = options.split_at(close);
        let mut executes = false;
        for option in list.split(',') {
            let option = option.trim();
            let name_len = option
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(option.len());
            let name = option[..name_len].to_ascii_lowercase();
            let value = option[name_len..]
                .trim()
                .trim_matches(|c| c == '\'' || c == '"')
                .to_ascii_lowercase();
            if matches!(name.as_str(), "analyze" | "analyse") {
                if !matches!(value.as_str(), "false" | "off" | "no" | "0") {
                    executes = true;
                }
            } else if name.is_empty() || !PLAN_ONLY_OPTIONS.contains(&name.as_str()) {
                // A quoted, unicode-escaped or unknown option name.
                executes = true;
            }
        }
        return if executes {
            target_of(&tail[1..])
        } else {
            ExplainTarget::PlanOnly
        };
    }

    let mut analyze = false;
    let mut remainder = rest;
    loop {
        let end = remainder
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(remainder.len());
        match remainder[..end].to_ascii_lowercase().as_str() {
            "analyze" | "analyse" => analyze = true,
            "verbose" => {}
            _ => break,
        }
        remainder = remainder[end..].trim_start();
    }
    if analyze {
        target_of(remainder)
    } else {
        ExplainTarget::PlanOnly
    }
}

/// The executed statement, unless it is another EXPLAIN, which PostgreSQL
/// rejects and which would otherwise make classification recurse.
fn target_of(remainder: &str) -> ExplainTarget {
    // A parenthesised query, `EXPLAIN ANALYZE (SELECT ...)`, is judged by
    // what is inside the parentheses.
    let target = remainder.trim_start_matches(|c: char| c == '(' || c.is_whitespace());
    if target
        .get(.."explain".len())
        .is_some_and(|word| word.eq_ignore_ascii_case("explain"))
    {
        ExplainTarget::Unclear
    } else {
        ExplainTarget::Executes(target.to_owned())
    }
}

/// Whether a keyword appears as a whole word.
fn contains_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|token| token == word)
}

#[cfg(test)]
mod tests;
