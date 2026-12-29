//! QA contract for the answers, scripts and connections that a review of the whole
//! code found wrong before 0.1.0: the order of numbers, the scripts of the security
//! audit, the exported history, connection settings, and what a paste or a key does.
//!
//! What PostgreSQL decides is asked of a server. Set `IGNATIUS_TEST_PG_URI` for
//! those tests. Without it they skip.

#![allow(clippy::print_stderr)]

use ignatius::analytics::profile_result_set;
use ignatius::app::grid::ResultGridState;
use ignatius::app::message::Effect;
use ignatius::app::model::PasswordPrompt;
use ignatius::app::tree::{Node, NodeKind};
use ignatius::app::{Action, Message, Model, update};
use ignatius::audit::SecurityAuditSnapshot;
use ignatius::config::Config;
use ignatius::connection::target::NO_CONNECT_LIMIT;
use ignatius::connection::{ConnectionArgs, EnvSnapshot, Environment, resolve, service};
use ignatius::history::{Entry, HistoryExportFormat, Outcome, format_history_export};
use ignatius::ops::{NotificationQueue, PubSubNotification, TakenNotifications};
use ignatius::postgres::metadata::{ObjectKind, ObjectSummary};
use ignatius::postgres::session::{self, Session, SessionInfo};
use ignatius::postgres::tls::TlsState;
use ignatius::query::ResultSet;
use ignatius::query::copy_sql::build_column_between_clause;
use ignatius::query::result::{ExecutionStatus, JobId};
use ignatius::query::value::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

struct Server {
    runtime: tokio::runtime::Runtime,
    session: Session,
}

impl Server {
    fn or_skip() -> Option<Self> {
        let uri = std::env::var("IGNATIUS_TEST_PG_URI").unwrap_or_default();
        if uri.is_empty() {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        }
        Some(Self::connect(&uri))
    }

    fn connect(uri: &str) -> Self {
        let target = resolve(
            Some(uri),
            &ConnectionArgs::default(),
            &EnvSnapshot::from_process(),
            &Config::default().connection,
        )
        .expect("the target resolves");
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let session = runtime
            .block_on(session::connect(&target, Duration::from_secs(30)))
            .expect("connect");
        Self { runtime, session }
    }

    /// The results of a script that has to succeed.
    fn sets(&self, sql: &str) -> Vec<ResultSet> {
        let done = self
            .runtime
            .block_on(self.session.execute(sql, 10_000, JobId(1)));
        assert_eq!(
            done.status,
            ExecutionStatus::Succeeded,
            "{sql}\n{:?}",
            done.error
        );
        done.statements
            .into_iter()
            .filter_map(|statement| statement.result_set)
            .collect()
    }

