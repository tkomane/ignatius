//! QA contract for the smaller faults fixed before 0.1.0, from the side of the person
//! who meets them: drafted filters, schemas and passwords read as `psql` reads them,
//! seed exports, scripts that drop routines, and names on a terminal.
//!
//! What PostgreSQL decides is asked of a server. Set `IGNATIUS_TEST_PG_URI` for those
//! tests. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::app::result_filter::{
    build_cell_exclude_expression, build_cell_filter_expression, build_filter_where_clause,
    filter_rows,
};
use ignatius::config::Config;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, resolve};
use ignatius::postgres::metadata::{ObjectKind, ObjectSummary};
use ignatius::postgres::session::{self, Session};
use ignatius::query::result::{ExecutionStatus, JobId, ResultSet};
use ignatius::query::statement_ops::toggle_statement_explain_at;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

struct Server {
    uri: String,
    runtime: tokio::runtime::Runtime,
    session: Session,
    /// A schema and a role of this name belong to the test.
    own: String,
}

impl Server {
    fn or_skip() -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
        if uri.is_empty() {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        }
        let target = resolve(
            Some(&uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &Config::default().connection,
        )
        .expect("the target resolves");
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(60)))
            .expect("connect");
        let own = format!(
            "qa_sf_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let server = Self {
            uri,
            runtime,
            session,
            own,
        };
        server.run(&format!("CREATE SCHEMA {}", server.own));
        Some(server)
    }

    /// The last result of a script that has to succeed.
    fn run(&self, sql: &str) -> Option<ResultSet> {
        let mut done = self
            .runtime
            .block_on(self.session.execute(sql, 10_000, JobId(1)));
        assert_eq!(
            done.status,
            ExecutionStatus::Succeeded,
            "{sql}\n{:?}",
            done.error
        );
        done.statements.pop().and_then(|last| last.result_set)
    }

    fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        texts(&self.run(sql).expect("rows"))
    }

    /// The URI of the role that belongs to the test, without a password.
    fn as_own_role(&self, password: &str) -> String {
        let (front, host) = self.uri.rsplit_once('@').expect("a user in the URI");
        let scheme = front.split_once("://").expect("a scheme").0;
        format!("{scheme}://{}{password}@{host}", self.own)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let own = &self.own;
        for sql in [
            format!("DROP SCHEMA IF EXISTS {own} CASCADE"),
            format!("DROP ROLE IF EXISTS {own}"),
        ] {
            let _ = self
                .runtime
                .block_on(self.session.execute(&sql, 1, JobId(2)));
        }
    }
}

fn texts(set: &ResultSet) -> Vec<Vec<String>> {
    set.rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| cell.raw().unwrap_or("[null]").to_owned())
                .collect()
        })
        .collect()
}

