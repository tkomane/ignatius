//! Offline cross-platform installation of the bundled Nerd Font Symbols face.
//!
//! Ignatius never contacts the internet to download fonts. Instead, the MIT-licensed
//! `SymbolsNerdFontMono-Regular.ttf` asset is compiled directly into the binary
//! and installed atomically into the current user's local font directory on demand.

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// File name written into the user's font directory.
pub const SYMBOLS_FONT_FILENAME: &str = "SymbolsNerdFontMono-Regular.ttf";

/// Upstream notice distributed with the font embedded in the binary.
pub(crate) const SYMBOLS_FONT_LICENSE: &str =
    include_str!("../../assets/fonts/SYMBOLS_NERD_FONT_LICENSE.txt");

/// Size of the bundled font binary in bytes.
pub const SYMBOLS_FONT_LEN: usize = SYMBOLS_FONT_BYTES.len();

const SYMBOLS_FONT_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/SymbolsNerdFontMono-Regular.ttf");

/// Outcome of installing the bundled Nerd Font Symbols typeface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontInstallOutcome {
    /// Newly written into the user's font directory.
    Installed {
        /// Destination path written on disk.
        path: PathBuf,
        /// Platform-specific instruction so the terminal picks up the font.
        restart_hint: String,
    },
    /// Identical font bytes were already present at the destination.
    AlreadyInstalled {
        /// Existing font path on disk.
        path: PathBuf,
        /// Platform-specific instruction if the current terminal session still needs a reload.
        restart_hint: String,
    },
}

impl FontInstallOutcome {
    /// Path to the installed font file.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Installed { path, .. } | Self::AlreadyInstalled { path, .. } => path,
        }
    }

    /// Human-readable guidance for reloading the font in the active terminal.
    #[must_use]
    pub fn restart_hint(&self) -> &str {
        match self {
            Self::Installed { restart_hint, .. } | Self::AlreadyInstalled { restart_hint, .. } => {
                restart_hint
            }
        }
    }
}

/// Returns the current user's local font directory on macOS, Linux, or Windows.
#[must_use]
pub fn user_font_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        directories::BaseDirs::new().map(|dirs| {
            dirs.data_local_dir()
                .join("Microsoft")
                .join("Windows")
                .join("Fonts")
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        directories::UserDirs::new().and_then(|dirs| dirs.font_dir().map(Path::to_path_buf))
    }
}

/// Returns the destination font path if the bundled font is already installed in
/// the default user font directory.
#[must_use]
pub fn detected_symbols_font() -> Option<PathBuf> {
    user_font_dir().and_then(|dir| detected_symbols_font_in(&dir))
}

/// Returns the destination font path if it exists as a regular file inside `dir`.
#[must_use]
pub fn detected_symbols_font_in(dir: &Path) -> Option<PathBuf> {
    let dest = dir.join(SYMBOLS_FONT_FILENAME);
    match fs::symlink_metadata(&dest) {
        Ok(meta) if meta.is_file() && !is_link(&meta) => Some(dest),
        _ => None,
    }
}

/// Installs the bundled `SymbolsNerdFontMono-Regular.ttf` offline into the
/// current user's font directory and performs best-effort OS font registration.
pub fn install_symbols_font() -> Result<FontInstallOutcome, Diagnostic> {
    let dir = user_font_dir().ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Config,
            "could not determine the user font directory for this platform",
            "installing bundled Nerd Font symbols",
        )
        .likely_cause("HOME or user profile directories are unavailable")
        .next_action("install SymbolsNerdFontMono-Regular.ttf manually or choose Unicode icons")
    })?;
    install_symbols_font_in(&dir, true)
}

/// Installs the bundled `SymbolsNerdFontMono-Regular.ttf` into `dir`.
///
/// Publishes only to an unoccupied name. Identical bytes are idempotent; a
/// different font or a non-regular entry is preserved.
pub fn install_symbols_font_in(
    dir: &Path,
    register_os: bool,
) -> Result<FontInstallOutcome, Diagnostic> {
    fs::create_dir_all(dir).map_err(|err| font_io_error("create", dir, err))?;
    let directory = fs::symlink_metadata(dir).map_err(|err| font_io_error("inspect", dir, err))?;
    if is_link(&directory) || !directory.is_dir() {
        return Err(Diagnostic::new(
            DiagnosticKind::Config,
            format!(
                "refusing symlinked or non-directory font location {}",
                dir.display()
            ),
            "installing bundled Nerd Font symbols",
        )
        .next_action("choose a real font directory owned by your account"));
    }

    let dest = dir.join(SYMBOLS_FONT_FILENAME);
    let mut already_installed = existing_bundle(&dest)?;
    if !already_installed {
        let publication = super::atomic::write_atomic_with(
            &dest,
            |file| {
                file.write_all(SYMBOLS_FONT_BYTES)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    // Set the font service's read permission on our own file
                    // handle before its name becomes visible.
                    file.set_permissions(fs::Permissions::from_mode(0o644))?;
                }
                Ok(())
            },
            super::rename_noreplace,
        );
        if let Err(err) = publication {
            // Another installer can win between inspection and publication.
            // On Windows an occupied directory can report PermissionDenied.
            if (err.kind() == io::ErrorKind::AlreadyExists
                || (cfg!(windows) && err.kind() == io::ErrorKind::PermissionDenied))
                && existing_bundle(&dest)?
            {
                already_installed = true;
            } else {
                return Err(font_io_error("publish", &dest, err));
            }
        }
    }

    let restart_hint = if register_os {
        register_platform_font(dir, &dest)
    } else {
        default_restart_hint().to_owned()
    };
    if already_installed {
        Ok(FontInstallOutcome::AlreadyInstalled {
            path: dest,
            restart_hint,
        })
    } else {
        Ok(FontInstallOutcome::Installed {
            path: dest,
            restart_hint,
        })
    }
}