    fn text(&self, sql: &str) -> String {
        let sets = self.sets(sql);
        let rows: Vec<String> = sets[0]
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| cell.raw().unwrap_or("[null]"))
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect();
        rows.join("\n")
    }

    fn audit(&self, schema: &str) -> SecurityAuditSnapshot {
        self.runtime
            .block_on(self.session.security_audit(Some(schema)))
            .expect("an audit")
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

/// The rows of `set` as the grid shows them after `s` was pressed `presses` times.
fn sorted(set: &ResultSet, presses: usize) -> Vec<Vec<Cell>> {
    let mut grid = ResultGridState::new();
    for _ in 0..presses {
        grid.toggle_sort(0);
    }
    grid.sort_rows(&(0..set.rows.len()).collect::<Vec<_>>(), set)
        .into_iter()
        .map(|row| set.rows[row].clone())
        .collect()
}

// 1. The order of numbers.

/// Every kind of number that the server can write, among others that differ only in
/// the last digit, in size or in sign. The sort, the smallest and largest value and
/// the drafted `BETWEEN` agree with the server.
#[test]
fn numbers_have_the_order_smallest_largest_and_range_that_the_server_gives() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let common = "NaN,0,-0.0,0.5,0.50,-0.5,2,2.00,10,9,-10,-9,1e-300,-1e-300,1e300,-1e300,\
                  9007199254740993,9007199254740992,-9007199254740993,0.1,0.09,0.0999999";
    for (kind, values) in [
        (
            "float8",
            format!("Infinity,{common},-Infinity,5e-324,1e308"),
        ),
        (
            "float4",
            "3.4e38,1e-45,NaN,0,-0.5,Infinity,16777216,0.1,-Infinity".to_owned(),
        ),
        (
            "numeric",
            format!(
                "{common},1e-1000,1e1000,-1e1000,123456789012345678901234567890.1,123456789012345678901234567890.2"
            ),
        ),
        (
            "int8",
            "9223372036854775807,9223372036854775806,-9223372036854775808,0,7".to_owned(),
        ),
        ("numeric", "NaN".to_owned()),
    ] {
        let from = format!("FROM unnest('{{{values},NULL}}'::{kind}[]) WITH ORDINALITY AS t(v, n)");
        let sets = server.sets(&format!(
            "SELECT v, n {from} ORDER BY n; \
             SELECT v, n {from} ORDER BY v ASC NULLS LAST, n; \
             SELECT v, n {from} ORDER BY v DESC NULLS LAST, n; \
             SELECT min(v), max(v) {from}"
        ));
        assert_eq!(sorted(&sets[0], 1), *sets[1].rows, "{kind} ascending");
        assert_eq!(sorted(&sets[0], 2), *sets[2].rows, "{kind} descending");

        let same = |shown: Option<&str>, asked: &Cell| {
            let (shown, asked) = (shown.expect("a value"), asked.raw().expect("a value"));
            server.text(&format!("SELECT '{shown}'::{kind} = '{asked}'::{kind}")) == "t"
        };
        let profile = &profile_result_set(&sets[0]).columns[0];
        let asked = &sets[3].rows[0];
        assert!(
            same(profile.min_value.as_deref(), &asked[0]),
            "{kind} {profile:?}"
        );
        assert!(
            same(profile.max_value.as_deref(), &asked[1]),
            "{kind} {profile:?}"
        );

        let cells: Vec<&Cell> = sets[0].rows.iter().map(|row| &row[0]).collect();
        let (range, _, _) = build_column_between_clause("v", &cells, 100).expect("a range");
        assert_eq!(
            server.text(&format!("SELECT count(*) {from} {range}")),
            server.text(&format!("SELECT count(v) {from}")),
            "{range} leaves out a value that it was made from"
        );
    }
}

/// Text of every kind in one column: whatever order the rows arrive in, the sort
/// gives the same one, and nothing is lost.
#[test]
fn a_column_of_any_text_has_one_order() {
    let values = [
        "",
        " ",
        "0",
        "00",
        "-0",
        "0.5",
        "50%",
        "9%",
        "10%",
        "$10.00",
        "$2.00",
        "-$5.00",
        "1 day",
        "-1 days",
        "00:00:01",
        "2024-01-01",
        "infinity",
        "Infinity",
        "NaN",
        "nan",
        "1e5",
        "1e",
        "e5",
        "1e99999999999999999999",
        "+3",
        "--3",
        "1.2.3",
        ".",
        "0x1F",
        "Ä",
        "a",
        "A",
        "b",
        "9223372036854775808",
        "1e9223372036854775807",
        "1e-9223372036854775807",
    ];
    for kind in ["text", "numeric", "interval", "money"] {
        let order = |first: usize, step: usize| {
            let mut set = ResultSet::with_column_types(
                vec!["v".into()],
                vec![Some(kind.to_owned())],
                values.len(),
            );
            for index in 0..values.len() {
                let value = values[(first + index * step) % values.len()];
                set.push(vec![Cell::Text(value.into())]);
            }
            let mut shown: Vec<String> = sorted(&set, 1)
                .iter()
                .map(|row| row[0].raw().expect("text").to_owned())
                .collect();
            // Two spellings of one number keep the order in which they arrived.
            for zero in shown
                .iter_mut()
                .filter(|v| matches!(v.as_str(), "00" | "-0"))
            {
                *zero = "0".into();
            }
            shown
        };
        let first = order(0, 1);
        assert_eq!(first[0], "", "{kind}");
        for start in 0..values.len() {
            // 5 and 35 share no factor with the 36 values.
            for step in [1, 5, 35] {
                assert_eq!(order(start, step), first, "{kind} from {start} by {step}");
            }
        }
    }
}

// 2. The scripts of the security audit.

