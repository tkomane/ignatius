//! Scripts that `diff` and `ddl` write must run, and must do what they say.
//!
//! The proof is a round trip on a live server: apply the script, then compare
//! again. Every test makes its own database, because a script names schemas.

#![allow(clippy::print_stderr)]

use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn command(args: &[&str]) -> Output {
    let state = std::env::temp_dir().join(format!("ignatius-schema-{}", std::process::id()));
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command
        .env("IGNATIUS_CONFIG_DIR", &state)
        .env("IGNATIUS_DATA_DIR", state.join("data"));
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
    ] {
        command.env_remove(key);
    }
    command.args(args).output().expect("run ignatius")
}

/// A database that is dropped again when the test ends.
struct Database {
    server: String,
    name: String,
    uri: String,
}

impl Database {
    fn new() -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let Some(server) = std::env::var("IGNATIUS_TEST_PG_URI")
            .ok()
            .filter(|uri| !uri.is_empty())
        else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        };
        let name = format!(
            "ignatius_schema_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        run(&server, &format!("CREATE DATABASE {name}"));
        let (address, query) = server.split_once('?').unwrap_or((&server, ""));
        let (address, _) = address.rsplit_once('/').expect("a URI with a database");
        let uri = format!("{address}/{name}?{query}");
        Some(Self { server, name, uri })
    }

    fn run(&self, sql: &str) -> String {
        run(&self.uri, sql)
    }

    fn diff(&self, from: &str, to: &str, options: &[&str]) -> Output {
        let mut args = vec![
            "diff",
            &self.uri,
            "--source-schema",
            from,
            "--target-schema",
            to,
        ];
        args.extend(options);
        command(&args)
    }

    /// Applies the script from `from` to `to` and expects no difference after it.
    fn converges(&self, from: &str, to: &str, options: &[&str]) -> String {
        let script = self.diff(from, to, options);
        assert_eq!(script.status.code(), Some(0), "{}", stderr(&script));
        let sql = stdout(&script);
        assert!(sql.contains("Total changes:"), "{sql}");
        self.run(&sql);
        let again = stdout(&self.diff(from, to, &["--format", "tree"]));
        assert!(
            again.contains("(0 change(s))"),
            "{from} -> {to} left differences:\n{again}\nafter:\n{sql}"
        );
        sql
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        command(&[
            "query",
            &self.server,
            "-c",
            &format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name),
        ]);
    }
}

fn run(uri: &str, sql: &str) -> String {
    // The space keeps a script that opens with a comment from reading as an option.
    let text = format!(" {sql}");
    let output = command(&["query", uri, "-c", &text, "--format", "csv", "--no-header"]);
    assert_eq!(output.status.code(), Some(0), "{sql}\n{}", stderr(&output));
    stdout(&output).trim_end().to_owned()
}

const OLD: &str = r#"
CREATE TYPE mood AS ENUM ('ok', 'bad');
CREATE TABLE customers (id integer PRIMARY KEY, name varchar(20), "Case" integer, feeling mood);
CREATE TABLE "Customers" (id integer);
CREATE TABLE orders (
    region integer NOT NULL,
    number integer NOT NULL,
    customer integer CONSTRAINT orders_customer REFERENCES customers (id),
    amount numeric(10, 2) CONSTRAINT amount_ok CHECK (amount > 0),
    note varchar(10) DEFAULT 'none',
    doubled numeric GENERATED ALWAYS AS (amount * 2) STORED,
    tripled numeric GENERATED ALWAYS AS (amount * 3) STORED CONSTRAINT tripled_ok CHECK (tripled > 0),
    was_generated integer GENERATED ALWAYS AS (region + 1) STORED,
    CONSTRAINT orders_key PRIMARY KEY (number)
);
CREATE INDEX orders_lookup ON orders (customer);
CREATE INDEX orders_doubled ON orders (doubled);
CREATE INDEX orders_gone ON orders (lower(note)) WHERE amount > 5;
CREATE TABLE lines (
    number integer CONSTRAINT lines_order REFERENCES orders (number),
    legacy_id integer DEFAULT 7,
    code char(3) COLLATE "C"
);
CREATE TABLE left_parent (id integer PRIMARY KEY, child integer);
CREATE TABLE left_child (id integer PRIMARY KEY, parent integer REFERENCES left_parent (id));
ALTER TABLE left_parent ADD FOREIGN KEY (child) REFERENCES left_child (id);
CREATE TABLE counted (id serial PRIMARY KEY, other integer GENERATED BY DEFAULT AS IDENTITY, n integer);
CREATE SEQUENCE ticket START WITH 5;
CREATE SEQUENCE unused;
CREATE TABLE widened (id integer GENERATED ALWAYS AS IDENTITY PRIMARY KEY, v integer DEFAULT 3);
CREATE TABLE widened_ref (id integer REFERENCES widened (id));
"#;

