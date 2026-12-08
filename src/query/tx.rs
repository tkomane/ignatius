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

/// One explicit PostgreSQL transaction or savepoint operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxOperation {
    /// Start an explicit transaction (`BEGIN`).
    Begin,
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
            Self::Begin => "starting transaction",
            Self::Commit => "committing transaction",
            Self::Rollback => "rolling back transaction",
            Self::CreateSavepoint(_) => "creating savepoint",
            Self::RollbackToSavepoint(_) => "rolling back to savepoint",
            Self::ReleaseSavepoint(_) => "releasing savepoint",
        }
    }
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