/// Policies of every command and kind, with names that need quotes. The script runs
/// on the table that it was read from, changes nothing there, and undoes a change of
/// roles or conditions.
#[test]
fn the_policy_script_runs_for_every_kind_of_policy_and_brings_back_what_it_shows() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let schema = unique("Policies \"a\"");
    let quoted = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
    let table = format!("{}.{}", quoted(&schema), quoted("t; --\n$$"));
    let role = quoted(&unique("Reader, x"));
    let mut create = format!(
        "CREATE ROLE {role}; CREATE SCHEMA {}; CREATE TABLE {table} (\"A b\" int, note text);",
        quoted(&schema)
    );
    let mut change = String::new();
    for (index, (command, using, check)) in [
        ("ALL", true, true),
        ("ALL", true, false),
        ("SELECT", true, false),
        ("INSERT", false, true),
        ("UPDATE", true, true),
        ("UPDATE", true, false),
        ("DELETE", true, false),
    ]
    .into_iter()
    .enumerate()
    {
        for mode in ["PERMISSIVE", "RESTRICTIVE"] {
            for to in ["PUBLIC", &role, "CURRENT_USER"] {
                let name = quoted(&format!("{index} {mode} {to}\n*/ ' \" ; é"));
                let condition = "(\"A b\" > 0 AND note <> 'it''s; \\ -- $$')";
                create +=
                    &format!("CREATE POLICY {name} ON {table} AS {mode} FOR {command} TO {to}");
                let mut changed = String::new();
                if using {
                    create += &format!(" USING {condition}");
                    changed += " USING (false)";
                }
                if check {
                    create += &format!(" WITH CHECK {condition}");
                    changed += " WITH CHECK (false)";
                }
                create.push(';');
                let other = if to == "PUBLIC" { &role } else { "PUBLIC" };
                change += &format!("ALTER POLICY {name} ON {table} TO {other}{changed};");
            }
        }
    }
    server.sets(&create);
    let policies = || {
        server.text(&format!(
            "SELECT polname, polcmd, polpermissive, polroles::regrole[], \
                 pg_get_expr(polqual, polrelid), pg_get_expr(polwithcheck, polrelid) \
             FROM pg_policy WHERE polrelid = '{}'::regclass ORDER BY polname",
            table.replace('\'', "''")
        ))
    };
    let before = policies();
    let script =
        SecurityAuditSnapshot::reviewed_rls_remediation_sql(&server.audit(&schema).tables[0]);
    server.sets(&script);
    let unchanged = policies();
    server.sets(&change);
    let changed = policies();
    server.sets(&script);
    let restored = policies();
    server.sets(&format!(
        "DROP SCHEMA {} CASCADE; DROP ROLE {role}",
        quoted(&schema)
    ));

    assert_eq!(script.matches("ALTER POLICY").count(), 42, "{script}");
    assert_eq!(unchanged, before);
    assert_ne!(changed, before);
    assert_eq!(restored, before, "{script}");
}