const NEW: &str = r#"
CREATE TYPE mood AS ENUM ('ok', 'bad');
CREATE TABLE customers (id integer, "case" integer, "Case" text, name text NOT NULL, feeling mood DEFAULT 'ok');
ALTER TABLE customers ADD CONSTRAINT customers_id PRIMARY KEY (id);
CREATE TABLE "Orders" (id integer);
CREATE TABLE orders (
    region integer NOT NULL,
    number integer NOT NULL,
    customer integer CONSTRAINT orders_customer REFERENCES customers (id) ON DELETE CASCADE,
    amount numeric(12, 3) CONSTRAINT amount_ok CHECK (amount > 1),
    note text DEFAULT 'none',
    doubled numeric GENERATED ALWAYS AS (amount * 2) STORED,
    tripled numeric GENERATED ALWAYS AS (amount * 3 + 1) STORED CONSTRAINT tripled_ok CHECK (tripled > 0),
    was_generated integer,
    now_generated integer GENERATED ALWAYS AS (region + 2) STORED,
    CONSTRAINT orders_key PRIMARY KEY (region, number)
);
CREATE INDEX orders_lookup ON orders (customer, note DESC) INCLUDE (amount);
CREATE INDEX orders_doubled ON orders (doubled);
CREATE UNIQUE INDEX orders_number ON orders (number);
CREATE UNIQUE INDEX orders_open ON orders (customer) WHERE note = 'open';
CREATE UNIQUE INDEX orders_pair ON orders (region, customer);
CREATE TABLE lines (
    number integer CONSTRAINT lines_order REFERENCES orders (number),
    region integer,
    code char(3),
    EXCLUDE USING btree (code WITH =)
);
ALTER TABLE lines ADD CONSTRAINT lines_pair FOREIGN KEY (region, number) REFERENCES orders (region, number) DEFERRABLE INITIALLY DEFERRED;
CREATE TABLE a_new_child (
    id bigint GENERATED BY DEFAULT AS IDENTITY (START WITH 100 INCREMENT BY 10) PRIMARY KEY,
    parent bigint
);
CREATE TABLE z_new_parent (
    id bigserial PRIMARY KEY,
    self bigint REFERENCES z_new_parent (id),
    a integer NOT NULL,
    b integer,
    total integer GENERATED ALWAYS AS (a + b) STORED,
    UNIQUE (a, b)
);
ALTER TABLE a_new_child ADD CONSTRAINT late FOREIGN KEY (parent) REFERENCES z_new_parent (id);
CREATE TABLE counted (id integer GENERATED ALWAYS AS IDENTITY PRIMARY KEY, other serial, n integer);
CREATE SEQUENCE ticket START WITH 5 INCREMENT BY 2 MAXVALUE 1000 CYCLE OWNED BY counted.n;
CREATE TABLE nothing_in_it ();
CREATE TABLE by_day (day date NOT NULL, v integer) PARTITION BY RANGE (day);
CREATE INDEX by_day_v ON by_day (v);
CREATE TABLE widened (id bigint GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, v text DEFAULT 'x');
CREATE TABLE widened_ref (id bigint REFERENCES widened (id));
"#;

/// Makes `schema` from one of the fixtures.
fn seed(database: &Database, schema: &str, fixture: &str) {
    database.run(&format!(
        "CREATE SCHEMA {schema}; SET search_path TO {schema}; {fixture}"
    ));
}

#[test]
fn a_diff_script_applied_to_the_source_leaves_no_difference() {
    let Some(database) = Database::new() else {
        return;
    };
    for (from, to, options) in [
        ("old_a", "new_a", &[][..]),
        ("new_b", "old_b", &[]),
        ("old_c", "\"New C\"", &["--no-transaction"]),
    ] {
        for schema in [from, to] {
            let old = schema.trim_matches('"').to_lowercase().starts_with("old");
            seed(&database, schema, if old { OLD } else { NEW });
        }
        let to = to.trim_matches('"');
        let sql = database.converges(from, to, options);
        assert!(
            !sql.contains(&format!("\"{to}\"")),
            "only the source changes: {sql}"
        );
    }
}

