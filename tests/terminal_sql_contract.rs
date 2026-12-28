//! What a terminal, a pipe and a file each get from the commands that write SQL.
//!
//! `ddl`, `diff`, `mask-rules`, `partition plan` and `seed` write text that has
//! to stay exact, so they refuse to show it on a terminal when it would control
//! the terminal. `cli_contract` proves the refusal for each command. These cover
//! the ways round it: other formats, other streams, long output, and the text
//! that must not be refused.
//!
//! They need `script` for a terminal, so they run on Linux only.

#![cfg(target_os = "linux")]
// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

macro_rules! uri_or_skip {
    () => {
        match std::env::var("IGNATIUS_TEST_PG_URI") {
            Ok(uri) if !uri.is_empty() => {
                let mut uri = uri;
                if uri.contains(":ignatius_test_password_do_not_use@") {
                    uri = uri.replace(
                        ":ignatius_test_password_do_not_use@",
                        ":not-a-real-password-disposable-container@",
                    );
                }
                if let Some(pos) = uri.find("?sslmode=disable") {
                    uri.truncate(pos);
                }
                uri
            }
            _ => {
                eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
                return;
            }
        }
    };
}

/// A program that cannot see the developer's configuration or environment.
fn isolated(program: &str) -> Command {
    let mut command = Command::new(program);
    let dir = std::env::temp_dir().join(format!("ignatius-terminal-sql-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp config dir");
    command.env("IGNATIUS_CONFIG_DIR", &dir);
    command.env("IGNATIUS_DATA_DIR", dir.join("data"));
    command.env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
        "PGSSLMODE",
    ] {
        command.env_remove(key);
    }
    command.stdin(Stdio::null());
    command
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

/// What a pipe gets, once the command has succeeded.
fn piped(args: &[&str]) -> String {
    let output = isolated(env!("CARGO_BIN_EXE_ignatius"))
        .args(args)
        .output()
        .expect("run");
    assert_eq!(code(&output), 0, "{args:?}: {}", stderr(&output));
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// Runs the client on a terminal, with `redirect` as a shell would take it.
/// Returns what the terminal got, with its line ends undone, and the exit code.
fn on_a_terminal(args: &[&str], redirect: &str) -> (String, i32) {
    let quoted: Vec<String> = std::iter::once(env!("CARGO_BIN_EXE_ignatius"))
        .chain(args.iter().copied())
        .map(|arg| format!("'{}'", arg.replace('\'', "'\\''")))
        .collect();
    let line = format!("{} {redirect}", quoted.join(" "));
    let output = isolated("script")
        .args(["-e", "-q", "-c", &line, "/dev/null"])
        .env("SHELL", "/bin/sh")
        .output()
        .expect("`script` allocates a terminal");
    (stdout(&output).replace("\r\n", "\n"), code(&output))
}

/// Two schemas that are dropped with the fixture, and files beside them.
struct Fixture {
    uri: String,
    schema: String,
    empty: String,
    dir: PathBuf,
}

impl Fixture {
    /// Commits `setup`, in which `{s}` stands for the schema.
    fn seed(uri: &str, setup: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let schema = format!(
            "terminal_sql_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let empty = format!("{schema}_empty");
        let dir = std::env::temp_dir().join(&schema);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let setup = setup.replace("{s}", &schema);
        let setup =
            format!("BEGIN; CREATE SCHEMA {schema}; CREATE SCHEMA {empty}; {setup} COMMIT;");
        piped(&["query", uri, "-c", &setup]);
        Self {
            uri: uri.to_owned(),
            schema,
            empty,
            dir,
        }
    }

    fn file(&self, name: &str) -> String {
        self.dir
            .join(name)
            .to_str()
            .expect("a UTF-8 path")
            .to_owned()
    }

    fn rows(&self, table: &str) -> String {
        let sql = format!("SELECT count(*) FROM {}.{table}", self.schema);
        let args = ["query", &self.uri, "--format", "csv", "--no-header"];
        piped(&[&args[..], &["-c", &sql]].concat())
            .trim()
            .to_owned()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        let cleanup = format!("DROP SCHEMA {}, {} CASCADE", self.schema, self.empty);
        let output = isolated(env!("CARGO_BIN_EXE_ignatius"))
            .args(["query", &self.uri, "-c", &cleanup])
            .output();
        if !std::thread::panicking() {
            let output = output.expect("teardown committed synthetic fixture");
            assert_eq!(code(&output), 0, "{}", stderr(&output));
        }
    }
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).expect("the file")
}

/// JSON escapes ESC by itself but leaves DEL as it is, so JSON needs the check
/// too. The formats made for people escape both, and need no refusal.
#[test]
fn every_format_is_refused_or_escaped_on_a_terminal() {
    let uri = uri_or_skip!();
    let fixture = Fixture::seed(
        &uri,
        "CREATE TABLE {s}.\"people\u{7f}\" (id int, email text, \"note\u{7f}\" text);",
    );
    let (schema, empty) = (fixture.schema.as_str(), fixture.empty.as_str());
    let mask = ["mask-rules", &uri, "--schema", schema, "--format"];
    let seed = ["seed", &uri, "--schema", schema, "--format"];
    let diff = [
        "diff",
        &uri,
        "--source-schema",
        empty,
        "--target-schema",
        schema,
        "--format",
    ];

    for (command, format) in [
        (&mask[..], "json"),
        (&mask[..], "sql"),
        (&seed[..], "jsonl"),
        (&seed[..], "csv"),
        (&seed[..], "sql"),
        (&diff[..], "sql"),
    ] {
        let args = [command, &[format]].concat();
        assert!(piped(&args).contains('\u{7f}'), "{args:?}");
        let (shown, exit) = on_a_terminal(&args, "");
        assert_eq!(exit, 2, "{args:?}: {shown:?}");
        assert!(!shown.contains('\u{7f}'), "{args:?}: {shown:?}");
    }
    for (command, format) in [
        (&mask[..], "table"),
        (&mask[..], "plain"),
        (&seed[..], "table"),
        (&diff[..], "tree"),
        (&diff[..], "json"),
    ] {
        let args = [command, &[format]].concat();
        let (shown, exit) = on_a_terminal(&args, "");
        assert_eq!(exit, 0, "{args:?}: {shown:?}");
        assert!(shown.contains("people"), "{args:?}: {shown:?}");
        assert!(!shown.contains('\u{7f}'), "{args:?}: {shown:?}");
    }
}

/// Only where standard output goes decides: a terminal for the messages must not
/// refuse a script. A refusal shows none of a long text, though everything
/// before its last line is harmless.
#[test]
fn only_standard_output_decides_and_a_refusal_shows_none_of_the_sql() {
    let uri = uri_or_skip!();
    let body = format!("{}-- last \u{1b}[2J", "-- harmless\n".repeat(5_000));
    let fixture = Fixture::seed(
        &uri,
        &format!(
            "CREATE FUNCTION {{s}}.f() RETURNS int LANGUAGE sql AS $body$SELECT 1;\n{body}\n$body$;"
        ),
    );
    let routine = format!("{}.f", fixture.schema);
    let ddl = ["ddl", &uri, "--object", &routine];
    let exact = piped(&ddl);
    assert!(exact.contains(&body), "the whole body is written");

    let file = fixture.file("redirected.sql");
    let (shown, exit) = on_a_terminal(&ddl, &format!("> '{file}'"));
    assert_eq!((shown.as_str(), exit), ("", 0));
    assert!(read(&file) == exact, "a redirect gets the exact text");

    let messages = fixture.file("messages.txt");
    let (shown, exit) = on_a_terminal(&ddl, &format!("2> '{messages}'"));
    assert_eq!((shown.as_str(), exit), ("", 2));
    let message = read(&messages);
    assert!(message.contains("-- last \\x1B[2J"), "{message:?}");
    assert!(!message.contains('\u{1b}'), "{message:?}");
}

/// A file is exact, whatever the messages about it are shown on.
#[test]
fn a_file_written_from_a_terminal_holds_what_a_pipe_gets() {
    let uri = uri_or_skip!();
    let fixture = Fixture::seed(
        &uri,
        "CREATE TABLE {s}.people (id int, email text, \"note\u{1b}[2J\u{202e}\" text);",
    );
    let (schema, empty) = (fixture.schema.as_str(), fixture.empty.as_str());
    let name = "\"note\u{1b}[2J\u{202e}\"";
    let commands = [
        vec![
            "diff",
            &uri,
            "--source-schema",
            empty,
            "--target-schema",
            schema,
        ],
        vec!["mask-rules", &uri, "--schema", schema, "--format", "sql"],
        vec!["seed", &uri, "--schema", schema],
    ];
    for command in &commands {
        let file = fixture.file(&format!("{}.sql", command[0]));
        let exact = piped(command);
        assert!(exact.contains(name), "{exact:?}");
        let to_file = [&command[..], &["--output", &file]].concat();
        let (shown, exit) = on_a_terminal(&to_file, "");
        assert_eq!(exit, 0, "{command:?}: {shown:?}");
        assert!(!shown.contains('\u{1b}'), "{command:?}: {shown:?}");
        assert_eq!(read(&file), exact, "{command:?}");
    }

    // With a file for the text there is nothing to refuse, so the rows go in.
    let file = fixture.file("inserted.sql");
    let mut insert = commands[2].clone();
    insert.extend(["--rows", "3", "--insert", "--output", &file]);
    let (shown, exit) = on_a_terminal(&insert, "");
    assert_eq!(exit, 0, "{shown:?}");
    assert!(read(&file).contains(name));
    assert_eq!(fixture.rows("people"), "3");
}

/// The check must not cost anyone ordinary SQL: Windows line ends, tabs, names
/// over two lines, right-to-left words and joined emoji all belong in it.
#[test]
fn a_terminal_gets_ordinary_sql_whole() {
    let uri = uri_or_skip!();
    let fixture = Fixture::seed(
        &uri,
        "CREATE TABLE {s}.people (id int, email text, \"two\nlines\tand a tab\" int, \
           \"\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{1f468}\u{200d}\u{1f469}\" int); \
         CREATE FUNCTION {s}.f() RETURNS int LANGUAGE plpgsql AS \
           $body$\r\nBEGIN\r\n\tRETURN 1; -- h\u{e9}llo\r\nEND\r\n$body$;",
    );
    let (schema, empty) = (fixture.schema.as_str(), fixture.empty.as_str());
    let routine = format!("{schema}.f");
    let commands = [
        vec!["ddl", &uri, "--object", &routine],
        vec!["ddl", &uri, "--schema", schema, "--drop"],
        vec![
            "diff",
            &uri,
            "--source-schema",
            empty,
            "--target-schema",
            schema,
        ],
        vec!["mask-rules", &uri, "--schema", schema, "--format", "sql"],
        vec!["seed", &uri, "--schema", schema],
    ];
    for command in &commands {
        let exact = piped(command);
        let (shown, exit) = on_a_terminal(command, "");
        assert_eq!(exit, 0, "{command:?}: {shown:?}");
        // The terminal itself turns each line break into CR LF.
        assert_eq!(
            shown.replace('\r', ""),
            exact.replace('\r', ""),
            "{command:?}"
        );
    }
    assert!(piped(&commands[0]).contains("\r\n\tRETURN 1;"));

    // Showing the script and inserting it still go together.
    let mut insert = commands[4].clone();
    insert.extend(["--rows", "3", "--insert"]);
    let (shown, exit) = on_a_terminal(&insert, "");
    assert_eq!(exit, 0, "{shown:?}");
    assert!(shown.contains("INSERT INTO"), "{shown:?}");
    assert_eq!(fixture.rows("people"), "3");
}

/// A payload comes from whoever may send on the channel.
#[test]
fn a_payload_is_exact_in_a_file_and_escaped_on_a_terminal() {
    let uri = uri_or_skip!();
    let channel = format!("terminal_sql_{}", std::process::id());
    let payload = "a\u{1b}[2Jb";
    let directory = tempfile::tempdir().expect("temp dir");
    let file = directory.path().join("payload");
    let to_file = format!("> '{}'", file.display());
    let args = [
        "listen",
        &uri,
        &channel,
        "--timeout",
        "6",
        "--format",
        "plain",
    ];
    let (shown, _) = std::thread::scope(|scope| {
        let terminal = scope.spawn(|| on_a_terminal(&args, ""));
        let redirected = scope.spawn(|| on_a_terminal(&args, &to_file));
        std::thread::sleep(std::time::Duration::from_secs(3));
        piped(&["notify", &uri, &channel, payload]);
        redirected.join().expect("the redirected listener");
        terminal.join().expect("the listener on a terminal")
    });
    assert!(!shown.contains('\u{1b}'), "{shown:?}");
    assert!(shown.contains("[2Jb"), "{shown:?}");
    let kept = std::fs::read_to_string(&file).expect("the file");
    assert_eq!(kept, format!("{payload}\n"));
}
