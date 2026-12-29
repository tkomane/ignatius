//! QA contract for the six fixes of the code audit of 25 December 2026, from the
//! user's side: the lock tree, incomplete schema comparisons, `ALTER SYSTEM` for
//! lists, hidden passwords, names in one plan, and roles in the policy script.
//!
//! Set `IGNATIUS_TEST_PG_URI` for the tests that ask a server. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::activity::{ActivityViewMode, BackendProcess, ServerActivitySnapshot};
use ignatius::app::model::SchemaSnapshotState;
use ignatius::app::{Message, Model, update};
use ignatius::audit::SecurityAuditSnapshot;
use ignatius::cluster::alter_system_sql;
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::diagnostics::redaction::redact_text;
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::query::value::Cell;
use ignatius::snapshot::{MAX_SNAPSHOT_TABLES, SchemaSnapshot, TableSnapshot};
use ignatius::ui::Keymap;
use ignatius::ui::layout::render_to_string;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn uri_or_skip() -> Option<String> {
    match std::env::var("IGNATIUS_TEST_PG_URI") {
        Ok(uri) if !uri.is_empty() => Some(uri),
        _ => {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            None
        }
    }
}

fn unique(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "qa_{kind}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

struct Client {
    runtime: tokio::runtime::Runtime,
    session: Session,
}

impl Client {
    fn connect(uri: &str) -> Self {
        let target = resolve(
            Some(uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::from_process(),
            &Config::default().connection,
        )
        .expect("target resolves");
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(30)))
            .expect("connect");
        Self { runtime, session }
    }

    /// The rows of the last statement, NULL as an empty text, or the error.
    fn try_rows(&self, sql: &str) -> Result<Vec<Vec<String>>, String> {
        let mut execution = self
            .runtime
            .block_on(self.session.execute(sql, 10_000, JobId(1)));
        if !matches!(execution.status, ExecutionStatus::Succeeded) {
            return Err(format!("{sql}: {:?}", execution.error));
        }
        Ok(execution
            .statements
            .pop()
            .and_then(|statement| statement.result_set)
            .map(|set| set.rows.to_vec())
            .unwrap_or_default()
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|cell| match cell {
                        Cell::Text(text) => text.to_string(),
                        Cell::Null => String::new(),
                    })
                    .collect()
            })
            .collect())
    }

    fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        self.try_rows(sql).expect("the statement runs")
    }

    fn text(&self, sql: &str) -> String {
        self.rows(sql)[0][0].clone()
    }
}