#[test]
fn a_schema_that_does_not_exist_is_refused_on_either_side() {
    let Some(database) = Database::new() else {
        return;
    };
    let Some(second) = Database::new() else {
        return;
    };
    database.run("CREATE TABLE public.kept (id integer)");
    for (from, to) in [
        ("nope", "nope"),
        ("public", "nope"),
        ("nope", "public"),
        ("Public", "public"),
    ] {
        let refused = database.diff(from, to, &[]);
        assert_eq!(
            refused.status.code(),
            Some(2),
            "{from} -> {to}: {}",
            stdout(&refused)
        );
        assert_eq!(stdout(&refused), "");
        assert!(
            stderr(&refused).contains("does not exist in database"),
            "{}",
            stderr(&refused)
        );
    }
    database.run("CREATE SCHEMA only_here");
    let refused = command(&[
        "diff",
        &database.uri,
        "--target2",
        &second.uri,
        "--source-schema",
        "only_here",
    ]);
    assert_eq!(refused.status.code(), Some(2), "{}", stdout(&refused));
    assert!(
        stderr(&refused).contains(&format!("does not exist in database \"{}\"", second.name)),
        "{}",
        stderr(&refused)
    );
    let refused = command(&["ddl", &database.uri, "--schema", "nope"]);
    assert_eq!(refused.status.code(), Some(2), "{}", stdout(&refused));
}

#[test]
fn a_type_of_the_other_schema_is_the_same_type_in_both() {
    let Some(database) = Database::new() else {
        return;
    };
    database.run(
        "CREATE TYPE public.mood AS ENUM ('ok');
         CREATE SCHEMA staging;
         CREATE TABLE staging.notes (feeling public.mood DEFAULT 'ok');",
    );
    database.converges("public", "staging", &[]);
    database.run("INSERT INTO public.notes DEFAULT VALUES");
}

/// `DROP ... CASCADE` would take the view with it, which no output mentioned.
#[test]
fn a_script_stops_at_an_object_that_the_diff_did_not_compare() {
    let Some(database) = Database::new() else {
        return;
    };
    database.run(
        "CREATE SCHEMA empty;
         CREATE TABLE public.notes (id integer);
         CREATE VIEW public.reader AS SELECT id FROM public.notes;",
    );
    let sql = format!(" {}", stdout(&database.diff("public", "empty", &[])));
    let stopped = command(&["query", &database.uri, "-c", &sql]);
    assert_eq!(stopped.status.code(), Some(7), "{}", stdout(&stopped));
    assert_eq!(database.run("SELECT count(*) FROM public.reader"), "0");
}

/// What the schema below needs from elsewhere in its database.
const AROUND_SHOP: &str = r#"
CREATE EXTENSION citext WITH SCHEMA public;
CREATE SCHEMA other;
CREATE TABLE other.ref (id int PRIMARY KEY);
CREATE FUNCTION other.trg() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$;
CREATE FOREIGN DATA WRAPPER fdw;
CREATE SERVER srv FOREIGN DATA WRAPPER fdw;
"#;

const SHOP: &str = r#"
CREATE SCHEMA "Shop";
SET search_path TO "Shop", public;
CREATE EXTENSION hstore WITH SCHEMA "Shop";
CREATE TYPE mood AS ENUM ('it''s ok', 'bad');
CREATE DOMAIN positive AS numeric(8,2) DEFAULT 1 NOT NULL CONSTRAINT pos CHECK (VALUE > 0);
CREATE TYPE pair AS (a int, "B" text COLLATE "C", m mood);
CREATE FUNCTION a_default() RETURNS int LANGUAGE sql IMMUTABLE AS 'SELECT 7';
CREATE TABLE z_parent (id int PRIMARY KEY, self int REFERENCES z_parent(id), k int UNIQUE DEFERRABLE);
CREATE UNIQUE INDEX z_k ON z_parent (k, id);
CREATE TABLE a_child (id int GENERATED ALWAYS AS IDENTITY (START WITH 10 INCREMENT BY 5) PRIMARY KEY, parent int REFERENCES z_parent (id) ON DELETE CASCADE,
  k int, fk2 int, FOREIGN KEY (k, fk2) REFERENCES z_parent(k,id) NOT VALID, o int REFERENCES other.ref(id),
  code citext, m mood DEFAULT 'bad', p positive, tags hstore, n int DEFAULT a_default(), dbl int GENERATED ALWAYS AS (n * 2) STORED,
  c text COLLATE "C", "Odd ""name" int, s serial, CHECK (n > 0 OR k IS NULL)) WITH (fillfactor=70, autovacuum_enabled=false);
