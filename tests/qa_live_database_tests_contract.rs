//! QA contract: a green `PostgreSQL N` job means that the database tests ran.
//!
//! Cargo counts a test that found no server as passed. So the jobs choose the tests by
//! the variable that names a server, and read what they say. These tests look for the
//! ways around that: a test that learns about a server in another way, one that leaves
//! without a word, a failure that the pipe hides, and an expression that allows too much.

#![allow(clippy::print_stderr)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Not written out, so that this file is not taken for a database test itself.
const VARIABLE: &str = concat!("IGNATIUS_TEST", "_PG_");

fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// Every Rust file below a folder, by its path from the repository.
fn sources(folder: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut open = vec![repository(folder)];
    while let Some(directory) = open.pop() {
        for entry in std::fs::read_dir(&directory).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                open.push(path);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let name = path.strip_prefix(repository("")).expect("in here");
                let name = name.to_string_lossy().replace('\\', "/");
                found.push((name, std::fs::read_to_string(&path).expect("source")));
            }
        }
    }
    found.sort();
    found
}

/// The variables for a server that a text names, without what all of them start with.
fn servers(text: &str) -> BTreeSet<&str> {
    text.split(VARIABLE)
        .skip(1)
        .map(|rest| {
            let end = rest.find(|letter: char| !(letter.is_ascii_uppercase() || letter == '_'));
            &rest[..end.unwrap_or(rest.len())]
        })
        .filter(|name| name.ends_with("URI"))
        .collect()
}

/// The lines of a job in `ci.yml`.
fn job(name: &str) -> String {
    let workflow =
        std::fs::read_to_string(repository(".github/workflows/ci.yml")).expect("the workflow");
    let lines: Vec<&str> = workflow
        .lines()
        .skip_while(|line| *line != format!("  {name}:"))
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with("   ") || line.starts_with("  #"))
        .collect();
    assert!(!lines.is_empty(), "ci.yml has no job {name}");
    lines.join("\n")
}

/// The jobs look for two variables, and one job has the socket. A test that waits for a
/// server under a new name, or from a place that no job looks at, would never meet one.
#[test]
fn no_test_waits_for_a_server_that_no_job_looks_for() {
    let extensions = ["PLPGSQL_CHECK_URI", "POSTGIS_URI", "VECTOR_URI"];
    let selected = ["URI", "TLS_URI"];
    let socket_job = job("socket-integration");
    let (mut live, mut on_a_socket) = (0, 0);
    for (name, text) in sources("tests").iter().chain(&sources("src")) {
        let asked = servers(text);
        for server in &asked {
            assert!(
                selected.contains(server) || extensions.contains(server) || *server == "SOCKET_URI",
                "{name} asks for {VARIABLE}{server}, which no job of ci.yml sets"
            );
        }
        let is_selected = selected.iter().any(|server| asked.contains(server));
        live += usize::from(is_selected);
        assert!(
            is_selected || !extensions.iter().any(|server| asked.contains(server)),
            "{name} names only a server with an extension, so no job builds it"
        );
        // Read as a variable, and not mentioned in a message or in a workflow.
        if name.starts_with("src/") {
            assert!(!asked.contains("SOCKET_URI"), "{name}: --lib has no socket");
        } else if text.contains(&format!("(\"{VARIABLE}SOCKET_URI\")")) {
            let file = name.rsplit('/').next().expect("a name");
            let runs = |test: &str| {
                let target = test.trim_start_matches("tests/").trim_end_matches(".rs");
                socket_job.contains(&format!("--test {target} "))
            };
            if name == "tests/support/compact_connection_loss.rs" {
                for (test, text) in sources("tests") {
                    let includes = text.contains(&format!("#[path = \"support/{file}\"]"));
                    assert!(!includes || runs(&test), "{test} never meets a socket");
                }
            } else if name != "tests/workflow_contract.rs" {
                assert!(runs(name), "{name} never meets a socket");
            }
            on_a_socket += 1;
        }
    }
    assert!(live > 70 && on_a_socket >= 3, "{live}, {on_a_socket}");

    // `--lib` leaves out the tests of the two programs.
    for (name, text) in sources("xtask").iter().chain(&sources("src")) {
        let program = name.starts_with("xtask/") || name == "src/main.rs";
        assert!(
            !program || !text.contains(&format!("var(\"{VARIABLE}URI\")")),
            "{name} is in no PostgreSQL job"
        );
    }
}