/// The same server and login, another database.
fn in_database(uri: &str, database: &str) -> String {
    let (server, options) = uri.split_once('?').unwrap_or((uri, ""));
    let (server, _) = server.rsplit_once('/').expect("a database in the URI");
    let mark = if options.is_empty() { "" } else { "?" };
    format!("{server}/{database}{mark}{options}")
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn ignatius(arguments: &[&str]) -> Run {
    let root: PathBuf = std::env::temp_dir().join(unique("audit_fixes"));
    std::fs::create_dir_all(&root).expect("create the configuration directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", &root)
        .env("IGNATIUS_DATA_DIR", root.join("data"))
        .env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGOPTIONS",
    ] {
        command.env_remove(key);
    }
    let output = command.args(arguments).output().expect("run ignatius");
    let _ = std::fs::remove_dir_all(&root);
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("UTF-8"),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn report(arguments: &[&str]) -> String {
    let run = ignatius(arguments);
    assert_eq!(run.code, Some(0), "{arguments:?}: {}", run.stderr);
    run.stdout
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
}

// 1. The lock tree.

fn backend(pid: i32, blocked_by: &[i32]) -> BackendProcess {
    BackendProcess {
        pid,
        backend_start: None,
        query_start: None,
        database: "orders".to_owned(),
        username: "app".to_owned(),
        application_name: String::new(),
        client_addr: "local".to_owned(),
        state: "active".to_owned(),
        wait_event_type: None,
        wait_event: None,
        query_age_ms: Some(1),
        xact_age_ms: Some(1),
        query: "SELECT 1".to_owned(),
        blocked_by: blocked_by.to_vec(),
        lock_summary: None,
        is_self: false,
    }
}

/// Whatever the shape, each session that waits or blocks has one line, and what it
/// blocks is complete.
#[test]
fn every_shape_of_lock_wait_lists_each_session_once() {
    for (shape, edges) in [
        (
            "one queue",
            vec![(2, vec![1]), (3, vec![1, 2]), (4, vec![1, 2, 3])],
        ),
        ("two holders, one waiter", vec![(3, vec![1, 2])]),
        ("a cycle", vec![(1, vec![2]), (2, vec![1])]),
        (
            "a cycle behind a holder",
            vec![(2, vec![1, 3]), (3, vec![2])],
        ),
        (
            "a cycle beside a chain",
            vec![(1, vec![2]), (2, vec![1]), (9, vec![8])],
        ),
        ("two separate chains", vec![(2, vec![1]), (4, vec![3])]),
        (
            "a holder that is not visible",
            vec![(5, vec![0]), (6, vec![0, 5])],
        ),
    ] {
        let involved: BTreeSet<i32> = edges
            .iter()
            .flat_map(|(pid, by)| by.iter().copied().chain([*pid]))
            .collect();
        let snapshot = ServerActivitySnapshot {
            backends: involved
                .iter()
                .filter(|pid| **pid != 0)
                .map(|pid| {
                    let by = edges.iter().find(|(waiter, _)| waiter == pid);
                    backend(*pid, by.map_or(&[], |(_, by)| by))
                })
                .collect(),
            ..ServerActivitySnapshot::default()
        };
        let tree = snapshot.lock_blocker_tree();
        let mut listed: Vec<i32> = tree.iter().map(|node| node.backend.pid).collect();
        listed.sort_unstable();
        assert_eq!(listed, involved.into_iter().collect::<Vec<_>>(), "{shape}");
        for node in &tree {
            let waiting: Vec<i32> = edges
                .iter()
                .filter(|(_, by)| by.contains(&node.backend.pid))
                .map(|(pid, _)| *pid)
                .collect();
            assert_eq!(node.blocking_pids, waiting, "{shape}: {}", node.backend.pid);
        }
        let text = snapshot.render_text(ActivityViewMode::LocksTree, false);
        let several = edges.iter().any(|(_, by)| by.len() > 1);
        assert_eq!(text.contains("is listed once"), several, "{shape}: {text}");
    }
}

/// Two sessions share a lock and eight others queue for it on a real server.
#[test]
fn a_real_lock_queue_lists_each_session_once_and_counts_who_waits() {
    const WAITERS: usize = 8;
    let Some(uri) = uri_or_skip() else { return };
    let watcher = Client::connect(&uri);
    let table = unique("queue");
    watcher.rows(&format!("CREATE TABLE public.{table} (a int)"));
    let holders = [Client::connect(&uri), Client::connect(&uri)];
    let mut pids = Vec::new();
    for holder in &holders {
        pids.push(holder.text("SELECT pg_backend_pid()::text"));
        holder.rows("BEGIN");
        holder.rows(&format!("LOCK TABLE public.{table} IN SHARE MODE"));
    }
    let mut waiting = Vec::new();
    for place in 1..=WAITERS {
        let waiter = Client::connect(&uri);
        pids.push(waiter.text("SELECT pg_backend_pid()::text"));
        let change = format!("INSERT INTO public.{table} VALUES ({place})");
        let lock = format!("LOCK TABLE public.{table} IN ACCESS EXCLUSIVE MODE; {change}");
        waiting.push(std::thread::spawn(move || {
            waiter.rows(&format!("BEGIN; {lock}; COMMIT"));
        }));
        let deadline = Instant::now() + Duration::from_secs(20);
        while watcher.text(&format!(
            "SELECT count(*)::text FROM pg_locks \
             WHERE NOT granted AND relation = 'public.{table}'::regclass"
        )) != place.to_string()
        {
            assert!(Instant::now() < deadline, "waiter {place} never waited");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    let text = report(&["activity", &uri, "--locks", "--ascii"]);
    let document = json(&report(&["activity", &uri, "--locks", "--format", "json"]));
    for holder in &holders {
        holder.rows("COMMIT");
    }
    for waiter in waiting {
        waiter.join().expect("the waiter ends");
    }
    watcher.rows(&format!("DROP TABLE public.{table}"));

    let tree = document["lock_blocker_tree"].as_array().expect("a tree");
    for (place, pid) in pids.iter().enumerate() {
        let number: i64 = pid.parse().expect("a PID");
        let nodes: Vec<&Value> = tree.iter().filter(|node| node["pid"] == number).collect();
        assert_eq!(nodes.len(), 1, "{pid} in {tree:?}");
        // Each holder blocks every waiter, and each waiter those behind it.
        let behind = WAITERS.min(pids.len() - 1 - place);
        let blocked = nodes[0]["blocking_pids"].as_array().expect("PIDs");
        assert_eq!(blocked.len(), behind, "{}", nodes[0]);
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| line.contains(&format!("] PID {pid} ")))
            .collect();
        assert_eq!(lines.len(), 1, "{pid} in {text}");
        let count = lines[0].contains(&format!(" blocks={behind} "));
        assert_eq!(count, behind > 0, "{}", lines[0]);
    }
}

// 2. A comparison that reached a limit.

/// 501 tables, a change in the last one, and every way to ask for the result.
#[test]
fn a_check_that_could_not_compare_everything_does_not_pass() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let database = unique("limit");
    admin.rows(&format!("CREATE DATABASE {database}"));
    let uri = in_database(&uri, &database);
    let owner = Client::connect(&uri);
    owner.rows(
        "CREATE SCHEMA a; CREATE SCHEMA z; CREATE TABLE z.last (id int); \
         DO $$ BEGIN FOR n IN 1..500 LOOP \
         EXECUTE format('CREATE TABLE a.t%s ()', n); END LOOP; END $$",
    );
    let directory = std::env::temp_dir().join(&database);
    std::fs::create_dir_all(&directory).expect("a directory");
    let baseline = |name: &str, schema: &[&str]| {
        let path = directory.join(name).to_str().expect("UTF-8").to_owned();
        let mut arguments = vec!["snapshot", "capture", &uri, "-f", "json", "-o", &path];
        arguments.extend(schema);
        report(&arguments);
        path
    };
    let whole = baseline("whole.json", &[]);
    let last = baseline("last.json", &["--schema", "z"]);
    owner.rows("ALTER TABLE z.last ALTER COLUMN id TYPE bigint");

    for (threshold, code) in [("breaking", 1), ("warning", 1), ("any", 1), ("never", 0)] {
        for (format, says) in [
            ("table", "INCOMPLETE"),
            ("plain", "status=incomplete\nincomplete=true"),
            ("json", "\"incomplete\": true"),
        ] {
            let run = ignatius(&[
                "snapshot",
                "check",
                &uri,
                "--against",
                &whole,
                "--fail-on",
                threshold,
                "-f",
                format,
            ]);
            assert_eq!(run.code, Some(code), "{threshold} {format}: {}", run.stderr);
            assert!(run.stdout.contains(says), "{threshold}: {}", run.stdout);
            assert!(!run.stdout.contains("NO DRIFT"), "{}", run.stdout);
            assert!(run.stderr.contains("is incomplete"), "{}", run.stderr);
            assert!(
                run.stderr.contains("snapshot capture --schema"),
                "{}",
                run.stderr
            );
        }
    }

    // What the message advises finds the change, and says nothing of a limit.
    let run = ignatius(&["snapshot", "check", &uri, "--against", &last, "-f", "json"]);
    let found = json(&run.stdout);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(found["incomplete"], false, "{found}");
    assert_eq!(found["breaking_count"], 1, "{found}");
    assert_eq!(found["findings"][0]["object"], "z.last.id", "{found}");

    // Only the baseline reached the limit now.
    owner.rows("DROP TABLE a.t1; DROP TABLE a.t2");
    let run = ignatius(&["snapshot", "check", &uri, "--against", &whole]);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.stdout.contains("DRIFT DETECTED"), "{}", run.stdout);
    assert!(run.stdout.contains("reached its limit"), "{}", run.stdout);
    assert!(run.stderr.contains("is incomplete"), "{}", run.stderr);

    drop(owner);
    let _ = std::fs::remove_dir_all(&directory);
    admin.rows(&format!("DROP DATABASE {database} WITH (FORCE)"));
}