/// The script gives back exactly what was there: the grant option for the privileges
/// that had it and for no other, to everyone where everyone had it, and it leaves the
/// grants on single columns alone.
#[test]
fn the_grant_scripts_give_back_the_same_grants_and_no_more() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let schema = unique("grants");
    let some = format!("\"{schema} Some\"");
    let all = format!("\"{schema} all; --\"");
    server.sets(&format!(
        "CREATE ROLE {some}; CREATE ROLE {all}; CREATE SCHEMA {schema}; \
         CREATE TABLE {schema}.\"T x\" (a int, b int); \
         GRANT SELECT, INSERT, TRUNCATE ON {schema}.\"T x\" TO {some}; \
         GRANT UPDATE, DELETE ON {schema}.\"T x\" TO {some} WITH GRANT OPTION; \
         GRANT REFERENCES, TRIGGER ON {schema}.\"T x\" TO {all} WITH GRANT OPTION; \
         GRANT SELECT (b) ON {schema}.\"T x\" TO {all} WITH GRANT OPTION; \
         GRANT SELECT ON {schema}.\"T x\" TO PUBLIC"
    ));
    let grants = || {
        server.text(&format!(
            "SELECT 'table', g.grantee::regrole, g.privilege_type, g.is_grantable \
             FROM pg_class c, aclexplode(c.relacl) g \
             WHERE c.oid = '{schema}.\"T x\"'::regclass AND g.grantee <> c.relowner \
             UNION ALL \
             SELECT a.attname, g.grantee::regrole, g.privilege_type, g.is_grantable \
             FROM pg_attribute a, aclexplode(a.attacl) g \
             WHERE a.attrelid = '{schema}.\"T x\"'::regclass ORDER BY 1, 2, 3"
        ))
    };
    let before = grants();
    let audit = server.audit(&schema);
    let owner = &audit.tables[0].owner;
    let scripts: String = audit
        .grants
        .iter()
        .filter(|grant| grant.grantee != *owner)
        .map(SecurityAuditSnapshot::reviewed_grant_sql)
        .collect();
    server.sets(&scripts);
    let unchanged = grants();
    // A column grant would go with those of the table, so it is made again.
    server.sets(&format!(
        "REVOKE ALL ON {schema}.\"T x\" FROM PUBLIC, {some}, {all}; \
         GRANT SELECT (b) ON {schema}.\"T x\" TO {all} WITH GRANT OPTION"
    ));
    let revoked = grants();
    server.sets(&scripts);
    let restored = grants();
    server.sets(&format!(
        "DROP SCHEMA {schema} CASCADE; DROP ROLE {some}; DROP ROLE {all}"
    ));

    assert_eq!(before.lines().count(), 9, "{before}");
    assert_eq!(unchanged, before, "{scripts}");
    assert_ne!(revoked, before);
    assert_eq!(restored, before, "{scripts}");
}

// 3. The exported history.

