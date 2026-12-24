//! A backup that takes its final name only once it is complete.
//!
//! `pg_dump` empties the file it is given before it connects. It therefore
//! writes to a sibling with the suffix `.partial`, which is renamed when it has
//! succeeded and removed when it has not. An earlier backup stays as it was
//! until then, and a file under the final name is always a complete one.

use super::BackupFormat;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::export::partial_path;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const ATTEMPTED: &str = "backing up database with ignatius backup";

/// A backup in progress, under its partial name.
#[derive(Debug)]
pub struct PendingBackup {
    destination: PathBuf,
    partial: PathBuf,
    directory: bool,
    force: bool,
}

/// Refuses a destination that the finished backup could not take.
///
/// # Errors
///
/// Refuses an existing destination without `force`, and with it one that holds
/// something other than an earlier backup of the same kind. A directory with
/// anything in it is never replaced.
pub fn check_destination(
    destination: &Path,
    format: BackupFormat,
    force: bool,
) -> Result<(), Diagnostic> {
    if destination.symlink_metadata().is_err() {
        return Ok(());
    }
    let shown = destination.display();
    if !force {
        return Err(refusal(
            format!("refusing to overwrite existing file {shown}"),
            "the target output backup file already exists",
            "pass --force to overwrite the file",
        ));
    }
    if format == BackupFormat::Directory {
        let empty = fs::read_dir(destination).is_ok_and(|mut entries| entries.next().is_none());
        if !empty {
            return Err(refusal(
                format!("{shown} exists and is not an empty directory"),
                "--force replaces a file, and never a directory with something in it",
                "choose a new directory, or move this one away first",
            ));
        }
    } else if destination
        .symlink_metadata()
        .is_ok_and(|metadata| !metadata.is_file())
    {
        return Err(refusal(
            format!("{shown} is not a regular file"),
            "a backup is written beside its destination and then takes its place",
            "choose the path of a file",
        ));
    }
    Ok(())
}

impl PendingBackup {
    /// Reserves the partial name, readable by its owner only where the platform
    /// supports that.
    ///
    /// # Errors
    ///
    /// Returns the refusal of [`check_destination`], and refuses a partial name
    /// that is taken or cannot be created or passed on exactly.
    pub fn create(
        destination: &Path,
        format: BackupFormat,
        force: bool,
    ) -> Result<Self, Diagnostic> {
        check_destination(destination, format, force)?;
        let partial = partial_path(destination);
        if partial.to_str().is_none() {
            return Err(refusal(
                format!("the path {} is not valid Unicode", destination.display()),
                "it cannot be passed to pg_dump exactly",
                "choose another path",
            ));
        }
        let directory = format == BackupFormat::Directory;
        let created = if directory {
            create_private_directory(&partial)
        } else {
            crate::platform::create_private_file(&partial).map(drop)
        };
        created.map_err(|error| {
            if partial.symlink_metadata().is_ok() {
                return refusal(
                    format!("{} already exists", partial.display()),
                    "another backup is writing there, or one was killed and left it behind",
                    "wait for the other backup, or remove that partial file if none is running",
                );
            }
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("could not create {}", partial.display()),
                ATTEMPTED,
            )
            .likely_cause(error.to_string())
            .next_action("check the directory's permissions and free space")
        })?;
        Ok(Self {
            destination: destination.to_path_buf(),
            partial,
            directory,
            force,
        })
    }

    /// Where `pg_dump` writes.
    #[must_use]
    pub fn partial(&self) -> &Path {
        &self.partial
    }

    /// Gives the complete backup its final name.
    ///
    /// # Errors
    ///
    /// Reports a backup that is empty, which is removed, and one that could not
    /// be renamed, which stays under its partial name.
    pub fn publish(self) -> Result<(), Diagnostic> {
        let empty = if self.directory {
            fs::read_dir(&self.partial).map(|mut entries| entries.next().is_none())
        } else {
            fs::metadata(&self.partial).map(|metadata| metadata.len() == 0)
        };
        if !matches!(empty, Ok(false)) {
            let partial = self.partial.clone();
            let _ = self.discard();
            return Err(Diagnostic::new(
                DiagnosticKind::ExportInterrupted,
                format!(
                    "pg_dump reported success but wrote nothing to {}",
                    partial.display()
                ),
                ATTEMPTED,
            )
            .next_action("check which pg_dump is first on PATH and whether it can write there"));
        }

        if self.force && self.directory {
            // Succeeds only while it is still empty, and the rename reports the rest.
            let _ = fs::remove_dir(&self.destination);
        }
        let renamed = if self.force && !self.directory {
            fs::rename(&self.partial, &self.destination)
        } else {
            crate::platform::rename_noreplace(&self.partial, &self.destination)
        };
        renamed.map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::ExportInterrupted,
                format!(
                    "the backup is complete but could not be named {}",
                    self.destination.display()
                ),
                ATTEMPTED,
            )
            .likely_cause(error.to_string())
            .next_action(format!("move {} to an unused path", self.partial.display()))
        })
    }

    /// Removes what was written and says what became of the destination.
    #[must_use]
    pub fn discard(self) -> String {
        let removed = if self.directory {
            fs::remove_dir_all(&self.partial)
        } else {
            fs::remove_file(&self.partial)
        };
        let mut said = if self.destination.symlink_metadata().is_ok() {
            format!(
                "{} is unchanged. No new backup was written",
                self.destination.display()
            )
        } else {
            "no backup was written".to_owned()
        };
        if removed.is_err() {
            said.push_str(&format!(
                ". An incomplete one may remain at {}",
                self.partial.display()
            ));
        }
        said
    }
}

fn create_private_directory(path: &Path) -> io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn refusal(headline: String, cause: &str, action: &str) -> Diagnostic {
    Diagnostic::new(DiagnosticKind::Usage, headline, ATTEMPTED)
        .likely_cause(cause)
        .next_action(action)
}
