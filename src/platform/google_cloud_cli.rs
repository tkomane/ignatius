//! Shell-free entry point of Google's Cloud CLI on Windows.
//!
//! The package has no `gcloud.exe`. Its `gcloud.cmd` finds a Python interpreter,
//! sets a few variables and starts `lib/gcloud.py`. This module starts that script
//! without the batch file, so that no shell reads the command line. It does not
//! read `CLOUDSDK_PYTHON_ARGS` or `CLOUDSDK_ENCODING`, which the batch file does.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// An installed package, found through `PATH` like any other program.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct GoogleCloudCli {
    /// The directory that holds `bin`, `lib` and `platform`.
    pub(crate) root: PathBuf,
    /// `None` when the package brings no interpreter and `CLOUDSDK_PYTHON` names none.
    pub(crate) python: Option<PathBuf>,
}

/// Finds the first package whose `bin` directory is on `PATH`.
///
/// `variable` reads the environment. A relative entry is skipped, because it would
/// let the current directory choose the program. A lone `gcloud.cmd`, such as the
/// shim of a package manager, says nothing about where its package is.
pub(crate) fn find(variable: impl Fn(&str) -> Option<OsString>) -> Option<GoogleCloudCli> {
    let root = std::env::split_paths(&variable("PATH")?)
        .filter(|bin| bin.is_absolute() && bin.join("gcloud.cmd").is_file())
        .filter_map(|bin| bin.parent().map(Path::to_path_buf))
        .find(|root| script(root).is_file())?;
    let python = match variable("CLOUDSDK_PYTHON").filter(|value| !value.is_empty()) {
        Some(chosen) => native_program(&chosen),
        None => Some(
            root.join("platform")
                .join("bundledpython")
                .join("python.exe"),
        )
        .filter(|path| path.is_file()),
    };
    Some(GoogleCloudCli { root, python })
}

impl GoogleCloudCli {
    /// Builds the command that starts `lib/gcloud.py` with `python`.
    ///
    /// # Errors
    ///
    /// When the package's directory cannot stand in `PATH`.
    pub(crate) fn command(
        &self,
        python: &Path,
        arguments: &[String],
        variable: impl Fn(&str) -> Option<OsString>,
    ) -> io::Result<Command> {
        let is_set = |name| variable(name).is_some_and(|value| !value.is_empty());
        let inherited = variable("PATH").unwrap_or_default();
        let path = std::env::join_paths(
            std::iter::once(self.root.join("bin").join("sdk"))
                .chain(std::env::split_paths(&inherited)),
        )
        .map_err(io::Error::other)?;

        let mut command = Command::new(python);
        command
            .env("CLOUDSDK_ROOT_DIR", &self.root)
            .env("PATH", path)
            // It can point the interpreter at the library of another one.
            .env_remove("PYTHONHOME");
        if is_set("CLOUDSDK_PYTHON_SITEPACKAGES") || is_set("VIRTUAL_ENV") {
            if !is_set("CLOUDSDK_PYTHON_SITEPACKAGES") {
                command.env("CLOUDSDK_PYTHON_SITEPACKAGES", "1");
            }
        } else {
            command.arg("-S");
        }
        command.arg(script(&self.root)).args(arguments);
        Ok(command)
    }
}

fn script(root: &Path) -> PathBuf {
    root.join("lib").join("gcloud.py")
}

/// The program that `value` names, unless Windows could take it for a batch file.
///
/// Windows starts a batch file through a shell, and it ignores dots and spaces at
/// the end of a name. So this accepts what cannot be one instead of looking for `.bat`:
/// a name that ends in `.exe` or has no dot. `set NAME=value && ...` leaves a space
/// after the value, which is no part of the name.
fn native_program(value: &OsStr) -> Option<PathBuf> {
    let path = Path::new(value.to_str()?.trim_end_matches(' '));
    let name = path.file_name()?.to_str()?;
    (!name.contains('.') || name.to_ascii_lowercase().ends_with(".exe")).then(|| path.to_path_buf())
}

#[cfg(test)]
mod tests;