/// The workbench says the same, on a small screen too.
#[test]
fn the_workbench_does_not_call_a_cut_off_comparison_free_of_drift() {
    let table = |number: usize| TableSnapshot {
        schema: "public".to_owned(),
        name: format!("t{number:04}"),
        columns: Vec::new(),
        constraints: Vec::new(),
        indexes: Vec::new(),
        rls_enabled: false,
        rls_forced: false,
        policies: Vec::new(),
    };
    for (tables, complete) in [(3, true), (MAX_SNAPSHOT_TABLES + 1, false)] {
        let mut snapshot = SchemaSnapshot::new(None);
        snapshot.tables = (0..tables).map(table).collect();
        let snapshot = snapshot.finalize();
        let mut model = Model::new(100);
        model.schema_snapshot = Some(SchemaSnapshotState {
            baseline: Some(snapshot.clone()),
            ..SchemaSnapshotState::default()
        });
        let request = model.schema_snapshot_request;
        let loaded = Message::SchemaSnapshotLoaded {
            request,
            result: Box::new(Ok(snapshot)),
        };
        let _ = update(&mut model, loaded);
        let state = model.schema_snapshot.as_ref().expect("the overlay");
        let status = state.status_message.as_deref().expect("a status");
        assert_eq!(status.contains("no drift"), complete, "{status}");
        let screen = render_to_string(&model, &Keymap::new(), &model.presentation, 80, 24);
        assert_eq!(screen.contains("NO DRIFT"), complete, "{screen}");
        assert_eq!(screen.contains("INCOMPLETE"), !complete, "{screen}");
        assert_eq!(
            screen.contains("takes one --schema."),
            !complete,
            "{screen}"
        );
    }
}