/// Runs the binary with nothing of this machine: exit code, stdout, stderr.
fn ignatius(environment: &[(&str, &Path)], arguments: &[&str]) -> (Option<i32>, String, String) {
    let home = tempfile::tempdir().expect("a directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", home.path())
        .env("IGNATIUS_DATA_DIR", home.path().join("data"));
    for key in [
        "IGNATIUS_LOG",
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGPASSFILE",
        "PGOPTIONS",
    ] {
        command.env_remove(key);
    }
    let output = command
        .envs(environment.iter().copied())
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The rows left on screen and the rows of the drafted `WHERE` are the same, whatever
/// the type writes: an address without its netmask, a boolean as `t`, spaces at the end.
#[test]
fn a_drafted_filter_finds_the_rows_that_the_filter_shows() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let columns = [
        (
            "text",
            r"'a','A','%','_','a%b','a_b','axb','A\b','it''s','IT''S','t','T','true','a ','É','é',''",
        ),
        ("inet", "'fe80::1','FE80::2','10.0.0.1','fe80::/64'"),
        ("char(4)", "'a','B','b'"),
        ("boolean", "true,false"),
        ("float8", "'Infinity','NaN','1e300','1.5'"),
        (
            "uuid",
            "'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11','a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a12'",
        ),
        ("jsonb", r#"'{"A": 1}','{"a": 1}'"#),
        ("bytea", r"'\xDEAD','\x00'"),
    ];
    for (kind, values) in columns {
        let source =
            format!("SELECT x FROM unnest(ARRAY[{values},NULL]::{kind}[]) WITH ORDINALITY v(x, n)");
        let set = server.run(&source).expect("rows");
        let mut filters: Vec<String> = ["x:null", "x:!null"].map(str::to_owned).into();
        for row in &set.rows {
            filters.push(build_cell_filter_expression("x", &row[0]));
            filters.push(build_cell_exclude_expression("x", &row[0]));
        }
        if kind == "text" {
            filters.extend(["x:%", "x:_", "x:^a_", "x:$B", "x:empty", "!%"].map(str::to_owned));
        }
        for filter in filters {
            let shown: Vec<&Vec<_>> = filter_rows(&set, &filter)
                .into_iter()
                .map(|row| &set.rows[row])
                .collect();
            let drafted = build_filter_where_clause(&filter, &set.columns).expect("a draft");
            let found = server
                .run(&format!("{source} {drafted} ORDER BY n"))
                .expect("rows");
            assert_eq!(
                found.rows.iter().collect::<Vec<_>>(),
                shown,
                "{kind} {filter}: {drafted}"
            );
        }
    }
}

/// A flag, the URI and `options` name the schema that the server would.
#[test]
fn a_schema_in_the_search_path_is_the_one_that_the_server_reads() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let own = &server.own;
    let mixed = own.to_uppercase();
    server.run(&format!("CREATE SCHEMA \"{mixed}\""));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for (path, encoded) in [
            (mixed.clone(), mixed.clone()),
            (format!("\"{mixed}\""), format!("%22{mixed}%22")),
            (own.clone(), own.clone()),
        ] {
            let read = server.rows(&format!(
                "SELECT set_config('search_path', '{path}', false); SELECT current_schema()"
            ));
            let join = if server.uri.contains('?') { '&' } else { '?' };
            let uri = &server.uri;
            for target in [
                vec![uri.clone(), "--search-path".into(), path.clone()],
                vec![format!("{uri}{join}search_path={encoded}")],
                vec![format!("{uri}{join}options=-csearch_path%3D{encoded}")],
            ] {
                let mut arguments = vec!["query", "--format", "csv"];
                arguments.extend(target.iter().map(String::as_str));
                arguments.extend(["-c", "SELECT current_schema() AS s"]);
                let (code, stdout, stderr) = ignatius(&[], &arguments);
                assert_eq!(code, Some(0), "{path}: {stderr}");
                assert_eq!(stdout.lines().nth(1), Some(&*read[0][0]), "{arguments:?}");
            }
        }
    }));
    server.run(&format!("DROP SCHEMA \"{mixed}\""));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

/// `psql` signs in with these files, or is refused, in the same way.
#[test]
fn a_space_at_the_end_of_a_password_file_line_is_part_of_the_password() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let own = &server.own;
    server.run(&format!("CREATE ROLE {own} LOGIN PASSWORD 'qa '"));
    let directory = tempfile::tempdir().expect("a directory");
    let file = directory.path().join("pgpass");
    for (line, signs_in) in [
        ("qa \n", true),
        ("qa \r\n", true),
        ("qa ", true),
        ("qa\n", false),
        ("qa  \n", false),
    ] {
        std::fs::write(&file, format!("*:*:*:{own}:{line}")).expect("a password file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))
                .expect("a private file");
        }
        let (code, _, stderr) = ignatius(
            &[("PGPASSFILE", &file)],
            &["query", &server.as_own_role(""), "-c", "SELECT 1"],
        );
        assert_eq!(code == Some(0), signs_in, "{line:?}: {code:?} {stderr}");
    }
}