/// Only the word gives a skip away. A test that leaves with other words counts as passed.
#[test]
fn a_test_that_misses_its_server_says_that_it_skips() {
    let mut messages = 0;
    for (name, text) in sources("tests").iter().chain(&sources("src")) {
        for print in text.split("println!(").skip(1) {
            let print = print.trim_start();
            let Some(message) = print.strip_prefix('"') else {
                continue;
            };
            let message = message.split("\");").next().expect("a message");
            let message = message.split("\"\n").next().expect("a message");
            let reason = ["is not set", "is empty", "is unset", "set IGNATIUS"];
            if message.contains(VARIABLE) && reason.iter().any(|words| message.contains(words)) {
                messages += 1;
                assert!(message.starts_with("skipping"), "{name} says: {message}");
            }
        }
    }
    assert!(messages > 80, "{messages}");
}

/// The jobs hand the tests the xtask they built. A wrong path would fail far from here.
#[test]
fn the_xtask_that_a_job_hands_over_runs() {
    let Some(program) = std::env::var_os("IGNATIUS_XTASK_BIN") else {
        eprintln!("nothing to check: this run was given no xtask");
        return;
    };
    assert!(Path::new(&program).is_absolute(), "{program:?}");
    let output = std::process::Command::new(&program)
        .arg("help")
        .output()
        .unwrap_or_else(|error| panic!("{program:?}: {error}"));
    assert!(output.status.success(), "{output:?}");
}

#[cfg(unix)]
mod unix {
    use super::{VARIABLE, job, repository};
    use std::fs;
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::{Command, Output, Stdio};

    const LIVE: &str = "Every database test over plain PostgreSQL and TLS";
    const SOCKET: &str = "Unix socket connection and workbench contracts";

    /// The shell script of a step, as `run: |` holds it.
    fn script(job: &str, step: &str) -> String {
        let mut lines = job
            .lines()
            .skip_while(|line| line.trim() != format!("- name: {step}"))
            .skip_while(|line| line.trim() != "run: |")
            .skip(1)
            .peekable();
        let first = lines
            .peek()
            .unwrap_or_else(|| panic!("no script in {step}"));
        let margin = first.len() - first.trim_start().len();
        lines
            .take_while(|line| line.is_empty() || line.starts_with(&" ".repeat(margin)))
            .map(|line| line.get(margin..).unwrap_or_default().to_owned() + "\n")
            .collect()
    }

    /// Runs a step in `checkout`, with a `cargo` that prints `says` and ends with `code`.
    /// The answer has the output and whether cargo was asked at all.
    fn run(checkout: &Path, script: &str, version: &str, says: &str, code: i32) -> (Output, bool) {
        let folder = tempfile::tempdir().expect("a folder");
        let cargo = folder.path().join("cargo");
        let body = "#!/bin/bash\ntouch \"$ASKED\"\nprintf '%s\\n' \"$SAYS\"\nexit \"$CODE\"\n";
        fs::write(&cargo, body).expect("a stand-in");
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("executable");
        let path = std::env::var("PATH").expect("PATH");
        let asked = folder.path().join("asked");
        let output = Command::new("bash")
            .args(["-c", script])
            .current_dir(checkout)
            .env("PATH", format!("{}:{path}", folder.path().display()))
            .env("ASKED", &asked)
            .env("SAYS", says)
            .env("CODE", code.to_string())
            .env("IGNATIUS_PG_VERSION", version)
            .env("IGNATIUS_SOCKET_DIR", "/nowhere")
            .output()
            .expect("run the step");
        (output, asked.exists())
    }

    const GREEN: &str = "test a ... ok\n\nsuccesses:\n\nsuccesses:\n    a\n";

    #[test]
    fn a_failing_cargo_fails_the_step_whatever_it_printed() {
        for (name, step) in [("integration", LIVE), ("socket-integration", SOCKET)] {
            let script = script(&job(name), step);
            let green = run(&repository(""), &script, "18", GREEN, 0);
            assert!(green.0.status.success() && green.1, "{step}: {green:?}");
            // One file failed, and the others printed their successes.
            let red = run(&repository(""), &script, "18", GREEN, 101);
            assert!(!red.0.status.success(), "{step} hides a failing cargo");
            let skipped = format!("{GREEN}skipping: {VARIABLE}URI is not set\n");
            let skipped = run(&repository(""), &script, "18", &skipped, 0);
            assert!(!skipped.0.status.success(), "{step} hides a skip");
        }
    }