// 3. ALTER SYSTEM.

/// For every setting that takes several items, the statement writes back the value
/// that the server has, and never an empty name. This asks the server which settings
/// those are, so a new one in a later PostgreSQL fails here.
///
/// Nothing is reloaded, so no value takes effect.
#[test]
fn alter_system_writes_back_what_the_server_shows_for_every_list() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let written = |name: &str| {
        admin
            .rows(&format!(
                "SELECT setting FROM pg_file_settings \
                 WHERE name = '{name}' AND sourcefile LIKE '%postgresql.auto.conf'"
            ))
            .pop()
            .map(|mut row| row.remove(0))
    };
    let names = admin.rows(
        "SELECT name FROM pg_settings WHERE vartype = 'string' AND context <> 'internal' \
         AND name NOT IN (SELECT name FROM pg_file_settings \
             WHERE sourcefile LIKE '%postgresql.auto.conf') \
         ORDER BY name",
    );
    let mut lists = Vec::new();
    for name in names.into_iter().flatten() {
        let two = format!("ALTER SYSTEM SET {name} = 'Qa, \"a', '$user', 'qa_b'");
        if admin.try_rows(&two).is_err() {
            continue;
        }
        let before = written(&name).expect("the entry");
        admin.rows(&format!("ALTER SYSTEM RESET {name}"));
        admin.rows(&alter_system_sql(&name, &before));
        let after = written(&name);
        // What an unset list shows, on most servers for most of them.
        admin.rows(&alter_system_sql(&name, ""));
        let empty = written(&name);
        admin.rows(&format!("ALTER SYSTEM RESET {name}"));

        assert_eq!(after.as_deref(), Some(before.as_str()), "{name}");
        assert_ne!(empty.as_deref(), Some("\"\""), "{name}");
        if before.starts_with('"') {
            lists.push(name);
        }
    }
    for known in [
        "shared_preload_libraries",
        "search_path",
        "temp_tablespaces",
    ] {
        assert!(lists.iter().any(|name| name == known), "{lists:?}");
    }
}

/// PostgreSQL reads a schema name without quotes in lower case, but a file name as
/// it is.
#[test]
fn a_name_without_quotes_keeps_its_meaning() {
    assert!(alter_system_sql("search_path", "Sales, \"Sales\"").contains("'sales', 'Sales'"));
    assert!(
        alter_system_sql("unix_socket_directories", "/tmp/Pg A, /run")
            .contains("'/tmp/Pg A', '/run'")
    );
    assert!(alter_system_sql("listen_addresses", "a, b").contains("= 'a, b'"));
}

// 4. Passwords.

/// A small generator, so that a failure can be repeated.
struct Pick(u64);

impl Pick {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from((self.0 >> 11) % limit as u64).expect("small")
    }
}

fn escape(text: &str, special: impl Fn(char) -> bool) -> String {
    text.chars()
        .flat_map(|c| special(c).then_some('\\').into_iter().chain([c]))
        .collect()
}