/// Everyone and a role that is called `PUBLIC` are two grantees, to every role.
#[test]
fn an_audit_keeps_everyone_apart_from_a_role_called_public() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let own = &server.own;
    let ours = server.rows("SELECT count(*) FROM pg_roles WHERE rolname = 'PUBLIC'")[0][0] == "0";
    if !ours {
        eprintln!("skipping: the server has a role called PUBLIC already");
        return;
    }
    server.run(&format!(
        "CREATE ROLE \"PUBLIC\"; CREATE ROLE {own} LOGIN PASSWORD 'qa';
         CREATE TABLE {own}.t (a int);
         GRANT SELECT ON {own}.t TO PUBLIC;
         GRANT INSERT, UPDATE ON {own}.t TO \"PUBLIC\" WITH GRANT OPTION"
    ));
    let answers = [server.uri.clone(), server.as_own_role(":qa")]
        .map(|uri| ignatius(&[], &["audit", &uri, "--schema", own, "--format", "json"]));
    server.run(&format!("DROP TABLE {own}.t; DROP ROLE \"PUBLIC\""));
    for (code, stdout, stderr) in answers {
        assert_eq!(code, Some(0), "{stderr}");
        let report: serde_json::Value = serde_json::from_str(&stdout).expect("JSON");
        let mut found: Vec<String> = report["grants"]
            .as_array()
            .expect("grants")
            .iter()
            .filter(|grant| grant["grantee"] == "PUBLIC")
            .map(|grant| format!("{} {}", grant["privileges"], grant["grantable_privileges"]))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                r#"["INSERT","UPDATE"] ["INSERT","UPDATE"]"#,
                r#"["SELECT"] []"#
            ]
        );
    }
}

