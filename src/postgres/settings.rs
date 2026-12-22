//! The settings a session starts with, and how they reach the server.
//!
//! PostgreSQL keeps a session setting until the session ends. A proxy that pools
//! by transaction, such as PgBouncer with `pool_mode = transaction`, does not end
//! it with the client: the next client gets the same server session, setting
//! included, and a read-only one refuses its writes. So there the settings go into
//! the transaction of the statement they are meant for, or nowhere.

use crate::connection::{ConnectionTarget, SessionTimeoutKind};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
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

#[cfg(test)]
mod tests;