/// Every way to write a password down hides all of it, and nothing of the text
/// behind it is lost.
#[test]
fn no_part_of_a_generated_password_stays_visible() {
    const SPECIAL: &str = "&\"' \\/?#@:=;,$`(){}[]<>|%!~\u{e9}\u{65e5}";
    let special: Vec<char> = SPECIAL.chars().collect();
    let in_double_quotes = |c| matches!(c, '"' | '\\' | '$' | '`');
    let mut pick = Pick(0x9e37_79b9_7f4a_7c15);
    for _ in 0..5_000 {
        // `Zq` is in no other text, so one that is left is a part of the password.
        let mut password = String::from("Zq");
        for _ in 0..=pick.below(4) {
            password.push(special[pick.below(special.len())]);
            password.push_str("Zq");
        }
        let encoded: String = password
            .bytes()
            .map(|byte| match byte {
                b'a'..=b'z' | b'A'..=b'Z' => char::from(byte).to_string(),
                _ => format!("%{byte:02X}"),
            })
            .collect();
        let quoted = format!("'{}'", escape(&password, |c| matches!(c, '\\' | '\'')));
        let bare = escape(&password, |c| matches!(c, '\\' | '\'' | ' '));
        let shell = format!("'{}'", password.replace('\'', "'\\''"));
        let python = format!("'{}'", password.replace('\'', "'\"'\"'"));
        let double = format!("\"{}\"", escape(&password, in_double_quotes));
        let shell_bare = escape(&password, |c| c.is_ascii() && !c.is_ascii_alphanumeric());
        let mut texts = vec![
            format!("host=h password={quoted} dbname=TAIL"),
            format!("host=h password={bare} dbname=TAIL"),
            format!("postgresql://u:{encoded}@h/db?application_name=TAIL"),
            format!("postgresql://h/db?password={encoded}&application_name=TAIL"),
            format!("PGPASSWORD={shell} psql TAIL"),
            format!("PGPASSWORD={python} psql TAIL"),
            format!("PGPASSWORD={double} psql TAIL"),
            format!("PGPASSWORD={shell_bare} psql TAIL"),
            format!("PGHOST=h\nPGPASSWORD={shell}\nPGUSER=TAIL"),
            format!("PGHOST=h\nPGPASSWORD={double}\nPGUSER=TAIL"),
        ];
        for value in [&quoted, &bare] {
            let dsn = Value::from(format!("host=h password={value}"));
            texts.push(format!("{{\"dsn\":{dsn},\"next\":\"TAIL\"}}"));
        }
        if !password.contains(' ') {
            texts.push(format!("PGPASSWORD={password}\nPGHOST=TAIL"));
            texts.push(format!(
                "PGPASSWORD={password}\nPGPASSWORD={password}\nPGHOST=TAIL"
            ));
            texts.push(format!("5\" disk\nlogin \"app\" password={password} TAIL"));
        }
        for text in texts {
            let safe = redact_text(&text);
            assert!(!safe.contains("Zq"), "{text}\n{safe}");
            assert!(safe.contains("TAIL"), "{text}\n{safe}");
        }
    }
}

/// A long text full of passwords takes no more than a moment.
#[test]
fn hiding_passwords_in_a_long_line_stays_fast() {
    let started = Instant::now();
    for pattern in ["password=ab\" ", "password='", "password=\"a", "password="] {
        let safe = redact_text(&pattern.repeat(100_000));
        assert!(safe.contains("[redacted]"));
    }
    // Quadratic work takes minutes here.
    assert!(started.elapsed() < Duration::from_secs(30));
}

// 5. Names in a plan.

/// Controls and direction marks in the names that PostgreSQL returns in a plan are
/// escaped for one query as for two, and JSON gives the names back unchanged.
#[test]
fn names_in_a_plan_are_escaped_for_one_query_and_for_two() {
    let Some(uri) = uri_or_skip() else { return };
    let server = Client::connect(&uri);
    let database = unique("plan");
    server.rows(&format!("CREATE DATABASE {database}"));
    // The plan shows this setting too.
    server.rows(&format!(
        "ALTER DATABASE {database} SET search_path = 'qa\u{1b}[2J\u{85}', public"
    ));
    let uri = in_database(&uri, &database);
    let admin = Client::connect(&uri);
    let table = format!("{}\u{1b}[2J\u{202e}\n", unique("t"));
    let index = format!("{}\u{9b}\u{7f}\u{2066}\r", unique("i"));
    admin.rows(&format!(
        "CREATE TABLE public.\"{table}\" (a int); \
         CREATE INDEX \"{index}\" ON public.\"{table}\" (a); \
         INSERT INTO public.\"{table}\" SELECT generate_series(1, 5000); \
         ANALYZE public.\"{table}\""
    ));
    let one = format!("SELECT a FROM public.\"{table}\" WHERE a = 7");
    let all = format!("SELECT * FROM public.\"{table}\"");
    for queries in [
        vec!["--baseline", &one],
        vec!["--baseline", &all],
        vec!["--baseline", &all, "--candidate", &one],
    ] {
        for format in ["table", "plain", "json"] {
            let mut arguments = vec!["plan-diff", &uri, "--format", format];
            arguments.extend(&queries);
            let shown = report(&arguments);
            let raw = shown
                .chars()
                .find(|c| (c.is_control() && *c != '\n') || ('\u{200e}'..='\u{2069}').contains(c));
            assert_eq!(raw, None, "{format} {queries:?}: {shown:?}");
            if queries.len() == 2 {
                assert!(shown.contains("search_path"), "{shown}");
            }
            if format == "json" {
                let names = json(&shown).to_string();
                let name = if queries.contains(&one.as_str()) {
                    &index
                } else {
                    &table
                };
                let name = Value::from(name.as_str()).to_string();
                assert!(names.contains(&name), "{name}: {names}");
            }
        }
    }
    drop(admin);
    server.rows(&format!("DROP DATABASE {database} WITH (FORCE)"));
}