CREATE INDEX child_expr ON a_child (lower(c)) WHERE n > 1;
CREATE TABLE nothing ();
CREATE UNLOGGED TABLE fast (id int);
CREATE TABLE base (id int, v int DEFAULT 1, CONSTRAINT vv CHECK (v < 100));
CREATE TABLE derived (extra text) INHERITS (base);
CREATE INDEX derived_id ON derived(id);
CREATE TABLE ev (day date NOT NULL, v int, id int, PRIMARY KEY (day, id, v)) PARTITION BY RANGE (day);
CREATE INDEX ev_v ON ev(v);
CREATE TABLE a_ev_1 PARTITION OF ev FOR VALUES FROM ('2026-01-01') TO ('2027-01-01') PARTITION BY LIST (v);
CREATE TABLE a_ev_1_x PARTITION OF a_ev_1 FOR VALUES IN (1,2);
CREATE INDEX only_here ON a_ev_1_x (id);
CREATE TABLE ev_rest PARTITION OF ev DEFAULT;
CREATE FUNCTION touch() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$;
CREATE TRIGGER t1 BEFORE UPDATE ON a_child FOR EACH ROW EXECUTE FUNCTION touch();
CREATE TRIGGER t2 BEFORE UPDATE ON a_child FOR EACH ROW WHEN (OLD.n > 1) EXECUTE FUNCTION other.trg();
CREATE TRIGGER t3 AFTER INSERT ON ev FOR EACH ROW EXECUTE FUNCTION touch();
CREATE CONSTRAINT TRIGGER ct AFTER INSERT ON fast DEFERRABLE FOR EACH ROW EXECUTE FUNCTION touch();
ALTER TABLE a_child DISABLE TRIGGER t2;
CREATE VIEW b_view WITH (security_barrier) AS SELECT id, n FROM a_child WHERE n > 0 WITH LOCAL CHECK OPTION;
CREATE VIEW a_view AS SELECT * FROM b_view;
CREATE MATERIALIZED VIEW mv AS SELECT * FROM a_view;
CREATE UNIQUE INDEX mv_id ON mv(id);
CREATE FUNCTION all_children() RETURNS SETOF a_view LANGUAGE sql AS 'SELECT * FROM "Shop".a_view';
CREATE FUNCTION atomic_f(x a_child) RETURNS bigint LANGUAGE sql RETURN (SELECT count(*) FROM mv);
CREATE VIEW c_view AS SELECT * FROM all_children();
CREATE PROCEDURE proc(INOUT i int) LANGUAGE sql AS 'SELECT 1';
CREATE AGGREGATE agg(int) (SFUNC = int4pl, STYPE = int);
CREATE TYPE rng AS RANGE (subtype = int);
CREATE RULE no_del AS ON DELETE TO fast DO INSTEAD NOTHING;
CREATE STATISTICS st ON n, k FROM a_child;
ALTER TABLE a_child ENABLE ROW LEVEL SECURITY;
ALTER TABLE a_child FORCE ROW LEVEL SECURITY;
CREATE POLICY pol ON a_child AS RESTRICTIVE FOR UPDATE TO pg_monitor, pg_read_all_stats USING (n > 1) WITH CHECK (EXISTS (SELECT 1 FROM z_parent));
CREATE FOREIGN TABLE remote (id int, v text) SERVER srv OPTIONS (table_name 'it''s');
COMMENT ON TABLE a_child IS E'it''s\nmine \\ x';
COMMENT ON COLUMN a_child."Odd ""name" IS 'odd';
COMMENT ON FUNCTION a_default() IS 'f';
COMMENT ON CONSTRAINT pos ON DOMAIN positive IS 'dc';
COMMENT ON INDEX child_expr IS 'i';
COMMENT ON TRIGGER t1 ON a_child IS 't';
COMMENT ON POLICY pol ON a_child IS 'p';
COMMENT ON VIEW a_view IS 'v';
COMMENT ON DOMAIN positive IS 'dom';
COMMENT ON TYPE pair IS 'pp';
COMMENT ON COLUMN pair.a IS 'pa';
COMMENT ON CONSTRAINT vv ON base IS 'c';
COMMENT ON STATISTICS st IS 's';
COMMENT ON RULE no_del ON fast IS 'r';
COMMENT ON MATERIALIZED VIEW mv IS 'm';
COMMENT ON SEQUENCE a_child_s_seq IS 'q';
COMMENT ON PROCEDURE proc IS 'x';
COMMENT ON FOREIGN TABLE remote IS 'ft';
ALTER TABLE fast REPLICA IDENTITY FULL;
ALTER TABLE a_child ALTER COLUMN c SET STORAGE EXTERNAL;
"#;