/// One seed gives the same rows as SQL, JSON lines and CSV, with names and values that
/// need quotes in each of them.
#[test]
fn a_seed_gives_the_same_rows_in_every_format() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let own = &server.own;
    server.run(&format!(
        r#"CREATE TYPE {own}.mood AS ENUM ('it''s', 'sad, "very"', 'a\b', '''');
           CREATE TABLE {own}.t (id int PRIMARY KEY, "a,""b""" {own}.mood NOT NULL,
                                 "two words" varchar(5) NOT NULL, price numeric(6,2) NOT NULL)"#
    ));
    let export = |format: &str| {
        let (code, stdout, stderr) = ignatius(
            &[],
            &[
                "seed",
                &server.uri,
                "--schema",
                own,
                "--rows",
                "80",
                "--seed",
                "11",
                "--format",
                format,
            ],
        );
        assert_eq!(code, Some(0), "{stderr}");
        stdout
    };
    server.run(&export("sql"));
    let inserted = server.rows(&format!(
        r#"SELECT id::text, "a,""b"""::text, "two words", price::text FROM {own}.t ORDER BY t.id"#
    ));
    assert_eq!(inserted.len(), 80);
    for value in ["it's", r#"sad, "very""#, r"a\b", "'"] {
        assert!(
            inserted.iter().any(|row| row[1] == value),
            "never chosen: {value}"
        );
    }
    let names = ["id", r#"a,"b""#, "two words", "price"];
    let lines: Vec<Vec<String>> = export("jsonl")
        .lines()
        .map(|line| {
            let row: serde_json::Value = serde_json::from_str(line).expect("JSON");
            names
                .map(|name| row["data"][name].as_str().expect("a text").to_owned())
                .into()
        })
        .collect();
    assert_eq!(lines, inserted);

    let quoted = |value: &str| {
        if value.contains([',', '"']) {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_owned()
        }
    };
    let expected: Vec<String> = std::iter::once(names.map(str::to_owned).to_vec())
        .chain(inserted)
        .map(|row| {
            row.iter()
                .map(|value| quoted(value))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect();
    let csv = export("csv");
    let written: Vec<&str> = csv
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(written, expected);
}

/// The script drops each routine of the name and makes it again, with arguments that
/// need quotes, have a default or go out.
#[test]
fn a_definition_with_its_drops_replaces_every_routine_of_the_name() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let own = &server.own;
    server.run(&format!(
        r#"CREATE TYPE {own}."My ""T" AS (a int);
           CREATE FUNCTION {own}."f x"(a int DEFAULT 3, VARIADIC r text[] DEFAULT '{{}}')
               RETURNS int LANGUAGE sql AS 'SELECT 1';
           CREATE FUNCTION {own}."f x"("In, it" {own}."My ""T", OUT o int, INOUT io text)
               LANGUAGE sql AS 'SELECT 1, $2';
           CREATE FUNCTION {own}."f x"() RETURNS TABLE (x int) LANGUAGE sql AS 'SELECT 1';
           CREATE PROCEDURE {own}."f x"(INOUT a int, b date) LANGUAGE plpgsql AS 'BEGIN END';
           CREATE PROCEDURE {own}.alone(a int, OUT b int) LANGUAGE plpgsql AS 'BEGIN END'"#
    ));
    for (name, count) in [("f x", 4), ("alone", 1)] {
        let routines = || {
            server.rows(&format!(
                "SELECT oid::text, prokind::text, pg_get_functiondef(oid) FROM pg_proc
                 WHERE pronamespace = '{own}'::regnamespace AND proname = '{name}' ORDER BY 3"
            ))
        };
        let before = routines();
        let object = ObjectSummary {
            kind: ObjectKind::Function,
            schema: own.clone(),
            name: name.to_owned(),
            readable: true,
            detail: None,
        };
        let definition = server
            .runtime
            .block_on(server.session.definition(&object))
            .expect("a definition");
        server.run(&definition.full_script(true));
        let after = routines();
        assert_eq!(after.len(), count);
        for (old, new) in before.iter().zip(&after) {
            assert_ne!(old[0], new[0], "not dropped: {}", old[2]);
            assert_eq!(old[1..], new[1..]);
        }
    }
}

/// `EXPLAIN` comes and goes, and what stands before the statement stays.
#[test]
fn explain_toggles_twice_back_to_the_statement() {
    for before in [
        "",
        "/* a */ ",
        "-- a\n",
        "/* a /* b */ 'c */\n-- d\n/* é */",
        "SELECT 0; /* EXPLAIN */ ",
    ] {
        let toggled = |sql: &str| {
            let edit = toggle_statement_explain_at(sql, sql.len()).expect("a statement");
            let mut out = sql.to_owned();
            out.replace_range(edit.range, &edit.replacement);
            out
        };
        let plain = format!("{before}SELECT 'EXPLAIN'");
        let explained = toggled(&plain);
        assert_eq!(
            explained,
            format!("{before}EXPLAIN (ANALYZE, BUFFERS)\nSELECT 'EXPLAIN'")
        );
        assert_eq!(toggled(&explained), plain);
        assert_eq!(toggled(&format!("{before}EXPLAIN SELECT 'EXPLAIN'")), plain);
    }
}

/// The name of a migration comes from a file name. No step prints it as it is.
#[test]
fn a_migration_name_is_escaped_in_every_step() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let directory = tempfile::tempdir().expect("a directory");
    let file = directory.path().join("0001_a\u{202e}b.sql");
    std::fs::write(&file, "SELECT 1;").expect("a migration");
    let step = |action: &str| {
        let (_, stdout, stderr) = ignatius(
            &[],
            &[
                "migrate",
                action,
                &server.uri,
                "--search-path",
                &server.own,
                "--dir",
                directory.path().to_str().expect("a UTF-8 path"),
            ],
        );
        format!("{stdout}{stderr}")
    };
    let mut steps = vec![step("plan"), step("status"), step("apply")];
    std::fs::write(&file, "SELECT 2;").expect("an edited migration");
    steps.push(step("verify"));
    for shown in steps {
        assert!(shown.contains("a\\u{202E}b"), "{shown}");
        assert!(!shown.contains('\u{202e}'), "{shown}");
    }
}