/// Whatever was sent before, the statement after it in the file is still one of its
/// own. `psql` reads three things on where the server would not: an open parenthesis,
/// a backslash command, and the rows of `COPY ... FROM STDIN`.
#[test]
fn no_entry_of_an_exported_history_takes_in_the_next() {
    let export = |sql: &str| {
        let entries = [sql, "SELECT 'next'"]
            .map(|sql| Entry::now("t", "d", "local", sql, Outcome::Failed, Duration::ZERO));
        let script = format_history_export(&entries, HistoryExportFormat::Sql).expect("an export");
        String::from_utf8(script).expect("text")
    };
    let runs = |script: &str| -> String {
        script
            .lines()
            .filter(|line| !line.starts_with("--") && !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    };
    for open in [
        "SELECT 'open",
        "SELECT \"open",
        "SELECT $x$ open; $y$",
        "SELECT /* a /* b */ 1",
        "SELECT 1; /* open",
        "SELECT (1",
        "SELECT count(*) FROM (SELECT 1;",
        "CREATE FUNCTION f(",
        "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1; SELECT 2;",
        "\\q",
        "\\! echo no",
        "SELECT 1 \\gexec",
        "SELECT 1\n\\q",
        "SELECT 1 \\; SELECT 2",
        "COPY t FROM STDIN",
        "copy public.\"T\" (a, b) from /* here */ stdin with (format csv);",
        "CREATE TEMP TABLE t(a text); COPY t FROM STDIN; SELECT 3",
        "/* first */ COPY t FROM STDIN; -- done",
    ] {
        let script = export(open);
        assert_eq!(runs(&script), "SELECT 'next';", "{script}");
        // Nothing is lost: the entry is there as it was sent.
        for line in open.lines() {
            assert!(script.contains(&format!("-- {line}")), "{script}");
        }
    }
    for whole in [
        "SELECT (1), ')', '(', \"(\" -- (",
        "SELECT '\\', E'\\'', $$\\q$$ /* \\q */",
        "COPY (SELECT 'from stdin') TO STDOUT",
        "COPY t TO STDOUT",
        "SELECT stdin FROM stdin",
        "SELECT 1) FROM t",
        "CREATE RULE r AS ON INSERT TO t DO ALSO (SELECT 1; SELECT 2)",
        "CREATE FUNCTION f() RETURNS int BEGIN ATOMIC SELECT 1; SELECT 2; END",
    ] {
        let script = export(whole);
        assert!(
            runs(&script).starts_with(&format!("{whole}\n;\n"))
                || runs(&script).starts_with(&format!("{whole};\n")),
            "{script}"
        );
        assert!(runs(&script).ends_with("\nSELECT 'next';"), "{script}");
    }
}

// 4. Connecting.

/// The values that `psql` 18.7 takes and refuses, asked of it, from every place that
/// can hold one.
#[test]
fn connect_timeout_takes_what_psql_takes() {
    let folder = tempfile::tempdir().expect("a folder");
    let services = folder.path().join("services.conf");
    let limits = |value: &str| {
        std::fs::write(
            &services,
            format!("[s]\nhost=localhost\nconnect_timeout={value}\n"),
        )
        .expect("a service file");
        let path = services.to_str().expect("a path");
        [
            (format!("host=localhost connect_timeout='{value}'"), vec![]),
            (
                format!(
                    "postgres://localhost/?connect_timeout={}",
                    value.replace(' ', "%20")
                ),
                vec![],
            ),
            (
                "host=localhost".to_owned(),
                vec![("PGCONNECT_TIMEOUT", value)],
            ),
            ("service=s".to_owned(), vec![("PGSERVICEFILE", path)]),
        ]
        .map(|(target, variables)| {
            resolve(
                Some(&target),
                &ConnectionArgs::default(),
                &EnvSnapshot::from_pairs(&variables),
                &Config::default().connection,
            )
            .map(|target| target.connect_timeout)
            .map_err(|error| error.headline)
        })
    };
    for value in ["0", "-1", "-2147483648", " 0"] {
        for limit in limits(value) {
            assert_eq!(limit, Ok(NO_CONNECT_LIMIT), "{value:?}");
        }
    }
    for (value, seconds) in [
        ("1", 1),
        (" 5", 5),
        ("5 ", 5),
        ("2147483647", 2_147_483_647),
    ] {
        for limit in limits(value) {
            assert_eq!(limit, Ok(Duration::from_secs(seconds)), "{value:?}");
        }
    }
    for value in ["x", "10s", "1.5", "0x10", "2147483648", "1 2"] {
        for refused in limits(value) {
            let headline = refused.expect_err(value);
            assert!(
                headline.starts_with("invalid connect_timeout"),
                "{headline}"
            );
        }
    }
    // A setting that another one overrides is not read, as in libpq.
    assert!(
        resolve(
            Some("host=localhost connect_timeout=3"),
            &ConnectionArgs::default(),
            &EnvSnapshot::from_pairs(&[("PGCONNECT_TIMEOUT", "x")]),
            &Config::default().connection,
        )
        .is_ok()
    );
}

/// "No limit" is the longest time there is, so nothing may add it to a clock.
#[test]
fn a_connection_without_a_time_limit_connects_and_works() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    drop(server);
    let uri = std::env::var("IGNATIUS_TEST_PG_URI").expect("set");
    for value in ["0", "-1"] {
        let mark = if uri.contains('?') { '&' } else { '?' };
        let server = Server::connect(&format!("{uri}{mark}connect_timeout={value}"));
        assert_eq!(server.text("SELECT 1"), "1");
        server.audit("public");
    }
}

/// An empty first section, an empty first value and a heading of another service in
/// between: the first one counts, as `psql` reads them.
#[test]
fn the_first_service_and_the_first_parameter_count_even_when_empty() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("services.conf");
    std::fs::write(
        &path,
        "# [a]\n[empty]\n[a]\r\n  dbname=one  \r\nport=\nport=2\n# port=3\n[b]\nport=4\n\
         [a]\nport=5\nuser=late\n[empty]\nport=6\n[A]\nport=7\n",
    )
    .expect("a service file");
    let read = |name: &str| {
        service::resolve(name, Some(&path))
            .expect("the service")
            .into_iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(read("a"), ["dbname=one", "port="]);
    assert_eq!(read("b"), ["port=4"]);
    assert!(read("empty").is_empty());
    assert_eq!(read("A"), ["port=7"]);
}

// 5. The workbench.

