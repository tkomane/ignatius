//! Pure PostgreSQL transaction and savepoint SQL helpers.
//!
//! Nothing here connects to a server, reads clocks, or writes files. Savepoint
//! names are validated against PostgreSQL's `NAMEDATALEN - 1` identifier limit
//! (63 UTF-8 bytes) and quoted with [`quote_identifier`].

use crate::query::identifiers::quote_identifier;

/// Maximum savepoint names tracked in session memory per open transaction.
pub const MAX_SAVEPOINTS: usize = 64;

/// Maximum UTF-8 byte length for a PostgreSQL savepoint identifier (`NAMEDATALEN - 1`).
pub const MAX_SAVEPOINT_NAME_BYTES: usize = 63;

/// PostgreSQL transaction isolation levels configurable interactively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationLevel {
    /// PostgreSQL default: each statement sees committed data as of statement start.
    ReadCommitted,
    /// Snapshot at first query of transaction; prevents non-repeatable and phantom reads.
    RepeatableRead,
    /// Strict serializable snapshot isolation (SSI); may fail with 40001 on serialization conflict.
    Serializable,
}

impl IsolationLevel {
    /// Ordered list of selectable PostgreSQL isolation levels.
    pub const ALL: [Self; 3] = [
        Self::ReadCommitted,
        Self::RepeatableRead,
        Self::Serializable,
    ];

    /// Exact PostgreSQL SQL clause for `ISOLATION LEVEL <clause>`.
    #[must_use]
    pub const fn sql_clause(self) -> &'static str {
        match self {
            Self::ReadCommitted => "READ COMMITTED",
            Self::RepeatableRead => "REPEATABLE READ",
            Self::Serializable => "SERIALIZABLE",
        }
    }

    /// Human-readable label shown in pickers, header notices, and connection details.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ReadCommitted => "Read Committed",
            Self::RepeatableRead => "Repeatable Read",
            Self::Serializable => "Serializable",
        }
    }

    /// Plain-English summary shown in Command Palette isolation pickers.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::ReadCommitted => "PostgreSQL default; fresh snapshot per statement",
            Self::RepeatableRead => "Transaction-wide snapshot; consistent multi-query reads",
            Self::Serializable => "Strictest SSI guarantees; retry on 40001 serialization failure",
        }
    }

    /// Compact header badge token (`RC`, `RR`, `SER`).
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::ReadCommitted => "RC",
            Self::RepeatableRead => "RR",
            Self::Serializable => "SER",
        }
    }

    /// Returns `true` when isolation is stricter than PostgreSQL's default `READ COMMITTED`.
    #[must_use]
    pub const fn is_elevated(self) -> bool {
        !matches!(self, Self::ReadCommitted)
    }

    /// Parses PostgreSQL's `SHOW transaction_isolation` / `SHOW default_transaction_isolation` output.
    #[must_use]
    pub fn from_pg_setting(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "read committed" => Some(Self::ReadCommitted),
            "repeatable read" => Some(Self::RepeatableRead),
            "serializable" => Some(Self::Serializable),
            _ => None,
        }
    }
}

/// One explicit PostgreSQL transaction or savepoint operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxOperation {
    /// Start an explicit transaction (`BEGIN`).
    Begin,
    /// Start an explicit transaction with an explicit isolation level (`BEGIN ISOLATION LEVEL ...`).
    BeginWithIsolation(IsolationLevel),
    /// Commit the active open transaction (`COMMIT`).
    Commit,
    /// Roll back the active or failed transaction (`ROLLBACK`).
    Rollback,
    /// Define a named savepoint inside the active transaction (`SAVEPOINT "..."`).
    CreateSavepoint(String),
    /// Roll back to a named savepoint (`ROLLBACK TO SAVEPOINT "..."`).
    RollbackToSavepoint(String),
    /// Release a named savepoint (`RELEASE SAVEPOINT "..."`).
    ReleaseSavepoint(String),
}

impl TxOperation {
    /// Human-readable verb phrase for diagnostics and activity summaries.
    #[must_use]
    pub const fn action_label(&self) -> &'static str {
        match self {
            Self::Begin | Self::BeginWithIsolation(_) => "starting transaction",
            Self::Commit => "committing transaction",
            Self::Rollback => "rolling back transaction",
            Self::CreateSavepoint(_) => "creating savepoint",
            Self::RollbackToSavepoint(_) => "rolling back to savepoint",
            Self::ReleaseSavepoint(_) => "releasing savepoint",
        }
    }
}

/// Formats `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL <LEVEL>`.
#[must_use]
pub fn format_set_session_isolation_sql(level: IsolationLevel) -> String {
    format!(
        "SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL {}",
        level.sql_clause()
    )
}

/// Validates a savepoint name against PostgreSQL's identifier rules and length limit.
///
/// Trims outer ASCII whitespace and refuses empty names, NUL bytes, control
/// characters, and UTF-8 lengths exceeding [`MAX_SAVEPOINT_NAME_BYTES`] (63 bytes).
pub fn validate_savepoint_name(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Savepoint name cannot be empty.");
    }
    if trimmed.contains('\0') {
        return Err("Savepoint name cannot contain NUL bytes.");
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Savepoint name cannot contain control characters.");
    }
    if trimmed.len() > MAX_SAVEPOINT_NAME_BYTES {
        return Err("Savepoint name exceeds PostgreSQL's 63-byte identifier limit.");
    }
    Ok(trimmed.to_owned())
}

/// Builds the exact SQL statement for a transaction or savepoint operation.
///
/// Savepoint identifiers are validated and safely double-quoted using
/// [`quote_identifier`].
pub fn build_tx_sql(op: &TxOperation) -> Result<String, &'static str> {
    match op {
        TxOperation::Begin => Ok("BEGIN".to_owned()),
        TxOperation::BeginWithIsolation(level) => {
            Ok(format!("BEGIN ISOLATION LEVEL {}", level.sql_clause()))
        }
        TxOperation::Commit => Ok("COMMIT".to_owned()),
        TxOperation::Rollback => Ok("ROLLBACK".to_owned()),
        TxOperation::CreateSavepoint(name) => {
            let valid = validate_savepoint_name(name)?;
            Ok(format!("SAVEPOINT {}", quote_identifier(&valid)))
        }
        TxOperation::RollbackToSavepoint(name) => {
            let valid = validate_savepoint_name(name)?;
            Ok(format!(
                "ROLLBACK TO SAVEPOINT {}",
                quote_identifier(&valid)
            ))
        }
        TxOperation::ReleaseSavepoint(name) => {
            let valid = validate_savepoint_name(name)?;
            Ok(format!("RELEASE SAVEPOINT {}", quote_identifier(&valid)))
        }
    }
}

#[cfg(test)]
mod tests;
