//! QA contract: the `gcp` and `entra` sign-ins on a computer that has Google's or
//! Microsoft's command line tool for Windows.
//!
//! The real client runs with a `PATH` that holds only what a test puts there. The
//! packages are made up: a launcher leaves a file behind when a shell runs it. Port 1
//! is closed, so no test reaches a server, and none has an account.
//!
//! What only Windows does is tested only there. The tests outside the `windows`
//! module hold on every platform.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ENCRYPTED: &str = "postgres://probe@127.0.0.1:1/probe?sslmode=require";

/// What a batch file does here: it says that it ran, and prints what a token may be.
const BATCH_FILE: &str =
    "@echo off\r\necho ran>\"%~dp0a-shell-ran-this\"\r\necho synthetic-token\r\n";

struct Computer {
    dir: tempfile::TempDir,
    path: Vec<PathBuf>,
    variables: Vec<(&'static str, OsString)>,
}

struct Answer {
    code: Option<i32>,
    err: String,
}

impl Computer {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("a directory"),
            path: Vec::new(),
            variables: Vec::new(),
        }
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let file = self.dir.path().join(name);
        fs::create_dir_all(file.parent().expect("its folder")).expect("folder");
        fs::write(&file, text).expect("file");
        file
    }

    /// Google's layout, without an interpreter. A shell would trip over the name.
    fn package(&self) -> PathBuf {
        self.write("R&D (x86) 100%/google-cloud-sdk/lib/gcloud.py", "");
        let launcher = self.write("R&D (x86) 100%/google-cloud-sdk/bin/gcloud.cmd", BATCH_FILE);
        let bin = launcher.parent().expect("bin");
        bin.parent().expect("the package").to_path_buf()
    }

    /// A computer with that package on `PATH`.
    fn with_package() -> Self {
        let mut computer = Self::new();
        computer.path.push(computer.package().join("bin"));
        computer
    }

    fn sign_in(&self, provider: &str, target: &str) -> Answer {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
        for (name, _) in std::env::vars_os() {
            let upper = name.to_string_lossy().to_uppercase();
            if upper.starts_with("PG") || upper.starts_with("CLOUDSDK_") || upper == "VIRTUAL_ENV" {
                command.env_remove(name);
            }
        }
        let output = command
            .current_dir(self.dir.path())
            .env("IGNATIUS_CONFIG_DIR", self.dir.path().join("config"))
            .env("IGNATIUS_DATA_DIR", self.dir.path().join("data"))
            .env("PATH", std::env::join_paths(&self.path).expect("PATH"))
            .envs(self.variables.iter().map(|(name, value)| (name, value)))
            .args(["query", "--auth", provider, target, "-c", "SELECT 1"])
            .output()
            .expect("run ignatius");
        Answer {
            code: output.status.code(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    /// No batch file of this computer was started.
    fn no_shell_ran(&self) -> bool {
        fn left_behind(folder: &Path) -> bool {
            fs::read_dir(folder).expect("folder").any(|entry| {
                let entry = entry.expect("entry");
                entry.file_name() == OsStr::new("a-shell-ran-this")
                    || (entry.path().is_dir() && left_behind(&entry.path()))
            })
        }
        !left_behind(self.dir.path())
    }
}

#[test]
fn a_gcp_entry_of_your_own_never_falls_back_to_the_package() {
    let computer = Computer::with_package();
    computer.write(
        "config/config.toml",
        "[auth.providers.gcp]\ncommand = [\"ignatius-no-such-tool\"]\n",
    );
    let answer = computer.sign_in("gcp", ENCRYPTED);
    assert_eq!(answer.code, Some(3), "{}", answer.err);
    assert!(
        answer
            .err
            .contains("ignatius-no-such-tool is not installed"),
        "{}",
        answer.err
    );
    assert!(!answer.err.contains("Python"), "{}", answer.err);
    assert!(computer.no_shell_ran());
}

#[test]
fn a_connection_without_tls_is_refused_before_the_package_is_looked_at() {
    let computer = Computer::with_package();
    let answer = computer.sign_in("gcp", "postgres://probe@127.0.0.1:1/probe?sslmode=disable");
    assert_eq!(answer.code, Some(3), "{}", answer.err);
    assert!(answer.err.contains("bearer token"), "{}", answer.err);
    assert!(!answer.err.contains("Python"), "{}", answer.err);
    assert!(computer.no_shell_ran());
}

/// Amazon ships a native program, so a batch file of that name means nothing.
#[test]
fn the_aws_provider_still_looks_for_a_program_only() {
    let mut computer = Computer::new();
    let launcher = computer.write("tools/bin/aws.cmd", BATCH_FILE);
    computer.path = vec![launcher.parent().expect("bin").to_path_buf()];
    let answer = computer.sign_in("aws", ENCRYPTED);
    assert_eq!(answer.code, Some(3), "{}", answer.err);
    let expected = "aws is not installed, or is not on the path";
    assert!(answer.err.contains(expected), "{}", answer.err);
    assert!(computer.no_shell_ran());
}

#[test]
fn an_entra_entry_of_your_own_never_falls_back_to_the_package() {
    let mut computer = Computer::new();
    let launcher = computer.write("venv/Scripts/az.bat", BATCH_FILE);
    computer.path = vec![launcher.parent().expect("Scripts").to_path_buf()];
    computer.write(
        "config/config.toml",
        "[auth.providers.entra]\ncommand = [\"ignatius-no-such-tool\"]\n",
    );
    let answer = computer.sign_in("entra", ENCRYPTED);
    assert_eq!(answer.code, Some(3), "{}", answer.err);
    let expected = "ignatius-no-such-tool is not installed";
    assert!(answer.err.contains(expected), "{}", answer.err);
    assert!(!answer.err.contains("python.exe"), "{}", answer.err);
    assert!(computer.no_shell_ran());
}

/// Elsewhere Google's package has a real `gcloud`, so a Windows one means nothing.
#[cfg(not(windows))]
#[test]
fn the_windows_package_is_not_used_on_another_system() {
    let computer = Computer::with_package();
    let answer = computer.sign_in("gcp", ENCRYPTED);
    assert_eq!(answer.code, Some(3), "{}", answer.err);
    assert!(
        answer.err.contains("gcloud is not installed"),
        "{}",
        answer.err
    );
}

#[cfg(windows)]
mod windows {
    use super::*;

    const NO_PYTHON: &str = "gcloud is installed, but its Python interpreter was not found";
    const NOT_INSTALLED: &str = "gcloud is not installed, or is not on the path";

    /// The client itself stands in for Python. It refuses `gcloud`'s command line
    /// and names the first part that it does not know, which is how a test sees it.
    fn bring_an_interpreter(package: &Path) {
        let python = package.join("platform/bundledpython/python.exe");
        fs::create_dir_all(python.parent().expect("its folder")).expect("folder");
        fs::copy(env!("CARGO_BIN_EXE_ignatius"), python).expect("a program");
    }

    /// Writes one layout of the Azure CLI under a name that a shell would trip over.
    /// The client stands in for its Python. Returns the folder that goes on `PATH`.
    fn azure_cli(computer: &Computer, launcher: &str, python: Option<&str>) -> PathBuf {
        let root = "R&D (x86) 100%/azure";
        if let Some(python) = python {
            let python = computer.dir.path().join(root).join(python);
            fs::create_dir_all(python.parent().expect("its folder")).expect("folder");
            fs::copy(env!("CARGO_BIN_EXE_ignatius"), python).expect("a program");
        }
        let launcher = computer.write(&format!("{root}/{launcher}"), BATCH_FILE);
        launcher.parent().expect("its folder").to_path_buf()
    }

    #[test]
    fn each_azure_cli_starts_with_its_own_python_and_without_a_shell() {
        for (launcher, python, flag) in [
            ("wbin/az.cmd", "python.exe", "'-I'"),
            ("bin/az.cmd", "python.exe", "'-I'"),
            ("Scripts/az.bat", "Scripts/python.exe", "'-E'"),
            ("Scripts/az.bat", "python.exe", "'-E'"),
        ] {
            let mut computer = Computer::new();
            computer.path = vec![azure_cli(&computer, launcher, Some(python))];
            let answer = computer.sign_in("entra", ENCRYPTED);
            assert_eq!(answer.code, Some(5), "{launcher}: {}", answer.err);
            let expected = format!("unexpected argument {flag}");
            assert!(answer.err.contains(&expected), "{launcher}: {}", answer.err);
            assert!(computer.no_shell_ran(), "{launcher}");
        }
    }

    /// Whoever has Microsoft's installer keeps signing in with it, whatever lies in the
    /// folders before it, and however the installer's own folder is written.
    #[test]
    fn a_launcher_without_python_does_not_hide_the_installed_azure_cli() {
        let mut computer = Computer::new();
        let shims = azure_cli(&computer, "other/shims/az.cmd", None);
        let wbin = azure_cli(&computer, "wbin/az.cmd", Some("python.exe"));
        let missing = computer.dir.path().join("not there");
        for written in [wbin.clone(), wbin.join("")] {
            computer.path = vec![missing.clone(), shims.clone(), written];
            let answer = computer.sign_in("entra", ENCRYPTED);
            assert_eq!(answer.code, Some(5), "{}", answer.err);
            assert!(
                answer.err.contains("unexpected argument '-I'"),
                "{}",
                answer.err
            );
            assert!(computer.no_shell_ran());
        }
    }

    #[test]
    fn an_azure_cli_without_python_is_named_and_not_started() {
        let mut computer = Computer::new();
        let shims = azure_cli(&computer, "shims/az.cmd", None);
        computer.path = vec![shims];
        let answer = computer.sign_in("entra", ENCRYPTED);
        assert_eq!(answer.code, Some(3), "{}", answer.err);
        let expected = "az is on the path, but the Python that runs it was not found";
        assert!(answer.err.contains(expected), "{}", answer.err);
        assert!(computer.no_shell_ran());
    }

    #[test]
    fn an_azure_cli_relative_to_where_you_stand_is_not_used() {
        let mut computer = Computer::new();
        let bin = azure_cli(&computer, "bin/az.cmd", Some("python.exe"));
        let relative = bin.strip_prefix(computer.dir.path()).expect("inside");
        computer.path = vec![relative.to_path_buf()];
        let answer = computer.sign_in("entra", ENCRYPTED);
        assert_eq!(answer.code, Some(3), "{}", answer.err);
        let expected = "az is not installed, or is not on the path";
        assert!(answer.err.contains(expected), "{}", answer.err);
        assert!(computer.no_shell_ran());
    }

    #[test]
    fn a_package_without_python_is_not_called_missing() {
        let computer = Computer::with_package();
        let answer = computer.sign_in("gcp", ENCRYPTED);
        assert_eq!(answer.code, Some(3), "{}", answer.err);
        assert!(answer.err.contains(NO_PYTHON), "{}", answer.err);
        assert!(answer.err.contains("CLOUDSDK_PYTHON"), "{}", answer.err);
        assert!(computer.no_shell_ran());
    }

    #[test]
    fn the_package_starts_with_its_own_python_and_whole_arguments() {
        let mut computer = Computer::with_package();
        bring_an_interpreter(&computer.package());
        let answer = computer.sign_in("gcp", ENCRYPTED);
        assert_eq!(answer.code, Some(5), "{}", answer.err);
        assert!(
            answer.err.contains("unexpected argument '-S'"),
            "{}",
            answer.err
        );

        // With a virtual environment there is no `-S`, so the script comes first.
        computer.variables = vec![("VIRTUAL_ENV", "synthetic".into())];
        let answer = computer.sign_in("gcp", ENCRYPTED);
        assert_eq!(answer.code, Some(5), "{}", answer.err);
        let script = computer.package().join("lib").join("gcloud.py");
        let expected = format!("unrecognized subcommand '{}'", script.display());
        assert!(answer.err.contains(&expected), "{}", answer.err);
        assert!(computer.no_shell_ran());
    }

    #[test]
    fn a_folder_relative_to_where_you_stand_does_not_choose_the_program() {
        let mut computer = Computer::with_package();
        let bin = computer.path[0].clone();
        let relative = bin.strip_prefix(computer.dir.path()).expect("inside");
        computer.path = vec![relative.to_path_buf()];
        let answer = computer.sign_in("gcp", ENCRYPTED);
        assert_eq!(answer.code, Some(3), "{}", answer.err);
        assert!(answer.err.contains(NOT_INSTALLED), "{}", answer.err);
        assert!(computer.no_shell_ran());
    }

    #[test]
    fn a_package_managers_launcher_is_passed_over_and_not_started() {
        let mut computer = Computer::with_package();
        let shim = computer.write("shims/gcloud.cmd", BATCH_FILE);
        let shims = shim.parent().expect("shims").to_path_buf();
        computer.path.insert(0, shims.clone());
        let answer = computer.sign_in("gcp", ENCRYPTED);
        assert!(answer.err.contains(NO_PYTHON), "{}", answer.err);

        computer.path = vec![shims];
        let answer = computer.sign_in("gcp", ENCRYPTED);
        assert_eq!(answer.code, Some(3), "{}", answer.err);
        assert!(answer.err.contains(NOT_INSTALLED), "{}", answer.err);
        assert!(computer.no_shell_ran());
    }

    #[test]
    fn a_python_that_is_not_there_is_named_as_what_is_missing() {
        let mut computer = Computer::with_package();
        for value in [
            "absent-python",
            "absent-python.exe",
            r"C:\absent\python.exe",
        ] {
            computer.variables = vec![("CLOUDSDK_PYTHON", value.into())];
            let answer = computer.sign_in("gcp", ENCRYPTED);
            assert_eq!(answer.code, Some(3), "{value}: {}", answer.err);
            assert!(answer.err.contains(NO_PYTHON), "{value}: {}", answer.err);
        }
    }

    /// Windows drops a dot or a space at the end of a file name, so each of these
    /// names a batch file. `set CLOUDSDK_PYTHON=C:\python.bat && ignatius` leaves
    /// such a space. The threat model and FR-1111 say that no shell takes part.
    #[test]
    fn no_way_to_write_a_batch_file_makes_it_an_interpreter() {
        for end in ["bat", "CMD", "bat ", "bat.", "cmd ", "cmd. ."] {
            let mut computer = Computer::with_package();
            let name = format!("pyenv/python.{}", end.trim_end_matches([' ', '.']));
            let mut value = computer.write(&name, BATCH_FILE).into_os_string();
            value.push(&end[3..]);
            computer.variables = vec![("CLOUDSDK_PYTHON", value)];
            let answer = computer.sign_in("gcp", ENCRYPTED);
            assert!(
                computer.no_shell_ran(),
                "{end:?} was started through a shell"
            );
            assert_eq!(answer.code, Some(3), "{end:?}: {}", answer.err);
            assert!(answer.err.contains(NO_PYTHON), "{end:?}: {}", answer.err);
        }
    }

    /// These lead to a batch file only for whoever resolves the whole path, or name
    /// its contents instead of the file.
    #[test]
    fn a_detour_to_a_batch_file_starts_no_shell_either() {
        for end in ["/", r"\ \", r"\ \.", r"\.", r"\x\..", "::$DATA", ":python"] {
            let mut computer = Computer::with_package();
            let mut value = computer
                .write("pyenv/python.bat", BATCH_FILE)
                .into_os_string();
            value.push(end);
            computer.variables = vec![("CLOUDSDK_PYTHON", value)];
            let answer = computer.sign_in("gcp", ENCRYPTED);
            assert!(
                computer.no_shell_ran(),
                "{end:?} was started through a shell"
            );
            let refused = [NO_PYTHON, "gcloud could not be run"]
                .iter()
                .any(|message| answer.err.contains(message));
            assert!(refused, "{end:?}: {}", answer.err);
        }
    }

    /// Refusing batch files must not cost anyone a Python that worked.
    #[test]
    fn a_real_python_starts_however_its_name_is_written() {
        let mut computer = Computer::with_package();
        let folder = computer.dir.path().join("Python 3.12.1 (x64)");
        fs::create_dir_all(&folder).expect("folder");
        fs::copy(env!("CARGO_BIN_EXE_ignatius"), folder.join("python.exe")).expect("a program");
        computer.path.push(folder.clone());
        let full = |name: &str| folder.join(name).into_os_string();
        for value in [
            full("python.exe"),
            full("PYTHON.EXE"),
            // `set CLOUDSDK_PYTHON=C:\...\python.exe && ignatius` leaves this space.
            full("python.exe "),
            full("python"),
            r"Python 3.12.1 (x64)/python.exe".into(),
            "python.exe".into(),
            "python".into(),
        ] {
            computer.variables = vec![("CLOUDSDK_PYTHON", value.clone())];
            let answer = computer.sign_in("gcp", ENCRYPTED);
            assert_eq!(answer.code, Some(5), "{value:?}: {}", answer.err);
            assert!(
                answer.err.contains("unexpected argument '-S'"),
                "{value:?}: {}",
                answer.err
            );
        }
        assert!(computer.no_shell_ran());
    }
}
