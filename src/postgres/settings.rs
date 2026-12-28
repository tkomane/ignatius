//! The settings a session starts with, and how they reach the server.
//!
//! PostgreSQL keeps a session setting until the session ends. A proxy that pools
//! by transaction, such as PgBouncer with `pool_mode = transaction`, does not end
//! it with the client: the next client gets the same server session, setting
//! included, and a read-only one refuses its writes. So there the settings go into
//! the transaction of the statement they are meant for, or nowhere. What the client
//! changes later on is refused there ([`Leaves`]). What typed SQL leaves behind is
//! sent as it is, and said afterwards ([`left_behind_note`]).

use crate::connection::{ConnectionTarget, SessionTimeoutKind};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::session_state::Left;
use std::time::Duration;

/// What a session is asked to hold for every statement on it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct SessionSettings {
    pub(super) read_only: bool,
    pub(super) statement_timeout: Option<Duration>,
    pub(super) lock_timeout: Option<Duration>,
    pub(super) idle_in_transaction_session_timeout: Option<Duration>,
    pub(super) search_path: Option<Vec<String>>,
}

impl SessionSettings {
    /// Read-only and nothing else.
    pub(super) const READ_ONLY: Self = Self {
        read_only: true,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
        search_path: None,
    };

    pub(super) fn asked_by(target: &ConnectionTarget) -> Self {
        Self {
            read_only: target.read_only,
            statement_timeout: target.statement_timeout,
            lock_timeout: target.lock_timeout,
            idle_in_transaction_session_timeout: target.idle_in_transaction_session_timeout,
            search_path: target.search_path.clone(),
        }
    }

    /// Adds the caller's own statement limit where none was asked for. Zero is none.
    pub(super) fn limit_statements(&mut self, limit: Duration) {
        if self.statement_timeout.is_none() && !limit.is_zero() {
            self.statement_timeout = Some(limit);
        }
    }

