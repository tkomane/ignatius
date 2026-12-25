//! What the pre-push hook hands to the tests.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

/// Git exports `GIT_DIR` to a hook that runs in a worktree. A test that makes a
/// repository of its own then reached the real one, and `git init` marked it bare.
#[test]
fn a_repository_made_under_the_hook_is_not_the_one_being_pushed() {
    let dir = tempfile::tempdir().expect("a directory");
    let real = dir.path().join("real");
    let git = |directory: &Path, args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(directory)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_COMMON_DIR")
            .output()
            .expect("run git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    fs::create_dir(&real).expect("a repository");
    git(&real, &["init", "--quiet"]);
    assert_eq!(git(&real, &["config", "core.bare"]), "false");

    // In place of the gates: what a test does.
    let bin = dir.path().join("bin");
    fs::create_dir(&bin).expect("bin");
    let cargo = bin.join("cargo");
    let script =
        "#!/bin/sh\nset -e\nmkdir \"$OTHER\"\ncd \"$OTHER\"\ngit init --quiet\ntest -d .git\n";
    fs::write(&cargo, script).expect("stand-in");
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("executable");

    let path = std::env::var("PATH").expect("PATH");
    let output = Command::new("sh")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(".githooks/pre-push"))
        .current_dir(&real)
        .env("PATH", format!("{}:{path}", bin.display()))
        .env("OTHER", dir.path().join("other"))
        .env("GIT_DIR", real.join(".git"))
        .output()
        .expect("run the hook");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(git(&real, &["config", "core.bare"]), "false");
}