fn font_io_error(action: &str, path: &Path, err: io::Error) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Config,
        format!("could not {action} {}", path.display()),
        "installing bundled Nerd Font symbols",
    )
    .likely_cause(err.to_string())
    .next_action("check the font directory and its permissions")
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT also covers directory junctions.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

/// Returns false only for a missing destination. Occupied paths always produce
/// either a verified match or an actionable error, never permission to replace.
fn existing_bundle(path: &Path) -> Result<bool, Diagnostic> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(font_io_error("inspect", path, err)),
    };
    let reject_entry = || {
        Diagnostic::new(
            DiagnosticKind::Config,
            format!(
                "refusing symlinked or non-regular font target {}",
                path.display()
            ),
            "installing bundled Nerd Font symbols",
        )
        .next_action("choose a regular font file or move the existing entry before retrying")
    };
    if is_link(&metadata) || !metadata.is_file() {
        return Err(reject_entry());
    }
    if metadata.len() == SYMBOLS_FONT_LEN as u64 {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use rustix::fs::OFlags;
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_FLAG_OPEN_REPARSE_POINT prevents following a replacement link.
            options.custom_flags(0x0020_0000);
        }
        let file = options
            .open(path)
            .map_err(|err| font_io_error("open", path, err))?;
        let opened = file
            .metadata()
            .map_err(|err| font_io_error("inspect", path, err))?;
        if is_link(&opened) || !opened.is_file() {
            return Err(reject_entry());
        }
        let mut bytes = Vec::with_capacity(SYMBOLS_FONT_LEN);
        file.take(SYMBOLS_FONT_LEN as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|err| font_io_error("read", path, err))?;
        if bytes == SYMBOLS_FONT_BYTES {
            return Ok(true);
        }
    }
    Err(Diagnostic::new(
        DiagnosticKind::Config,
        format!("a different font already exists at {}", path.display()),
        "installing bundled Nerd Font symbols",
    )
    .next_action("keep the existing font, or move it yourself before retrying"))
}

fn default_restart_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "Restart your terminal (or open a new window) to pick up Symbols Nerd Font Mono."
    } else if cfg!(target_os = "windows") {
        "Restart Windows Terminal and ensure a Nerd Font or fallback font is active."
    } else {
        "Restart your terminal to pick up Symbols Nerd Font Mono."
    }
}

fn register_platform_font(dir: &Path, dest: &Path) -> String {
    #[cfg(target_os = "linux")]
    {
        let _ = dest;
        match std::process::Command::new("fc-cache")
            .arg("-f")
            .arg(dir)
            .output()
        {
            Ok(out) if out.status.success() => {
                "Font cache refreshed with fc-cache. Restart your terminal to activate icons."
                    .to_owned()
            }
            Ok(_) | Err(_) => {
                "Installed font. Run `fc-cache -f` if needed, then restart your terminal."
                    .to_owned()
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = dir;
        let dest_str = dest.to_string_lossy().into_owned();
        match std::process::Command::new("reg")
            .args([
                "add",
                r"HKCU\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts",
                "/v",
                "Symbols Nerd Font Mono (TrueType)",
                "/t",
                "REG_SZ",
                "/d",
                &dest_str,
                "/f",
            ])
            .output()
        {
            Ok(out) if out.status.success() => {
                "Registered in per-user Windows Fonts. Restart Windows Terminal to activate icons."
                    .to_owned()
            }
            _ => {
                "Installed to Windows user Fonts. Restart Windows Terminal or select Symbols Nerd Font Mono."
                    .to_owned()
            }
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = (dir, dest);
        default_restart_hint().to_owned()
    }
}

#[cfg(test)]
mod tests;
