//! QA contract: cargo compiles Ignatius once, and the binary still names its source.
//!
//! `build.rs` asks git whether the source is clean, and tells cargo to watch the
//! index of git. When the question itself wrote the index, every build was out of
//! date as soon as it had finished. These tests give the real script to a small
//! crate, in repositories of their own, and let cargo and git decide.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

#[path = "support/own_repository.rs"]
mod own_repository;

const PROGRAM: &str = r#"fn main() {
    println!("{} {}", env!("IGNATIUS_SOURCE_REVISION"), env!("IGNATIUS_SOURCE_CLEAN"));
}
"#;

struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    /// A repository named `source` with one commit: the crate, its script and a text.
    fn new() -> Self {
        let bench = Self {
            dir: tempfile::tempdir().expect("a directory"),
        };
        fs::create_dir_all(bench.path("source/src")).expect("directory");
        fs::write(bench.path("settings"), "").expect("no settings");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs");
        fs::copy(script, bench.path("source/build.rs")).expect("the project's script");
        for (name, text) in [
            (
                "Cargo.toml",
                "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
            ),
            (
                "Cargo.lock",
                "version = 4\n\n[[package]]\nname = \"probe\"\nversion = \"0.0.0\"\n",
            ),
            ("src/main.rs", PROGRAM),
            (".gitignore", "/target\n*.ignored\n"),
            ("README.md", "one\n"),
        ] {
            fs::write(bench.path("source").join(name), text).expect("a source file");
        }
        bench.git("source", &["init", "--quiet", "--initial-branch=main"]);
        bench.git("source", &["config", "user.name", "fixture"]);
        bench.git(
            "source",
            &["config", "user.email", "fixture@example.invalid"],
        );
        bench.git("source", &["add", "--all"]);
        bench.git("source", &["commit", "--quiet", "--message=one"]);
        bench
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The person's own git settings and a repository around the temporary folder
    /// do not count here.
    fn alone(&self, program: &str, directory: &str) -> Command {
        let mut command = own_repository::command(program);
        command
            .current_dir(self.path(directory))
            .env("GIT_CONFIG_GLOBAL", self.path("settings"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CEILING_DIRECTORIES", self.dir.path())
            .env_remove("GIT_OPTIONAL_LOCKS");
        command
    }

    fn git(&self, directory: &str, args: &[&str]) -> String {
        let output = self.alone("git", directory).args(args).output();
        text(&output.expect("run git"))
    }

    fn index(&self, directory: &str) -> PathBuf {
        let index = self.git(directory, &["rev-parse", "--git-path", "index"]);
        self.path(directory).join(index)
    }

    /// Builds and runs the crate as the next cargo command of a job does.
    fn cargo(&self, directory: &str) -> Built {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
        let output = self
            .alone(&cargo, directory)
            .args(["run", "--locked", "--offline", "--verbose"])
            .env("CARGO_TARGET_DIR", self.path(directory).join("target"))
            // The machine may keep every build folder in one place. There the two crates
            // would share one, or stay behind when this folder is gone.
            .env("CARGO_BUILD_BUILD_DIR", self.path(directory).join("target"))
            .env("CARGO_TERM_COLOR", "never")
            .output()
            .expect("run cargo");
        let identity = text(&output);
        let log = String::from_utf8_lossy(&output.stderr);
        let compiled = log.contains("Compiling probe ");
        assert_ne!(compiled, log.contains("Fresh probe "), "{log}");
        Built { identity, compiled }
    }

    /// The script on its own, for states that cargo is not needed for.
    fn script(&self) -> PathBuf {
        let script = self.path(&format!("script{}", std::env::consts::EXE_SUFFIX));
        let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned());
        let output = Command::new(rustc)
            .args(["--edition", "2024", "-o"])
            .arg(&script)
            .arg(self.path("source/build.rs"))
            .output();
        text(&output.expect("compile the script"));
        script
    }
}

#[derive(Debug, PartialEq)]
struct Built {
    identity: String,
    compiled: bool,
}

fn text(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn value<'a>(output: &'a str, name: &str) -> &'a str {
    let prefix = format!("cargo:rustc-env={name}=");
    let mut values = output.lines().filter_map(|line| line.strip_prefix(&prefix));
    let value = values.next().expect(name);
    assert_eq!(values.next(), None, "{name}");
    value
}

/// Gives a file another time and leaves what it says alone.
fn touch(path: &Path, time: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(time))
        .expect("change the time");
}

fn long_ago() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
}

/// A job: check out, build, test. And a day of work: touch, edit, commit.
fn compiles_once_per_change(bench: &Bench, directory: &str) {
    let readme = bench.path(directory).join("README.md");
    let one = bench.git(directory, &["rev-parse", "HEAD"]);
    let step = |what: &str, revision: &str, state: &str| {
        for compiled in [true, false, false] {
            let expected = Built {
                identity: format!("{revision} {state}"),
                compiled,
            };
            assert_eq!(bench.cargo(directory), expected, "{directory}: {what}");
        }
    };
    // Git recorded another time for this file, as it does for a restored checkout.
    touch(&readme, long_ago());
    step("the first build", &one, "clean");
    touch(&readme, SystemTime::now());
    step("a file with a new time only", &one, "clean");
    fs::write(&readme, "two\n").expect("edit");
    step("an edit", &one, "modified");
    bench.git(directory, &["add", "README.md"]);
    step("a staged edit", &one, "modified");
    bench.git(directory, &["commit", "--quiet", "--message=two"]);
    let two = bench.git(directory, &["rev-parse", "HEAD"]);
    assert_ne!(one, two);
    step("a commit", &two, "clean");
}

#[test]
fn the_next_cargo_command_does_not_compile_again() {
    compiles_once_per_change(&Bench::new(), "source");
}

