//! Narrow platform differences.
//!
//! Everything that behaves differently on macOS, Windows and Linux lives here so
//! the rest of the code stays single-path. Where a platform cannot provide a
//! guarantee, this module says so rather than pretending.

use std::io;
use std::path::Path;

mod atomic;
pub(crate) use atomic::{
    create_private_file, open_regular_file, open_writable_regular_file, rename_noreplace,
    write_atomic, write_new_atomic,
};
pub mod font;
mod reviewed;
pub use reviewed::{FileVersion, ReviewedRemoval};
pub(crate) use reviewed::{ReviewedWrite, move_reviewed_file, write_reviewed};

#[cfg(all(windows, target_arch = "x86_64"))]
mod azure_cli;
pub(crate) mod google_cloud_cli;

/// Discover the supported MSI package only after native Entra launch is missing.
pub(crate) fn azure_cli_msi_python() -> io::Result<Option<std::path::PathBuf>> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        azure_cli::installed_python()
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        Ok(None)
    }
}

/// Restricts a file to its owner where the platform supports it.
///
/// On Unix this sets mode `0600` for files and `0700` for directories. On Windows
/// it is a no-op: files created under the per-user roaming profile inherit an ACL
/// that already excludes other standard users, and this project does not claim a
/// stronger guarantee than that. See `docs/security/data-handling.md`.
pub fn restrict_to_owner(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(path)?;
        let mode = if meta.is_dir() { 0o700 } else { 0o600 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Reports whether owner-only permissions can be enforced on this platform.
///
/// `doctor` shows this so the user knows which guarantee actually applies.
#[must_use]
pub const fn enforces_file_permissions() -> bool {
    cfg!(unix)
}

/// Reports whether PostgreSQL Unix-domain sockets are usable on this platform.
#[must_use]
pub const fn supports_unix_sockets() -> bool {
    cfg!(unix)
}

/// Human-readable platform name used in diagnostics and `doctor`.
#[must_use]
pub const fn name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        std::env::consts::OS
    }
}

/// The line ending this platform's text editors expect for generated files.
#[must_use]
pub const fn line_ending() -> &'static str {
    if cfg!(windows) { "\r\n" } else { "\n" }
}

#[cfg(test)]
mod tests;
