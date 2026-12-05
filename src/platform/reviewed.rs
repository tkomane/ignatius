//! Exact content checks for recoverable moves and replacement of reviewed files.

use super::atomic::{open_regular_file, rename_noreplace, stage_file};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{self, Read, Write};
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
        self.matches_file(open_regular_file(path)?)
    }

    fn matches_file(self, file: std::fs::File) -> io::Result<bool> {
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

/// Result of replacing an existing file under a reviewed content version.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReviewedWrite {
    Changed,
    /// New bytes were published. An uncleared hold needs owner attention.
    Written {
        recovery: Option<PathBuf>,
    },
}

const REPLACING: &str = "replacing a reviewed saved query";

fn write_failure(path: &Path, headline: &str, error: io::Error) -> Diagnostic {
    Diagnostic::new(DiagnosticKind::Usage, headline, REPLACING)
        .likely_cause(error.to_string())
        .technical("Destination", path.display().to_string())
        .next_action("inspect the destination before saving again")
}

fn verify_replacement(path: &Path, version: FileVersion) -> Result<bool, Diagnostic> {
    let failed = |error| write_failure(path, "Could not verify the saved query.", error);
    let file = match open_regular_file(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(failed(error)),
    };
    // Moving a Windows read-only entry out of the way would bypass the
    // protection that applies when normal replacement encounters it.
    #[cfg(windows)]
    if file.metadata().map_err(failed)?.permissions().readonly() {
        return Err(write_failure(
            path,
            "Could not replace the read-only saved query.",
            io::Error::from(io::ErrorKind::PermissionDenied),
        ));
    }
    version.matches_file(file).map_err(failed)
}

/// Stage first, then move aside and verify the exact entry being replaced.
/// Both publication and any restoration require a vacant destination.
pub(crate) fn write_reviewed(
    path: &Path,
    contents: &[u8],
    version: FileVersion,
) -> Result<ReviewedWrite, Diagnostic> {
    let staged = stage_file(path, |file| file.write_all(contents))
        .map_err(|error| write_failure(path, "Could not stage the saved query.", error))?;
    let result = publish_reviewed(path, &staged, version, rename_noreplace);
    if !matches!(result, Ok(ReviewedWrite::Written { .. })) {
        let _ = std::fs::remove_file(staged);
    }
    result
}

fn publish_reviewed(
    path: &Path,
    staged: &Path,
    version: FileVersion,
    mut move_exclusively: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<ReviewedWrite, Diagnostic> {
    if !verify_replacement(path, version)? {
        return Ok(ReviewedWrite::Changed);
    }

    // The staged basename is bounded independently of the user's filename.
    // A hold left by an interrupted save must never be opened for writing.
    let mut hold = staged.as_os_str().to_owned();
    hold.push(".previous");
    let hold = PathBuf::from(hold);
    if let Err(error) = move_exclusively(path, &hold) {
        if error.kind() == io::ErrorKind::NotFound {
            return Ok(ReviewedWrite::Changed);
        }
        return Err(
            write_failure(path, "Could not hold the previous saved query.", error)
                .technical("Recovery", hold.display().to_string()),
        );
    }

    // Another writer may have changed the name between preflight and move.
    let failure = match verify_replacement(&hold, version) {
        Ok(false) => Ok(ReviewedWrite::Changed),
        Err(error) => Err(error.technical("Original name", path.display().to_string())),
        Ok(true) => match move_exclusively(staged, path) {
            Ok(()) => {
                // A process with the old entry open may still have written to
                // it. Retain unexpected bytes and report the recovery name.
                let cleared = matches!(version.matches(&hold), Ok(true))
                    && std::fs::remove_file(&hold).is_ok();
                return Ok(ReviewedWrite::Written {
                    recovery: (!cleared).then_some(hold),
                });
            }
            Err(error) => Err(write_failure(
                path,
                "Could not publish the saved query.",
                error,
            )),
        },
    };

    // Preserve an entry that appeared in the publication gap. Retain the
    // displaced file at its recovery name if a no-clobber restore fails.
    move_exclusively(&hold, path).map_err(|error| {
        write_failure(
            path,
            "Could not restore the previous saved query. Check both paths.",
            error,
        )
        .technical("Recovery", hold.display().to_string())
        .next_action(format!(
            "inspect {} and its recovery sibling {} before retrying",
            path.display(),
            hold.display(),
        ))
    })?;
    failure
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