/// The index of a linked worktree is in another folder than its files.
#[test]
fn the_next_cargo_command_does_not_compile_again_in_a_linked_worktree() {
    let bench = Bench::new();
    let args = ["worktree", "add", "--quiet", "-b", "topic", "../linked"];
    bench.git("source", &args);
    // Work in the main checkout is not a change of this one.
    fs::write(bench.path("source/README.md"), "elsewhere\n").expect("edit");
    compiles_once_per_change(&bench, "linked");
}

#[test]
fn the_script_names_the_state_of_the_source_and_leaves_the_index_alone() {
    let bench = Bench::new();
    let script = bench.script();
    let script = script.to_str().expect("a UTF-8 path");
    let readme = bench.path("source/README.md");
    let index = bench.index("source");
    let revision = bench.git("source", &["rev-parse", "HEAD"]);
    let expect = |what: &str, state: &str| {
        // Out of date on purpose, so that an ordinary status would write the index.
        touch(&bench.path("source/src/main.rs"), long_ago());
        let read = || {
            let time = fs::metadata(&index).and_then(|data| data.modified());
            (fs::read(&index).expect("index"), time.expect("time"))
        };
        let before = read();
        let output = text(&bench.alone(script, "source").output().expect("run"));
        assert_eq!(value(&output, "IGNATIUS_SOURCE_CLEAN"), state, "{what}");
        assert_eq!(value(&output, "IGNATIUS_SOURCE_REVISION"), revision);
        assert!(read() == before, "{what}: the script wrote the index");
        assert!(!index.with_extension("lock").exists(), "{what}");
    };
    let git = |args: &[&str]| bench.git("source", args);

    expect("as committed", "clean");
    fs::write(bench.path("source/a.ignored"), "").expect("ignored file");
    expect("an ignored file", "clean");
    fs::write(bench.path("source/new"), "").expect("untracked file");
    expect("an untracked file", "modified");
    fs::remove_file(bench.path("source/new")).expect("remove");
    expect("the untracked file removed", "clean");
    // As long as the committed text, so only the content tells.
    fs::write(&readme, "two\n").expect("edit");
    expect("an unstaged edit", "modified");
    git(&["add", "README.md"]);
    expect("a staged edit", "modified");
    fs::write(&readme, "one\n").expect("undo");
    expect("a staged edit, undone in the file only", "modified");
    git(&["add", "README.md"]);
    expect("the edit undone", "clean");
    fs::remove_file(&readme).expect("remove");
    expect("a deleted file", "modified");
    git(&["rm", "--quiet", "--cached", "README.md"]);
    expect("a staged deletion", "modified");
    git(&["reset", "--quiet", "--hard"]);
    expect("everything put back", "clean");

    // An ordinary status does write it, so the checks above can fail.
    touch(&readme, long_ago());
    let before = fs::read(&index).expect("index");
    git(&["status", "--porcelain"]);
    assert!(fs::read(&index).expect("index") != before);
}

/// A source archive has no repository, and a build machine may have no git.
#[test]
fn a_source_that_git_does_not_know_is_never_called_clean() {
    let bench = Bench::new();
    let script = bench.script();
    let script = script.to_str().expect("a UTF-8 path");
    fs::create_dir(bench.path("empty")).expect("directory");
    let mut no_git = bench.alone(script, "source");
    no_git.env("PATH", bench.path("empty"));
    let unknown = |command: &mut Command, what: &str| {
        let output = text(&command.output().expect("run"));
        for name in ["IGNATIUS_SOURCE_CLEAN", "IGNATIUS_SOURCE_REVISION"] {
            assert_eq!(value(&output, name), "unknown", "{what}");
        }
    };
    unknown(&mut no_git, "without git");

    fs::create_dir_all(bench.path("archive/src")).expect("directory");
    for name in ["Cargo.toml", "Cargo.lock", "build.rs", "src/main.rs"] {
        let from = bench.path("source").join(name);
        fs::copy(from, bench.path("archive").join(name)).expect("copy");
    }
    unknown(&mut bench.alone(script, "archive"), "without a repository");
    // Cargo builds it too, and has nothing to do the second time.
    for compiled in [true, false] {
        let identity = "unknown unknown".to_owned();
        assert_eq!(bench.cargo("archive"), Built { identity, compiled });
    }
}

/// What runs between two builds of a job must not write the index either.
#[test]
fn nothing_in_a_job_asks_git_in_a_way_that_writes_the_index() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut left = ["build.rs", "xtask/src", ".github", "scripts"]
        .map(|name| root.join(name))
        .to_vec();
    let mut asked = Vec::new();
    while let Some(path) = left.pop() {
        if path.is_dir() {
            let entries = fs::read_dir(&path).expect("folder");
            left.extend(entries.map(|entry| entry.expect("entry").path()));
            continue;
        }
        let bytes = fs::read(&path).expect("file");
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines().filter(|line| !line.trim().starts_with("//")) {
            for command in ["git status", "git diff", "git describe"] {
                assert!(!line.contains(command), "{}: {line}", path.display());
            }
        }
        // However the formatter breaks the lines.
        let text: String = text.split_whitespace().collect();
        let all = text.matches(r#""status","--porcelain""#).count();
        let safe = r#""--no-optional-locks","status","--porcelain""#;
        assert_eq!(text.matches(safe).count(), all, "{}", path.display());
        if all > 0 {
            asked.push(path.strip_prefix(root).expect("inside").to_owned());
        }
    }
    asked.sort();
    let known = [
        "build.rs",
        "xtask/src/release/candidate_inventory.rs",
        "xtask/src/release.rs",
    ];
    assert_eq!(asked, known.map(PathBuf::from));
}
