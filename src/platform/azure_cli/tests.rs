use super::*;
use std::ffi::OsStr;
use std::fs;

/// Makes empty files below `root`. What a launcher says is never read.
fn files(root: &Path, names: &[&str]) {
    for name in names {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
        fs::write(path, b"marker only").expect("fixture file");
    }
}

fn find_on(entries: &[&Path]) -> Option<AzureCli> {
    let path = std::env::join_paths(entries).expect("fixture PATH");
    find(|name| (name == "PATH").then(|| path.clone()))
}

const USER_MODULE: &str = "site-packages/azure/cli/__main__.py";

#[test]
fn each_layout_leads_to_the_interpreter_that_holds_the_module() {
    for (names, folder, launcher, installer, python) in [
        (
            &["wbin/az.cmd", "wbin/az", "python.exe"][..],
            "wbin",
            "az.cmd",
            Installer::Msi,
            "python.exe",
        ),
        (
            &["bin/az.cmd", "python.exe"],
            "bin",
            "az.cmd",
            Installer::Zip,
            "python.exe",
        ),
        (
            // A virtual environment, with a Python above it that is not its own.
            &["Scripts/az.bat", "Scripts/python.exe", "python.exe"],
            "Scripts",
            "az.bat",
            Installer::Pip,
            "Scripts/python.exe",
        ),
        (
            &["Scripts/az.bat", "Scripts/az", "python.exe"],
            "Scripts",
            "az.bat",
            Installer::Pip,
            "python.exe",
        ),
        (
            &["Scripts/az.bat", "Scripts/az.cmd", "python.exe"],
            "Scripts",
            "az.bat",
            Installer::Pip,
            "python.exe",
        ),
    ] {
        let temp = tempfile::tempdir().expect("test directory");
        let root = temp.path().join("R&D (x86) 100% n° 1");
        files(&root, names);
        let found = find_on(&[temp.path(), &root.join(folder)]);
        let expected = AzureCli {
            launcher: root.join(folder).join(launcher),
            installer,
            python: Some(root.join(python)),
        };
        assert_eq!(found, Some(expected), "{names:?}");
    }
}

#[test]
fn a_package_of_one_user_runs_with_the_first_python_on_path() {
    let temp = tempfile::tempdir().expect("test directory");
    let user = temp.path().join("Roaming/Python/Python312");
    files(&user, &["Scripts/az.bat", USER_MODULE]);
    files(
        temp.path(),
        &["first/python.exe", "second/python.exe", "batch/python.bat"],
    );
    let scripts = user.join("Scripts");
    let [batch, first, second] = ["batch", "first", "second"].map(|name| temp.path().join(name));

    let found = find_on(&[&scripts, &batch, &first, &second]).expect("package");
    assert_eq!(found.installer, Installer::Pip);
    assert_eq!(found.python, Some(first.join("python.exe")));
    let found = find_on(&[&scripts, &batch]).expect("launcher");
    assert_eq!(found.python, None);

    // Without the module there, nothing says that this Python could run it.
    fs::remove_file(user.join(USER_MODULE)).expect("fixture module");
    let found = find_on(&[&scripts, &first]).expect("launcher");
    assert_eq!(found.python, None);
}

#[test]
fn a_lone_launcher_is_passed_over_and_named_only_when_nothing_else_is_there() {
    let temp = tempfile::tempdir().expect("test directory");
    files(
        temp.path(),
        &[
            "one/shims/az.cmd",
            "two/shims/az.bat",
            "zip/bin/az.cmd",
            "zip/python.exe",
            "venv/Scripts/az.bat",
            "venv/Scripts/python.exe",
        ],
    );
    let [one, two, zip, venv] = ["one/shims", "two/shims", "zip/bin", "venv/Scripts"]
        .map(|folder| temp.path().join(folder));

    let lone = find_on(&[&two, &one]).expect("launcher");
    assert_eq!((lone.launcher, lone.python), (two.join("az.bat"), None));
    for (entries, installer) in [
        ([&one, &two, &zip, &venv], Installer::Zip),
        ([&one, &two, &venv, &zip], Installer::Pip),
    ] {
        let found = find_on(&entries.map(PathBuf::as_path)).expect("package");
        assert_eq!(found.installer, installer);
        assert!(found.python.is_some_and(|python| python.is_file()));
    }
    assert_eq!(find_on(&[temp.path()]), None);
    assert_eq!(find(|_| None), None);
}

