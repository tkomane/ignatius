//! The libpq `options` parameter: server settings given with the connection.
//!
//! PostgreSQL reads `options` as command-line switches for the session, such as
//! `-c search_path=app`. This client has settings of its own for a few of them,
//! and applies those as if they had been given under their own name. Anything else
//! is refused by name: leaving it out would run the user's SQL under other settings,
//! or behind a proxy that routes by it, on another database.

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use std::time::Duration;

/// The settings an `options` value asked for that this client can apply.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct ServerOptions {
    pub(super) statement_timeout: Option<Duration>,
    pub(super) lock_timeout: Option<Duration>,
    pub(super) idle_in_transaction_session_timeout: Option<Duration>,
    pub(super) search_path: Option<Vec<String>>,
    pub(super) read_only: bool,
}

impl ServerOptions {
    /// Reads an `options` value. `source` names where it came from.
    ///
    /// No refusal repeats a value: a custom setting can hold a secret.
    pub(super) fn parse(raw: &str, source: &str) -> Result<Self, Diagnostic> {
        let mut out = Self::default();
        let mut words = split(raw).into_iter();
        while let Some(word) = words.next() {
            let setting = match word.strip_prefix("-c") {
                Some("") => words.next().unwrap_or_default(),
                Some(rest) => rest.to_owned(),
                None => match word.strip_prefix("--") {
                    Some(rest) => rest.to_owned(),
                    None => return Err(refused(&word, source)),
                },
            };
            let Some((name, value)) = setting.split_once('=') else {
                return Err(refused(&setting, source));
            };
            // PostgreSQL ignores case and reads a dash as an underscore here.
            let name = name.trim().to_ascii_lowercase().replace('-', "_");
            let invalid = |reason: String| {
                Diagnostic::new(
                    DiagnosticKind::Config,
                    format!("{source} has an invalid {name}: {reason}"),
                    "resolving the connection target",
                )
                .next_action("correct the value, or leave the setting out")
            };
            match name.as_str() {
                "statement_timeout" => {
                    out.statement_timeout = Some(timeout(value).map_err(invalid)?);
                }
                "lock_timeout" => out.lock_timeout = Some(timeout(value).map_err(invalid)?),
                "idle_in_transaction_session_timeout" => {
                    out.idle_in_transaction_session_timeout =
                        Some(timeout(value).map_err(invalid)?);
                }
                "search_path" => {
                    let schemas = super::target::parse_search_path(&fold_unquoted(value));
                    out.search_path = Some(schemas.map_err(invalid)?);
                }
                // `off` is refused below: the role's default can be `on`, and this
                // client has no way to ask for the opposite.
                "default_transaction_read_only"
                    if matches!(
                        value.to_ascii_lowercase().as_str(),
                        "on" | "true" | "yes" | "1"
                    ) =>
                {
                    out.read_only = true;
                }
                _ => return Err(refused(&setting, source)),
            }
        }
        Ok(out)
    }
}

/// Splits as the server does: at whitespace, where a backslash keeps the next
/// character as it is.
fn split(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch.is_ascii_whitespace() {
            words.extend(word.take());
            continue;
        }
        let kept = if ch == '\\' { chars.next() } else { Some(ch) };
        word.get_or_insert_default().extend(kept);
    }
    words.extend(word);
    words
}

/// Lower-cases what stands outside double quotes, as PostgreSQL does with names.
fn fold_unquoted(value: &str) -> String {
    let mut quoted = false;
    value
        .chars()
        .map(|ch| {
            quoted ^= ch == '"';
            if quoted { ch } else { ch.to_ascii_lowercase() }
        })
        .collect()
}

/// Reads a duration as PostgreSQL does, where a bare number is milliseconds.
fn timeout(value: &str) -> Result<Duration, String> {
    const EXPECTED: &str =
        "expected whole milliseconds, or a whole number followed by ms, s, min, h or d";
    let value = value.trim();
    let digits = value
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(value.len());
    let factor = match value[digits..].trim() {
        "" | "ms" => 1,
        "s" => 1_000,
        "min" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        _ => return Err(EXPECTED.to_owned()),
    };
    let number: u64 = value[..digits].parse().map_err(|_| EXPECTED.to_owned())?;
    number
        .checked_mul(factor)
        .map(Duration::from_millis)
        .filter(|limit| *limit <= super::target::MAX_TIMEOUT_DURATION)
        .ok_or_else(|| "the longest limit is 24 hours".to_owned())
}

/// The refusal for a word that this client cannot apply, naming the setting only.
fn refused(word: &str, source: &str) -> Diagnostic {
    let name = word.split('=').next().unwrap_or_default();
    let plain = !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'));
    let what = if plain && word.contains('=') {
        format!("{name:?}")
    } else {
        "a word that is not name=value".to_owned()
    };
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Config,
        format!("{source} holds {what}, which this release cannot apply"),
        "resolving the connection target",
    )
    .likely_cause(
        "going on without it would run your SQL under other settings than you asked for, or on \
         another database",
    );
    if matches!(name, "endpoint" | "project") {
        diagnostic.next_action(
            "if the first part of the host name is already the endpoint's name, remove `options`: \
             the host name is sent with TLS, and the provider finds the database by it. Otherwise \
             use psql for this connection",
        )
    } else {
        diagnostic.next_action(
            "remove it from there, and use SET after connecting where that is enough. `options` \
             can hold -c with statement_timeout, lock_timeout, \
             idle_in_transaction_session_timeout, search_path, or \
             default_transaction_read_only=on",
        )
    }
}

#[cfg(test)]
mod tests;
