//! QA contract: a push with the pre-push hook on leaves the repository as it was.
//!
//! Git gives a hook the repository it serves in variables. Below them, a test that
//! made a repository of its own committed on the branch being pushed, moved a version
//! tag and marked the repository bare. These tests push for real, from a linked
//! worktree, between repositories in a temporary folder.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "support/own_repository.rs"]
mod own_repository;

/// In place of the gates: what the tests of a release do in a folder of their own.
const GATES: &str = r#"#!/bin/sh
set -e
echo "$*" >> "$RECORD"
for name in $(git rev-parse --local-env-vars); do
  if env | grep -q "^$name="; then echo "$name was handed on" >> "$RECORD"; fi
done
cd "$(mktemp -d "$FIXTURES/XXXXXX")"
echo fixture > CHANGELOG.md
git init --quiet
git add --all
git -c user.name=f -c user.email=f@example.invalid commit --quiet --message=fixture
git tag --force v0.1.0
git update-ref refs/remotes/origin/main HEAD
exit "$RESULT"
"#;

struct Push {
    dir: tempfile::TempDir,
}

impl Push {
    /// An origin, a clone of it with the project's hook on, and a worktree of that.
    fn new() -> Self {
        let push = Self {
            dir: tempfile::tempdir().expect("a directory"),
        };
        for name in ["bin", "fixtures", "clone/.githooks"] {
            fs::create_dir_all(push.path(name)).expect("directory");
        }
        fs::write(push.path("record"), "").expect("record");
        push.program("cargo", GATES);
        let hook = Path::new(env!("CARGO_MANIFEST_DIR")).join(".githooks/pre-push");
        fs::copy(hook, push.path("clone/.githooks/pre-push")).expect("the project's hook");

        push.git("", &["init", "--quiet", "--bare", "origin.git"]);
        push.git("clone", &["init", "--quiet", "--initial-branch=main"]);
        push.git("clone", &["remote", "add", "origin", "../origin.git"]);
        for (key, value) in [
            ("user.name", "real"),
            ("user.email", "real@example.invalid"),
            ("core.hooksPath", ".githooks"),
        ] {
            push.git("clone", &["config", key, value]);
        }
        push.git("clone", &["add", "--all"]);
        push.git("clone", &["commit", "--quiet", "--message=real"]);
        push.git("clone", &["tag", "v0.1.0"]);
        push.git("clone", &["worktree", "add", "-b", "topic", "../worktree"]);
        push
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn program(&self, name: &str, text: &str) {
        let path = self.path("bin").join(name);
        fs::write(&path, text).expect("program");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
    }

    /// The contributor's own settings, for signing or for hooks, do not count here.
    fn alone(&self, program: &str, directory: &str) -> Command {
        let mut command = own_repository::command(program);
        command
            .current_dir(self.path(directory))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn git(&self, directory: &str, args: &[&str]) -> String {
        let output = self.alone("git", directory).args(args).output();
        let output = output.expect("run git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn with_gates(&self, command: &mut Command, result: u8) -> Output {
        let path = std::env::var("PATH").expect("PATH");
        command
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("RECORD", self.path("record"))
            .env("FIXTURES", self.path("fixtures"))
            .env("RESULT", result.to_string())
            .output()
            .expect("run with the stand-in")
    }

    /// Pushes one ref as a person does, and with a setting on the command line.
    fn push(&self, reference: &str, result: u8) -> Output {
        let mut git = self.alone("git", "worktree");
        git.args(["-c", "advice.detachedHead=false"]);
        self.with_gates(git.args(["push", "origin", reference]), result)
    }

    /// All that a stray fixture changed: settings, branches, tags, and the index.
    fn state(&self) -> [String; 4] {
        [
            fs::read_to_string(self.path("clone/.git/config")).expect("settings"),
            self.git("clone", &["for-each-ref", "refs/heads", "refs/tags"]),
            self.git("clone", &["status", "--porcelain"]),
            self.git("worktree", &["status", "--porcelain"]),
        ]
    }

    fn record(&self) -> String {
        fs::read_to_string(self.path("record")).expect("record")
    }
}

#[test]
fn a_push_from_a_worktree_changes_nothing_but_the_origin() {
    let push = Push::new();
    let before = push.state();
    // The tag first: a fixture that lands on the branch would go out with the second.
    for reference in ["v0.1.0", "topic"] {
        let output = push.push(reference, 0);
        assert!(output.status.success(), "{reference}: {output:?}");
        assert_eq!(push.state(), before, "after the push of {reference}");
    }
    assert_eq!(push.record(), "xtask verify\nxtask verify\n");
    let real = push.git("clone", &["rev-parse", "main"]);
    for reference in ["v0.1.0", "topic"] {
        assert_eq!(push.git("origin.git", &["rev-parse", reference]), real);
    }
    // The gates did make their two repositories, each with its one commit.
    let made: Vec<_> = fs::read_dir(push.path("fixtures"))
        .expect("fixtures")
        .map(|entry| entry.expect("entry").file_name().into_string())
        .collect();
    assert_eq!(made.len(), 2);
    for name in made {
        let fixture = format!("fixtures/{}", name.expect("a name"));
        assert_eq!(push.git(&fixture, &["rev-list", "--all", "--count"]), "1");
    }
}

#[test]
fn a_failed_gate_still_stops_the_push() {
    let push = Push::new();
    let output = push.push("topic", 1);
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(push.record(), "xtask verify\n");
    assert_eq!(push.git("origin.git", &["for-each-ref"]), "");
}

/// Without the names the hook cannot clear anything, and must not go on as before.
#[test]
fn the_gates_do_not_start_when_git_cannot_name_its_variables() {
    let push = Push::new();
    push.program("git", "#!/bin/sh\nexit 1\n");
    let mut hook = push.alone("sh", "worktree");
    let output = push.with_gates(hook.arg(".githooks/pre-push"), 0);
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(push.record(), "");
}

/// Below any other hook or alias, the tests protect the caller's repository themselves.
#[test]
fn a_fixture_is_its_own_repository_whatever_the_caller_exports() {
    const INSIDE: &str = "QA_FIXTURE_BELOW_A_HOOK";
    if std::env::var_os(INSIDE).is_some() {
        assert!(std::env::var_os("GIT_DIR").is_some());
        let dir = tempfile::tempdir().expect("a directory");
        for (program, args) in [
            ("git", ["init", "--quiet"]),
            ("bash", ["-c", "git tag --list > tags && git add --all"]),
        ] {
            let mut command = own_repository::command(program);
            let status = command.args(args).current_dir(dir.path()).status();
            assert!(status.expect("run").success(), "{program}");
        }
        assert!(dir.path().join(".git/index").is_file());
        assert_eq!(fs::read(dir.path().join("tags")).expect("tags"), b"");
        return;
    }
    let push = Push::new();
    let before = push.state();
    let objects = push.git("clone", &["count-objects"]);
    let repository = push.path("clone/.git/worktrees/worktree");
    let name = "a_fixture_is_its_own_repository_whatever_the_caller_exports";
    let output = Command::new(std::env::current_exe().expect("this test"))
        .args(["--exact", name, "--nocapture"])
        .env(INSIDE, "1")
        .env("GIT_DIR", &repository)
        .env("GIT_INDEX_FILE", repository.join("index"))
        .env("GIT_COMMON_DIR", push.path("clone/.git"))
        .env("GIT_OBJECT_DIRECTORY", push.path("clone/.git/objects"))
        .output()
        .expect("run this test below a hook");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    assert!(text.contains("1 passed"), "{text}");
    assert_eq!(push.state(), before);
    assert_eq!(push.git("clone", &["count-objects"]), objects);
}

/// The one way to start git here is the helper that clears the variables.
#[test]
fn no_test_starts_git_with_the_callers_variables() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let direct = format!("Command::new({:?})", "git");
    let mut folders = vec![root.join("tests"), root.join("xtask/src")];
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = fs::read_to_string(&path).expect("source");
                if text.contains(&direct) {
                    found.push(path.strip_prefix(root).expect("inside").to_owned());
                }
            }
        }
    }
    // It has the one place where the release checks clear them.
    assert_eq!(found, [Path::new("xtask/src/release.rs")], "{direct}");
    let release = fs::read_to_string(root.join("xtask/src/release.rs")).expect("source");
    assert_eq!(release.matches(&direct).count(), 1);
}