#[test]
fn a_relative_entry_never_selects_a_package_or_an_interpreter() {
    // Tests run in the package root, so these entries lead to real directories.
    fs::create_dir_all("target").expect("the folder that git ignores");
    let temp = tempfile::tempdir_in("target").expect("test directory");
    let here = Path::new("target").join(temp.path().file_name().unwrap());
    files(&here, &["bin/az.cmd", "python.exe"]);
    files(
        &here,
        &[
            "user/Scripts/az.bat",
            "user/site-packages/azure/cli/__main__.py",
        ],
    );
    assert!(here.is_relative() && here.join("bin/az.cmd").is_file());
    assert_eq!(find_on(&[&here.join("bin"), Path::new("")]), None);

    let scripts = std::path::absolute(here.join("user/Scripts")).expect("full path");
    let found = find_on(&[&here, &scripts]).expect("launcher");
    assert_eq!(found.python, None);
}

#[test]
fn a_directory_is_neither_a_launcher_nor_an_interpreter() {
    let temp = tempfile::tempdir().expect("test directory");
    fs::create_dir_all(temp.path().join("python.exe")).expect("fixture directory");
    fs::create_dir_all(temp.path().join("bin/az.bat")).expect("fixture directory");
    assert_eq!(find_on(&[&temp.path().join("bin")]), None);
    files(temp.path(), &["bin/az.cmd"]);
    let found = find_on(&[&temp.path().join("bin")]).expect("launcher");
    assert_eq!(found.python, None);
}

#[test]
fn the_command_repeats_what_the_launcher_sets_and_keeps_arguments_whole() {
    let arguments = ["version", "one & literal % \"argument\""].map(str::to_owned);
    for (installer, name, flags) in [
        (Installer::Msi, "MSI", &["-IBm", "azure.cli"][..]),
        (Installer::Zip, "ZIP", &["-IBm", "azure.cli"]),
        (Installer::Pip, "PIP", &["-E", "-c", RUN_MODULE]),
    ] {
        let command = installer.command(Path::new("python.exe"), &arguments);
        assert_eq!(command.get_program(), "python.exe");
        let whole = arguments.iter().map(String::as_str);
        assert!(
            command
                .get_args()
                .eq(flags.iter().copied().chain(whole).map(OsStr::new))
        );
        assert!(
            command
                .get_envs()
                .eq([(OsStr::new("AZ_INSTALLER"), Some(OsStr::new(name)))])
        );
    }
}

/// Runs the real command of `pip`'s package with a made-up module that `pip --user`
/// could have installed, from a directory that holds another `azure` and `runpy`.
#[test]
fn a_real_python_runs_the_installed_module_and_nothing_from_the_current_directory() {
    let python = Path::new(if cfg!(windows) { "python" } else { "python3" });
    let temp = tempfile::tempdir().expect("test directory");
    let base = temp.path().join("user base");
    let output = Command::new(python)
        .args(["-c", "import site; print(site.getusersitepackages())"])
        .env("PYTHONUSERBASE", &base)
        .output()
        .expect("the tests need Python 3");
    let packages = String::from_utf8(output.stdout).expect("a path");
    let packages = Path::new(packages.trim_end());
    assert!(packages.starts_with(&base), "{packages:?}");
    let module = "import os, sys\nprint(os.environ['AZ_INSTALLER'], *sys.argv[1:], sep='|')\n\
                  sys.exit(7)\n";
    let installed = packages.join("azure/cli");
    fs::create_dir_all(&installed).expect("fixture package");
    fs::write(installed.join("__main__.py"), module).expect("fixture module");

    let here = temp.path().join("here");
    files(&here, &["azure/__init__.py", "azure/cli/__init__.py"]);
    for name in ["runpy.py", "site.py", "azure/cli/__main__.py"] {
        fs::write(here.join(name), "print('from the current directory')\n").expect("decoy");
    }
    let arguments = ["account", "one & literal % \"argument\""].map(str::to_owned);
    for path in [OsStr::new(""), here.as_os_str()] {
        let output = Installer::Pip
            .command(python, &arguments)
            .current_dir(&here)
            .env("PYTHONUSERBASE", &base)
            .env("PYTHONPATH", path)
            .env_remove("VIRTUAL_ENV")
            .output()
            .expect("run Python");
        let printed = String::from_utf8_lossy(&output.stdout);
        let expected = "PIP|account|one & literal % \"argument\"";
        assert_eq!(
            printed.trim_end(),
            expected,
            "inside a virtual environment Python has no user packages: {output:?}"
        );
        assert_eq!(output.status.code(), Some(7));
    }
}