    /// Those that `kept` does not have.
    pub(super) fn without(self, kept: &Self) -> Self {
        fn unless<T>(kept: bool, setting: Option<T>) -> Option<T> {
            setting.filter(|_| !kept)
        }
        Self {
            read_only: self.read_only && !kept.read_only,
            statement_timeout: unless(kept.statement_timeout.is_some(), self.statement_timeout),
            lock_timeout: unless(kept.lock_timeout.is_some(), self.lock_timeout),
            idle_in_transaction_session_timeout: unless(
                kept.idle_in_transaction_session_timeout.is_some(),
                self.idle_in_transaction_session_timeout,
            ),
            search_path: unless(kept.search_path.is_some(), self.search_path),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// SQL that sets them until the session ends.
    pub(super) fn for_session(&self) -> String {
        let mut steps = Vec::new();
        if self.read_only {
            steps.push(crate::connection::format_set_read_only_sql(true).to_owned());
        }
        steps.extend(self.steps());
        steps.join("; ")
    }

    /// SQL that opens a transaction and sets them until it ends.
    pub(super) fn for_transaction(&self, read_only: bool) -> String {
        let begin = if self.read_only || read_only {
            "BEGIN READ ONLY"
        } else {
            "BEGIN"
        };
        std::iter::once(begin.to_owned())
            .chain(
                self.steps()
                    .map(|step| step.replacen("SET ", "SET LOCAL ", 1)),
            )
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Says why they are not set for the session. `known` is false if it could not
    /// be found out whether other clients share it.
    pub(super) fn refused_when_shared(&self, target: &ConnectionTarget, known: bool) -> Diagnostic {
        let names = self.names().join(", ");
        let headline = if known {
            format!(
                "{names} cannot be kept on this connection, because other clients share its server \
                 session"
            )
        } else {
            format!(
                "{names} may not be kept on this connection, because a proxy answers it and may \
                 share its server session"
            )
        };
        let cause = "a proxy that pools by transaction, such as PgBouncer, gives the server \
                     session to another client after each transaction. A setting made on it would \
                     be missing here and would change what that client can do.";
        let (cause, action) = if known {
            (cause.to_owned(), "")
        } else {
            (
                format!(
                    "a second connection, needed to find out, got no answer in time. The pool may \
                     be full. If not, {cause}"
                ),
                "try again when the pool is less busy. Otherwise ",
            )
        };
        // Measured with 1.26.2. No version keeps a time limit for each client.
        let upgrade = if *self == Self::READ_ONLY {
            " PgBouncer 1.26 or later keeps read-only for each client."
        } else {
            ""
        };
        Diagnostic::new(
            DiagnosticKind::Connection,
            headline,
            format!("connecting to {}", target.safe_display()),
        )
        .likely_cause(cause)
        .next_action(format!(
            "{action}connect to PostgreSQL directly or through a pool in session mode, or leave \
             the setting out. `query` and `export` can keep it for one data statement.{upgrade}"
        ))
    }

    /// What was asked for, as PostgreSQL calls it.
    pub(super) fn names(&self) -> Vec<&'static str> {
        [
            (self.read_only, "read-only"),
            (self.statement_timeout.is_some(), "statement_timeout"),
            (self.lock_timeout.is_some(), "lock_timeout"),
            (
                self.idle_in_transaction_session_timeout.is_some(),
                "idle_in_transaction_session_timeout",
            ),
            (self.search_path.is_some(), "search_path"),
        ]
        .into_iter()
        .filter_map(|(asked, name)| asked.then_some(name))
        .collect()
    }

    /// One `SET` for each of them but read-only, which is not written as one.
    fn steps(&self) -> impl Iterator<Item = String> + '_ {
        let limits = [
            (SessionTimeoutKind::Statement, self.statement_timeout),
            (SessionTimeoutKind::Lock, self.lock_timeout),
            (
                SessionTimeoutKind::IdleInTransaction,
                self.idle_in_transaction_session_timeout,
            ),
        ];
        limits
            .into_iter()
            .filter_map(|(kind, limit)| limit.map(|limit| kind.format_set_sql(limit)))
            .chain(
                self.search_path
                    .iter()
                    .map(|schemas| crate::connection::format_set_search_path_sql(schemas)),
            )
    }
}

/// How to find out whether the proxy keeps the setting `name` for each client.
fn probe_for(name: &str) -> Option<Probe> {
    [
        ("TimeZone", ["UTC", "GMT"]),
        ("DateStyle", ["ISO, MDY", "ISO, DMY"]),
        ("IntervalStyle", ["postgres", "iso_8601"]),
        ("application_name", ["ignatius", "ignatius-check"]),
        ("standard_conforming_strings", ["on", "off"]),
        // From PostgreSQL 18.
        ("search_path", ["public", "pg_catalog"]),
        READ_ONLY_PROBE,
    ]
    .into_iter()
    .find(|(kept, _)| kept.eq_ignore_ascii_case(name))
}

/// As [`Leaves::probe`], for what typed SQL left.
pub(super) fn probe_for_left(left: &Left) -> Option<Probe> {
    match left {
        Left::Setting(Some(name)) => probe_for(name),
        _ => None,
    }
}

/// How many things a note names. A script can leave any number.
const NAMED_IN_NOTE: usize = 3;

/// Why it is not known whether other clients get it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Doubt {
    /// The proxy could not be asked.
    Unasked,
    /// The server may still take it back.
    Unfinished,
}

