//! Shell-free entry point of Microsoft's Azure CLI on Windows.
//!
//! No Windows package of it has an `az.exe`. Each has a batch file that starts a
//! Python interpreter with the module `azure.cli`, and this module starts the same
//! interpreter without the batch file, so that no shell reads the command line:
//!
//! | Package | Launcher on `PATH` | Interpreter |
//! | --- | --- | --- |
//! | MSI | `wbin\az.cmd` | `python.exe` in the folder above |
//! | ZIP | `bin\az.cmd` | `python.exe` in the folder above |
//! | `pip`, virtual environment | `Scripts\az.bat` | `python.exe` beside it |
//! | `pip` | `Scripts\az.bat` | `python.exe` in the folder above |
//! | `pip --user` | `Scripts\az.bat` | `python.exe` on `PATH` |
//!
//! In the last two, `az.bat` takes whatever `python` the shell finds first. Here the
//! Python that owns the `Scripts` folder comes before that one.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs `azure.cli` as `python -m` does, but never from the current directory.
///
/// `-m` and `-c` both put that directory first in Python's search. `-P` stops it only
/// from Python 3.11 on, and `-I` would also hide what `pip --user` installed. Nothing
/// is imported from a file before the entry is gone.
const RUN_MODULE: &str = "import sys; sys.path[:] = [p for p in sys.path if p]; \
     import runpy; runpy.run_module('azure.cli', run_name='__main__', alter_sys=True)";

/// What the launcher puts in `AZ_INSTALLER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Installer {
    Msi,
    Zip,
    Pip,
}

/// An installed Azure CLI, found through `PATH` like any other program.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AzureCli {
    /// The batch file that showed where the package is. It is never started.
    pub(crate) launcher: PathBuf,
    pub(crate) installer: Installer,
    /// `None` when the launcher stands alone, such as the shim of a package manager.
    pub(crate) python: Option<PathBuf>,
}

/// Finds the first Azure CLI on `PATH` whose interpreter is known.
///
/// Without one, the first launcher is returned, so that a message can name it.
/// `variable` reads the environment. A relative entry is skipped, because it would
/// let the current directory choose the program.
pub(crate) fn find(variable: impl Fn(&str) -> Option<OsString>) -> Option<AzureCli> {
    let folders: Vec<PathBuf> = std::env::split_paths(&variable("PATH")?)
        .filter(|folder| folder.is_absolute())
        .collect();
    let mut alone = None;
    for folder in &folders {
        match inspect(folder, &folders) {
            Some(cli) if cli.python.is_some() => return Some(cli),
            Some(cli) => alone = alone.or(Some(cli)),
            None => {}
        }
    }
    alone
}

/// Reads the layout around `folder`. Windows prefers `az.bat` to `az.cmd`.
fn inspect(folder: &Path, search: &[PathBuf]) -> Option<AzureCli> {
    let python_in = |folder: &Path| Some(folder.join("python.exe")).filter(|path| path.is_file());
    let above = folder.parent();

    let launcher = folder.join("az.bat");
    if launcher.is_file() {
        let python = python_in(folder)
            .or_else(|| above.and_then(python_in))
            .or_else(|| {
                // `pip --user` keeps its packages beside `Scripts` and has no interpreter.
                let module = above?.join("site-packages/azure/cli/__main__.py");
                let found = || search.iter().find_map(|folder| python_in(folder));
                module.is_file().then(found).flatten()
            });
        return Some(AzureCli {
            launcher,
            installer: Installer::Pip,
            python,
        });
    }

    let launcher = folder.join("az.cmd");
    launcher.is_file().then(|| AzureCli {
        launcher,
        installer: match folder.file_name() {
            Some(name) if name.eq_ignore_ascii_case("wbin") => Installer::Msi,
            _ => Installer::Zip,
        },
        python: above.and_then(python_in),
    })
}

impl Installer {
    /// Builds the command that starts the Azure CLI with `python`.
    ///
    /// Every Python setting in the environment is ignored: the launchers of the MSI
    /// and the ZIP do that with `-I`. For `pip` it is `-E`, which keeps the packages
    /// that `pip --user` installed, although its launcher would read `PYTHONPATH`.
    pub(crate) fn command(self, python: &Path, arguments: &[String]) -> Command {
        let mut command = Command::new(python);
        match self {
            Self::Msi | Self::Zip => command.args(["-IBm", "azure.cli"]),
            Self::Pip => command.args(["-E", "-c", RUN_MODULE]),
        };
        command.args(arguments).env(
            "AZ_INSTALLER",
            match self {
                Self::Msi => "MSI",
                Self::Zip => "ZIP",
                Self::Pip => "PIP",
            },
        );
        command
    }
}

#[cfg(test)]
mod tests;