    /// Without a file to name, cargo would run the unit tests alone and be green.
    #[test]
    fn a_checkout_without_database_tests_fails_before_cargo() {
        let checkout = tempfile::tempdir().expect("a folder");
        for folder in ["tests", "scripts"] {
            fs::create_dir(checkout.path().join(folder)).expect("a folder");
        }
        fs::write(checkout.path().join("tests/other.rs"), "// none\n").expect("a test");
        let check = "scripts/refuse-skipped-tests.sh";
        fs::copy(repository(check), checkout.path().join(check)).expect("the check");
        let script = script(&job("integration"), LIVE);
        let (output, asked) = run(checkout.path(), &script, "18", GREEN, 0);
        assert!(!output.status.success() && !asked, "{output:?}");
    }

    /// A skip for the version is allowed on the other side only. Else a test that reads the
    /// version wrongly runs nowhere, and all five jobs are green.
    #[test]
    fn a_version_skips_only_the_tests_of_the_other_side() {
        let script = script(&job("integration"), LIVE);
        let new = "skipping: ssl_groups needs PostgreSQL 18, and this server is ";
        let old = "skipping: PostgreSQL 18 keeps the key of a child NOT NULL";
        for version in ["14", "15", "16", "17", "18"] {
            let passes = |skip: &str| {
                let says = format!("{GREEN}{skip}\n");
                let (output, _) = run(&repository(""), &script, version, &says, 0);
                output.status.success()
            };
            let before = version != "18";
            assert_eq!(passes(&format!("{new}{version}0007.")), before, "{version}");
            assert_eq!(passes(old), !before, "{version}");
            assert!(!passes(&format!("{new}0.")), "{version}");
            assert!(
                !passes("skipping: no answer from PostgreSQL 18"),
                "{version}"
            );
            for extension in ["PLPGSQL_CHECK", "POSTGIS", "VECTOR"] {
                let skip = format!("skipping: {VARIABLE}{extension}_URI is not set");
                assert!(passes(&skip), "{version}: {skip}");
            }
        }
    }

    fn refuse(said: &[u8], allowed: Option<&str>) -> Output {
        let mut child = Command::new("bash")
            .arg(repository("scripts/refuse-skipped-tests.sh"))
            .args(allowed)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run the check");
        let mut stdin = child.stdin.take().expect("stdin");
        let said = said.to_vec();
        // It may stop before it has read everything.
        let writer = std::thread::spawn(move || drop(stdin.write_all(&said)));
        let output = child.wait_with_output().expect("the check");
        writer.join().expect("the writer");
        output
    }

    /// `--show-output` passes on whatever a test printed.
    #[test]
    fn a_skip_is_seen_in_any_output() {
        let long = "a line of output\n".repeat(200_000);
        for said in [
            &b"successes:\nskipping: x\n"[..],
            b"successes:\n\0\x01\nskipping: x\n",
            b"successes:\n\xff\xfe\nskipping: \xff\n",
            b"successes:\nskipping: x\r\n",
            b"successes:\n\x1b[33mskipping: x\x1b[0m\n",
            b"successes:\n    Skipping: x\n",
            b"successes:\nskipped: x\n",
            b"successes:\ntest child ... skipping: x\n",
            b"successes:\nskipping: x",
            format!("successes:\n{long}skipping: x\n{long}").as_bytes(),
        ] {
            let output = refuse(said, None);
            let shown = String::from_utf8_lossy(&said[..said.len().min(60)]);
            assert!(!output.status.success(), "{shown:?} passed");
            assert!(output.stdout.starts_with(said), "{shown:?} was changed");
        }
        let names =
            b"test a_skipped_row ... ok\nsuccesses:\n    a_skipped_row\n    skipping_works\n";
        let output = refuse(names, None);
        assert!(output.status.success(), "a name is no skip: {output:?}");
    }

    #[test]
    fn an_expression_that_is_broken_or_allows_everything_is_refused() {
        for allowed in ["(", "a|", ".*", "x*"] {
            let output = refuse(b"successes:\nskipping: x\n", Some(allowed));
            assert!(!output.status.success(), "{allowed} allowed a skip");
        }
    }
}
