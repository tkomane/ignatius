//! Exact content checks for recoverable moves of reviewed local files.

use super::atomic::{open_regular_file, rename_noreplace};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Content identity of a file that supplied a review.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FileVersion {
    length: u64,
    sha256: [u8; 32],
}

/// Outcome of confirming removal of a reviewed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewedRemoval {
    /// The verified file is now at the recovery path.
    Moved(PathBuf),
    /// The source has different bytes. A new review is required.
    Changed,
}

impl fmt::Debug for FileVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileVersion").finish_non_exhaustive()
    }
}

impl FileVersion {
    pub(crate) fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            length: bytes.len() as u64,
            sha256: Sha256::digest(bytes).into(),
        }
    }

    fn matches(self, path: &Path) -> io::Result<bool> {
        let file = open_regular_file(path)?;
        if file.metadata()?.len() != self.length {
            return Ok(false);
        }
        // Read at most one byte beyond the reviewed size so a growing file can
        // be rejected without repeatedly extending the read or buffering it.
        let mut file = file.take(self.length.saturating_add(1));
        let mut digest = Sha256::new();
        let mut buffer = [0; 8192];
        let mut length = 0;
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            length += count as u64;
            digest.update(&buffer[..count]);
        }
        let sha256: [u8; 32] = digest.finalize().into();
        Ok(length == self.length && sha256 == self.sha256)
    }
}

pub(crate) fn move_reviewed_file(
    source: &Path,
    recovery: PathBuf,
    version: FileVersion,
    attempted: &'static str,
    reopen: &'static str,
) -> Result<ReviewedRemoval, Diagnostic> {
    match version.matches(source) {
        Ok(true) => {}
        Ok(false) => return Ok(ReviewedRemoval::Changed),
        Err(error) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "Could not verify the reviewed file.",
                attempted,
            )
            .likely_cause(error.to_string())
            .next_action(reopen));
        }
    }

    rename_noreplace(source, &recovery).map_err(|error| {
        let occupied = error.kind() == io::ErrorKind::AlreadyExists
            || (cfg!(windows)
                && error.kind() == io::ErrorKind::PermissionDenied
                && recovery.symlink_metadata().is_ok());
        if occupied {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("a recovery entry already exists at {}", recovery.display()),
                attempted,
            )
            .next_action("move the existing .removed entry before retrying")
        } else {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "could not move {} to {}",
                    source.display(),
                    recovery.display()
                ),
                attempted,
            )
            .likely_cause(error.to_string())
            .next_action(reopen)
        }
    })?;
    verify_recovery(source, &recovery, version, attempted, reopen)?;
    Ok(ReviewedRemoval::Moved(recovery))
}

fn verify_recovery(
    source: &Path,
    recovery: &Path,
    version: FileVersion,
    attempted: &'static str,
    reopen: &'static str,
) -> Result<(), Diagnostic> {
    if matches!(version.matches(recovery), Ok(true)) {
        return Ok(());
    }
    // A writer can replace the name between the preflight and rename.
    // Restore the unverified entry only while its original name is free.
    match rename_noreplace(recovery, source) {
        Ok(()) => Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "Could not verify the move. The original name was restored.",
            attempted,
        )
        .next_action(reopen)),
        Err(error) => Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "Could not verify or restore the move. Check both file paths.",
            attempted,
        )
        .likely_cause(error.to_string())
        .next_action("inspect the source and its recovery sibling before retrying")
        .technical("Source", source.display().to_string())
        .technical("Recovery", recovery.display().to_string())),
    }
}

#[cfg(test)]
mod tests;
