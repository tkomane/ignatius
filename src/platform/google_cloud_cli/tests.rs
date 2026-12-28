use super::*;
use std::collections::BTreeMap;
use std::fs;

type Environment = BTreeMap<&'static str, OsString>;

fn reader(environment: &Environment) -> impl Fn(&str) -> Option<OsString> + '_ {
    |name| environment.get(name).cloned()
}

fn search(entries: &[&Path]) -> Environment {
    Environment::from([("PATH", std::env::join_paths(entries).expect("fixture PATH"))])
}

/// A package as the archive lays it out. Returns its root.
fn package(parent: &Path, bundled: bool) -> PathBuf {
    let root = parent.join("Cloud SDK n° 1").join("google-cloud-sdk");
    for (path, wanted) in [
        ("bin/gcloud.cmd", true),
        ("lib/gcloud.py", true),
        ("platform/bundledpython/python.exe", bundled),
    ] {
        if wanted {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
            fs::write(path, b"marker only").expect("fixture file");
        }
    }
    root
}

#[test]
fn a_package_is_found_from_its_bin_directory_with_its_own_interpreter() {
    let temp = tempfile::tempdir().expect("test directory");
    let root = package(temp.path(), true);
    let found = find(reader(&search(&[temp.path(), &root.join("bin")]))).expect("package");
    assert!(found.python.as_deref().is_some_and(Path::is_file));
    assert_eq!(found.root, root);

    assert_eq!(find(reader(&search(&[temp.path()]))), None);
    assert_eq!(find(reader(&Environment::new())), None);
}

#[test]
fn a_lone_launcher_is_passed_over_for_the_package_after_it() {
    let temp = tempfile::tempdir().expect("test directory");
    let shims = temp.path().join("shims");
    fs::create_dir(&shims).expect("fixture directory");
    fs::write(shims.join("gcloud.cmd"), b"marker only").expect("fixture shim");
    assert_eq!(find(reader(&search(&[&shims]))), None);

    let root = package(temp.path(), true);
    let found = find(reader(&search(&[&shims, &root.join("bin")])));
    assert_eq!(found.expect("package").root, root);
}

#[test]
fn a_relative_entry_never_selects_a_package() {
    // Tests run in the package root, so this entry leads to a real directory.
    let temp = tempfile::tempdir_in("target").expect("test directory");
    let root = package(
        Path::new("target")
            .join(temp.path().file_name().unwrap())
            .as_path(),
        true,
    );
    assert!(root.join("bin/gcloud.cmd").is_file() && root.is_relative());
    assert_eq!(find(reader(&search(&[&root.join("bin")]))), None);
}

#[test]
fn the_users_interpreter_wins_and_a_batch_file_is_no_interpreter() {
    let temp = tempfile::tempdir().expect("test directory");
    let root = package(temp.path(), true);
    let mut environment = search(&[&root.join("bin")]);
    for (value, expected) in [
        ("my-python.exe", Some("my-python.exe")),
        ("tools/Python.EXE ", Some("tools/Python.EXE")),
        ("python3", Some("python3")),
        ("shims/python.BAT", None),
        ("shims/python.cmd", None),
        ("shims/python.bat ", None),
        ("shims/python.bat.", None),
        ("shims/python.cmd. .", None),
        ("shims/python.bat/", None),
        ("shims/python.bat/x/..", None),
        ("shims/.bat", None),
    ] {
        environment.insert("CLOUDSDK_PYTHON", value.into());
        let found = find(reader(&environment)).expect("package");
        assert_eq!(found.python.as_deref(), expected.map(Path::new), "{value}");
    }
    environment.insert("CLOUDSDK_PYTHON", OsString::new());
    assert!(
        find(reader(&environment))
            .expect("package")
            .python
            .is_some()
    );
}

#[test]
fn a_package_without_an_interpreter_is_still_a_package() {
    let temp = tempfile::tempdir().expect("test directory");
    let root = package(temp.path(), false);
    let found = find(reader(&search(&[&root.join("bin")])));
    assert_eq!(found, Some(GoogleCloudCli { root, python: None }));
}

#[test]
fn the_command_repeats_what_the_launcher_sets_and_keeps_arguments_whole() {
    let temp = tempfile::tempdir().expect("test directory");
    let root = temp.path().join("sdk");
    let cli = GoogleCloudCli {
        root: root.clone(),
        python: None,
    };
    let arguments = ["sql", "one & literal % argument"].map(str::to_owned);
    let mut environment = search(&[temp.path()]);

    for (extra, isolated, site_packages) in [
        (None, true, None),
        (Some(("VIRTUAL_ENV", "venv")), false, Some("1")),
        (Some(("CLOUDSDK_PYTHON_SITEPACKAGES", "yes")), false, None),
    ] {
        environment.retain(|name, _| *name == "PATH");
        environment.extend(extra.map(|(name, value)| (name, value.into())));
        let command = cli
            .command(Path::new("python.exe"), &arguments, reader(&environment))
            .expect("command");

        let script = root.join("lib").join("gcloud.py");
        let mut expected = vec![script.as_os_str(), "sql".as_ref(), arguments[1].as_ref()];
        if isolated {
            expected.insert(0, "-S".as_ref());
        }
        assert!(command.get_args().eq(expected), "{extra:?}");

        let set: BTreeMap<_, _> = command.get_envs().collect();
        assert_eq!(set[OsStr::new("CLOUDSDK_ROOT_DIR")], Some(root.as_os_str()));
        assert_eq!(set[OsStr::new("PYTHONHOME")], None);
        assert_eq!(
            set.get(OsStr::new("CLOUDSDK_PYTHON_SITEPACKAGES"))
                .copied()
                .flatten(),
            site_packages.map(OsStr::new)
        );
        let path = set[OsStr::new("PATH")].expect("child PATH");
        assert!(std::env::split_paths(path).eq([root.join("bin").join("sdk"), temp.path().into()]));
    }
}