fn connected() -> Model {
    let mut model = Model::new(1_000);
    model.size = (120, 40);
    update(
        &mut model,
        Message::Connected(Box::new(SessionInfo {
            target: "app@localhost:5432/orders".into(),
            database: "orders".into(),
            user: "app".into(),
            server_version: "18.7".into(),
            backend_pid: "42".into(),
            search_path: "public".into(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Local,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        })),
    );
    model
}

/// Only the line break after a password is dropped. Spaces and tabs at its ends, and
/// a line break inside it, may be part of it.
#[test]
fn a_pasted_password_loses_its_last_line_break_and_nothing_else() {
    for (pasted, sent) in [
        ("synthetic", "synthetic"),
        ("synthetic\n", "synthetic"),
        ("synthetic\r\n", "synthetic"),
        ("synthetic\r", "synthetic"),
        ("  two spaces  ", "  two spaces  "),
        ("  two spaces  \r\n", "  two spaces  "),
        ("tab\t\n", "tab\t"),
        ("no-break\u{a0}\n", "no-break\u{a0}"),
        ("\n", ""),
    ] {
        let mut model = connected();
        model.password_prompt = Some(PasswordPrompt::new("target", "reason"));
        let effects = update(&mut model, Message::Pasted(pasted.into()));
        assert!(effects.is_empty(), "a paste never sends: {effects:?}");
        let prompt = model.password_prompt.as_mut().expect("the prompt");
        assert_eq!(prompt.take(), sent, "{pasted:?}");
    }
}

/// Every kind of object. The browser opens what is selected if it holds rows, and
/// says what to select if not.
#[test]
fn the_data_browser_never_opens_a_table_that_was_not_selected() {
    for (kind, opens) in [
        (ObjectKind::Table, true),
        (ObjectKind::PartitionedTable, true),
        (ObjectKind::View, true),
        (ObjectKind::MaterializedView, true),
        (ObjectKind::ForeignTable, true),
        (ObjectKind::Sequence, false),
        (ObjectKind::Function, false),
    ] {
        let mut model = connected();
        model.tree.roots = vec![Node::new(NodeKind::Object(ObjectSummary {
            kind,
            schema: "Sales".into(),
            name: "x\"y".into(),
            readable: true,
            detail: None,
        }))];
        let effects = update(&mut model, Message::Action(Action::DataBrowser));
        if opens {
            let [Effect::LoadBrowsePage { browse, .. }] = &effects[..] else {
                panic!("{kind:?}: {effects:?}");
            };
            assert_eq!((&*browse.schema, &*browse.table), ("Sales", "x\"y"));
        } else {
            assert!(effects.is_empty(), "{kind:?}: {effects:?}");
            assert!(model.data_browser.is_none());
            assert_eq!(
                model.buffer_notice.as_deref(),
                Some("Select a table or view in the tree first.")
            );
        }
    }
}

/// Reading keeps, and forgetting drops what was shown and nothing that came later,
/// also when older ones were dropped in between.
#[test]
fn forgetting_shown_notifications_keeps_the_ones_that_nobody_saw() {
    let mut queue = NotificationQueue::new(3);
    let mut sent = 0;
    let mut send = |queue: &mut NotificationQueue, count: usize| {
        for _ in 0..count {
            sent += 1;
            queue.push(PubSubNotification {
                timestamp: "2026-12-28 01:00:00 UTC".into(),
                channel: "events".into(),
                sender_pid: 7,
                payload: sent.to_string(),
            });
        }
    };
    let payloads = |queue: &NotificationQueue| {
        let held = queue.waiting();
        let kept: Vec<String> = held.events.into_iter().map(|event| event.payload).collect();
        (kept.join(","), held.dropped)
    };
    send(&mut queue, 2);
    let shown = queue.waiting();
    assert_eq!(queue.waiting(), shown, "reading twice shows the same");
    send(&mut queue, 1);
    queue.forget(shown.received());
    assert_eq!(payloads(&queue), ("3".into(), 0));
    // The screen is empty after `c`, so a second one asks to forget nothing.
    queue.forget(TakenNotifications::default().received());
    assert_eq!(
        payloads(&queue),
        ("3".into(), 0),
        "once more changes nothing"
    );

    let shown = queue.waiting();
    send(&mut queue, 5);
    assert_eq!(payloads(&queue), ("6,7,8".into(), 3));
    // 3 was shown. 4 and 5 were dropped unseen, and that stays said.
    queue.forget(shown.received());
    assert_eq!(payloads(&queue), ("6,7,8".into(), 2));
    queue.forget(queue.waiting().received());
    assert_eq!(payloads(&queue), (String::new(), 0));
    send(&mut queue, 1);
    assert_eq!(payloads(&queue), ("9".into(), 0));
}