/// Says what typed SQL left on a server session that other clients get too.
///
/// `private` leaves out the names, for SQL that holds values of parameters.
pub(super) fn left_behind_note(left: &[Left], doubt: Option<Doubt>, private: bool) -> String {
    let mut names: Vec<String> = Vec::new();
    for one in left {
        let name = match one {
            Left::Setting(Some(_)) if private => Left::Setting(None).words(),
            named => crate::query::sanitize_for_display(&named.words()),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let more = names.len().saturating_sub(NAMED_IN_NOTE);
    names.truncate(NAMED_IN_NOTE);
    let mut subject = names.join(", ");
    if more > 0 {
        subject.push_str(&format!(" and {more} more"));
    }
    let all = |one: fn(&Left) -> bool| left.iter().all(one);
    let advice = if all(|left| matches!(left, Left::Setting(_) | Left::Role)) {
        "Use SET LOCAL in a transaction."
    } else if all(|left| matches!(left, Left::TemporaryObject(_))) {
        "Use ON COMMIT DROP in a transaction."
    } else if all(|left| matches!(left, Left::AdvisoryLock(_))) {
        "Use pg_advisory_xact_lock in a transaction."
    } else {
        "Connect directly or through a pool in session mode."
    };
    let Some(doubt) = doubt else {
        return format!(
            "{subject} can reach other clients of the proxy or be missing here. {advice}"
        );
    };
    let why = match doubt {
        Doubt::Unasked => {
            "a proxy answers, and a second connection to check it got no answer in time"
        }
        Doubt::Unfinished => "the server had not finished the rest of the SQL in time",
    };
    format!("{subject} may reach other clients or be missing here: {why}. {advice}")
}

/// Something that stays on the server session after the request that made it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Leaves {
    /// A changed or reset setting, by the name PostgreSQL gives it.
    Setting(&'static str),
    ReadOnly,
    Isolation,
    Role,
    /// `LISTEN` and `UNLISTEN`.
    Subscription,
    /// The advisory lock that keeps two migration runners apart.
    MigrationLock,
    HypotheticalIndex,
}

/// A setting that a proxy may keep for each client, with two values it can have.
pub(super) type Probe = (&'static str, [&'static str; 2]);

pub(super) const READ_ONLY_PROBE: Probe = ("default_transaction_read_only", ["on", "off"]);

impl Leaves {
    /// How to find out whether the proxy keeps it for each client. A proxy can only
    /// do that for a setting whose changes PostgreSQL reports, which these are.
    pub(super) fn probe(self) -> Option<Probe> {
        match self {
            Self::ReadOnly => Some(READ_ONLY_PROBE),
            Self::Setting(name) => probe_for(name),
            _ => None,
        }
    }

    /// Says why it was not done. `known` is false if it could not be found out
    /// whether other clients share the server session.
    pub(super) fn refused_when_shared(self, target: &ConnectionTarget, known: bool) -> Diagnostic {
        let undone = match self {
            Self::Setting(name) => format!("{name} was not changed"),
            Self::ReadOnly => "read-only was not changed".to_owned(),
            Self::Isolation => "the isolation level was not changed".to_owned(),
            Self::Role => "ROLE was not changed".to_owned(),
            Self::Subscription => "the subscription to the channel was not changed".to_owned(),
            Self::MigrationLock => "no migration was applied".to_owned(),
            Self::HypotheticalIndex => "no hypothetical index was made".to_owned(),
        };
        let headline = if known {
            format!("{undone}, because other clients share this connection's server session")
        } else {
            format!(
                "{undone}, because a proxy answers this connection and may share its server session"
            )
        };
        let left = match self {
            Self::MigrationLock => {
                "The lock that keeps two runs of `migrate apply` apart could stay there and block \
                 the next run."
            }
            Self::Subscription => {
                "Notifications would then reach that client, or nobody, instead of this one."
            }
            Self::HypotheticalIndex => {
                "The index could show in that client's plans and be missing in this one's."
            }
            _ => "The change would reach that client, and could be missing here.",
        };
        let mut cause = format!(
            "a proxy that pools by transaction, such as PgBouncer, gives the server session to \
             another client after each transaction. {left}"
        );
        let mut action = String::new();
        if !known {
            cause = format!(
                "a second connection, needed to find out, got no answer in time. The pool may be \
                 full. If not, {cause}"
            );
            action.push_str("try again when the pool is less busy. Otherwise ");
        }
        action.push_str("connect to PostgreSQL directly or through a pool in session mode.");
        match self {
            Self::Setting(name) => action.push_str(&format!(
                " To set it for one transaction only, use SET LOCAL {name} after BEGIN."
            )),
            Self::Role => action
                .push_str(" To set it for one transaction only, use SET LOCAL ROLE after BEGIN."),
            Self::ReadOnly => action.push_str(
                " To set it for one transaction only, use BEGIN READ ONLY or BEGIN READ WRITE. \
                 PgBouncer 1.26 or later keeps read-only for each client.",
            ),
            Self::Isolation => action.push_str(
                " To set it for one transaction only, use begin-transaction-isolation, or BEGIN \
                 ISOLATION LEVEL.",
            ),
            Self::Subscription | Self::MigrationLock | Self::HypotheticalIndex => {}
        }
        Diagnostic::new(
            DiagnosticKind::Connection,
            headline,
            format!("using the connection to {}", target.safe_display()),
        )
        .likely_cause(cause)
        .next_action(action)
    }
}

#[cfg(test)]
mod tests;