// 6. Roles in the policy script.

/// The script makes the policies that it was made from, for the same roles. One of
/// them is named "PUBLIC", which is a role and not everyone.
#[test]
fn the_policy_script_gives_each_policy_back_to_the_same_roles() {
    let Some(uri) = uri_or_skip() else { return };
    let admin = Client::connect(&uri);
    let schema = unique("rls");
    let roles = [
        format!("{schema} Mixed"),
        format!("{schema}, \"x\"; --"),
        "PUBLIC".to_owned(),
    ];
    let quoted: Vec<String> = roles
        .iter()
        .map(|role| format!("\"{}\"", role.replace('"', "\"\"")))
        .collect();
    for role in &quoted {
        let _ = admin.try_rows(&format!("CREATE ROLE {role}"));
    }
    admin.rows(&format!(
        "CREATE SCHEMA {schema}; CREATE TABLE {schema}.t (a int); \
         ALTER TABLE {schema}.t ENABLE ROW LEVEL SECURITY; \
         CREATE POLICY everyone ON {schema}.t USING (a > 0); \
         CREATE POLICY \"named PUBLIC\" ON {schema}.t FOR SELECT TO {} USING (a > 1); \
         CREATE POLICY several ON {schema}.t AS RESTRICTIVE TO {} \
             USING (a > 2) WITH CHECK (a > 3)",
        quoted[2],
        quoted.join(", ")
    ));
    let policies = || {
        admin.rows(&format!(
            "SELECT polname::text, polcmd::text, polpermissive::text, \
                 ARRAY(SELECT unnest(polroles) ORDER BY 1)::text, \
                 pg_get_expr(polqual, polrelid), pg_get_expr(polwithcheck, polrelid) \
             FROM pg_policy WHERE polrelid = '{schema}.t'::regclass ORDER BY polname"
        ))
    };
    let before = policies();
    let audit: SecurityAuditSnapshot = admin
        .runtime
        .block_on(admin.session.security_audit(Some(&schema)))
        .expect("the audit");
    let script = SecurityAuditSnapshot::reviewed_rls_remediation_sql(&audit.tables[0]);
    let shown = json(&audit.render_json());
    // The script is run on the table that it was read from, where every policy
    // exists, and has to bring back what changed since.
    let other = &quoted[0];
    admin.rows(&format!(
        "ALTER POLICY everyone ON {schema}.t TO {other} USING (a > 9); \
         ALTER POLICY several ON {schema}.t TO PUBLIC USING (a > 9) WITH CHECK (a > 9); \
         ALTER POLICY \"named PUBLIC\" ON {schema}.t TO PUBLIC USING (a > 9)"
    ));
    assert_ne!(policies(), before);
    let ran = admin.try_rows(&script);
    let after = policies();
    admin.rows(&format!("DROP SCHEMA {schema} CASCADE"));
    for role in &quoted {
        admin.rows(&format!("DROP ROLE {role}"));
    }

    assert!(ran.is_ok(), "{ran:?}\n{script}");
    assert_eq!(before.len(), 3);
    assert_eq!(after, before, "{script}");
    // The report names everyone as before.
    let everyone = shown["tables"][0]["policies"]
        .as_array()
        .expect("policies")
        .iter()
        .find(|policy| policy["policy_name"] == "everyone")
        .expect("the policy");
    assert_eq!(everyone["roles"], serde_json::json!(["PUBLIC"]));
}