#[test]
fn a_ddl_script_makes_the_schema_again_and_names_what_it_leaves_out() {
    let (Some(original), Some(copy)) = (Database::new(), Database::new()) else {
        return;
    };
    original.run(AROUND_SHOP);
    original.run(SHOP);
    copy.run(AROUND_SHOP);
    let ddl = |database: &Database| command(&["ddl", &database.uri, "--schema", "Shop"]);

    let written = ddl(&original);
    assert_eq!(written.status.code(), Some(0), "{}", stderr(&written));
    let sql = stdout(&written);
    copy.run(&sql);
    let left_out = [
        "Not written: column storage, compression, statistics or foreign options of table \"Shop\".a_child.",
        "Not written: function \"Shop\".agg(integer).",
        "Not written: replica identity of table \"Shop\".fast.",
        "Not written: type \"Shop\".rng.",
    ];
    for note in left_out {
        assert!(sql.contains(&format!("-- {note}\n")), "{note}: {sql}");
        assert!(
            stderr(&written).contains(note),
            "{note}: {}",
            stderr(&written)
        );
    }
    for need in [
        "extension citext",
        "function other.trg()",
        "table other.ref",
        "server srv",
    ] {
        let note = format!("Needed and not created here: {need}.");
        assert!(sql.contains(&note), "{note}: {sql}");
    }

    // The same script comes out of the copy, but for what it said it left out.
    let again = stdout(&ddl(&copy));
    let expected: Vec<&str> = sql
        .lines()
        .filter(|line| !line.starts_with("-- Not written:"))
        .collect();
    assert_eq!(again.lines().collect::<Vec<_>>(), expected);
    let diff = command(&[
        "diff",
        &original.uri,
        "--target2",
        &copy.uri,
        "--source-schema",
        "Shop",
        "--format",
        "tree",
    ]);
    assert!(stdout(&diff).contains("(0 change(s))"), "{}", stdout(&diff));

    // With --drop it also replaces what is there.
    let replacing = command(&["ddl", &original.uri, "--schema", "Shop", "--drop"]);
    copy.run(&stdout(&replacing));
}

/// An index made with `ON ONLY` lacks a partition until each has one attached. The script
/// makes the same state again, two levels deep.
#[test]
fn an_index_of_the_parent_only_is_written_as_one() {
    let Some(database) = Database::new() else {
        return;
    };
    database.run(
        "CREATE SCHEMA s; SET search_path = s;
         CREATE TABLE p (id int, v int) PARTITION BY RANGE (id);
         CREATE TABLE p1 PARTITION OF p FOR VALUES FROM (0) TO (10);
         CREATE TABLE p2 PARTITION OF p FOR VALUES FROM (10) TO (20) PARTITION BY RANGE (id);
         CREATE TABLE p2a PARTITION OF p2 DEFAULT;
         CREATE INDEX whole ON p (id);
         CREATE INDEX lone ON ONLY p (v);
         CREATE INDEX half ON ONLY p (v, id);
         CREATE INDEX half_p2 ON p2 (v, id);
         ALTER INDEX half ATTACH PARTITION half_p2;
         CREATE INDEX every ON ONLY p (id, v);
         CREATE INDEX p1_id_v_idx ON p1 (id, v);
         CREATE INDEX p2_id_v_idx ON p2 (id, v);
         ALTER INDEX every ATTACH PARTITION p1_id_v_idx;
         ALTER INDEX every ATTACH PARTITION p2_id_v_idx;",
    );
    let indexes = || {
        database.run(
            "SELECT i.indexrelid::regclass, i.indisvalid, h.inhparent::regclass,
                    pg_get_indexdef(i.indexrelid)
             FROM pg_index i LEFT JOIN pg_inherits h ON h.inhrelid = i.indexrelid
             WHERE i.indrelid IN (SELECT oid FROM pg_class
                                  WHERE relnamespace = 's'::regnamespace)
             ORDER BY i.indexrelid::regclass::text",
        )
    };
    let before = indexes();
    assert!(before.contains("ON ONLY"), "{before}");
    let script = command(&["ddl", &database.uri, "--schema", "s"]);
    let sql = stdout(&script);
    assert_eq!(script.status.code(), Some(0), "{}", stderr(&script));
    for line in [
        "CREATE INDEX whole ON s.p ",
        "CREATE INDEX every ON s.p ",
        "CREATE INDEX lone ON ONLY s.p ",
        "CREATE INDEX half ON ONLY s.p ",
        "ALTER INDEX s.half ATTACH PARTITION s.half_p2;",
    ] {
        assert!(sql.contains(line), "{line}: {sql}");
    }
    database.run("DROP SCHEMA s CASCADE");
    database.run(&sql);
    assert_eq!(indexes(), before, "{sql}");
}
