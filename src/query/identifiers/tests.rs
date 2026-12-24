use super::*;

#[test]
fn every_identifier_is_quoted_and_embedded_quotes_are_doubled() {
    assert_eq!(quote_identifier("orders"), "\"orders\"");
    assert_eq!(quote_identifier("select"), "\"select\"");
    assert_eq!(quote_identifier("Mixed Case"), "\"Mixed Case\"");
    assert_eq!(quote_identifier("we\"ird"), "\"we\"\"ird\"");
    assert_eq!(
        quote_identifier("x\"; DROP TABLE orders; --"),
        "\"x\"\"; DROP TABLE orders; --\""
    );
}

/// A stored value that closes a plain literal early when
/// `standard_conforming_strings` is off.
const HOSTILE: &str = r"x\'; DELETE FROM t; --";
/// The one literal that reads as `HOSTILE` under either setting.
const PORTABLE: &str = r"E'x\\''; DELETE FROM t; --'";

#[test]
fn a_literal_is_an_escape_string_only_when_the_value_holds_a_backslash() {
    assert_eq!(quote_literal("a"), "'a'");
    assert_eq!(quote_literal("it's"), "'it''s'");
    assert_eq!(quote_literal(r"C:\x\"), r"E'C:\\x\\'");
    assert_eq!(quote_literal(HOSTILE), PORTABLE);
}

/// Every public builder that puts a value into a literal, fed `HOSTILE`.
fn built_from_a_hostile_value() -> Vec<(&'static str, String)> {
    use crate::cluster::{TablespaceEntry, alter_extension_update_sql, alter_system_sql};
    use crate::crud::{BatchCrudPlan, BrowseRequest, KeysetCursor, RowMutation};
    use crate::mask::MaskRule;
    use crate::query::value::Cell;
    use crate::transfer::{ExportOptions, ImportOptions};

    let value = HOSTILE.to_owned();
    let columns = vec!["k".to_owned()];
    let mut browse = BrowseRequest::new("public", "t");
    browse.columns = columns.clone();
    browse.pk_columns = columns.clone();
    browse.cursor = Some(KeysetCursor {
        pk_columns: columns.clone(),
        pk_values: vec![Some(value.clone())],
        sort: None,
    });
    let plan = BatchCrudPlan {
        schema: "public".to_owned(),
        table: "t".to_owned(),
        pk_columns: columns.clone(),
        mutations: vec![RowMutation::Delete {
            pk_match: vec![("k".to_owned(), value.clone())],
        }],
        dry_run_rollback: true,
    };
    let tablespace = TablespaceEntry {
        name: "ts".to_owned(),
        owner: String::new(),
        location: Some(value.clone()),
        size_bytes: None,
        options: Vec::new(),
    };
    let import = ImportOptions {
        table: "t".to_owned(),
        null_string: value.clone(),
        ..ImportOptions::default()
    };
    let export = ExportOptions {
        query: "t".to_owned(),
        output_path: None,
        format: crate::transfer::TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: value.clone(),
        quote: b'"',
        escape: b'"',
    };

    vec![
        (
            "crud keyset cursor",
            crate::crud::build_keyset_browse_sql(&browse).expect("browse SQL"),
        ),
        (
            "crud reviewed delete",
            plan.build_reviewed_sql().expect("reviewed SQL"),
        ),
        (
            "copy cell literal",
            crate::query::copy_sql::build_cell_sql_literal(&Cell::Text(value.clone()))
                .expect("cell literal"),
        ),
        ("alter system", alter_system_sql("a.b", HOSTILE)),
        (
            "extension version",
            alter_extension_update_sql("e", HOSTILE),
        ),
        (
            "tablespace location",
            crate::cluster::create_tablespace_sql(&tablespace),
        ),
        (
            "catalog name",
            crate::query::object_sql::build_table_stats_sql("public", HOSTILE).expect("stats SQL"),
        ),
        (
            "enum label",
            crate::ddl::format_enum_ddl("public", "e", std::slice::from_ref(&value)),
        ),
        (
            "notify payload",
            crate::ops::build_notify_sql("c", Some(HOSTILE)),
        ),
        ("drop slot", crate::replication::drop_slot_sql(HOSTILE)),
        (
            "mask salt",
            MaskRule::HashHex {
                salt: value.clone(),
            }
            .to_sql_expression("k"),
        ),
        (
            "mask replacement",
            MaskRule::Redact {
                text: value.clone(),
            }
            .to_sql_expression("k"),
        ),
        (
            "import null marker",
            crate::transfer::build_copy_from_sql(&import),
        ),
        (
            "export null marker",
            crate::transfer::build_copy_to_sql(&export).expect("export SQL"),
        ),
    ]
}

#[test]
fn every_builder_writes_a_hostile_value_as_one_portable_literal() {
    let unportable: Vec<_> = built_from_a_hostile_value()
        .into_iter()
        .filter(|(_, sql)| !sql.contains(PORTABLE))
        .collect();
    assert!(unportable.is_empty(), "{unportable:#?}");
}

#[test]
fn like_predicates_write_the_pattern_and_the_escape_character_portably() {
    use crate::query::value::Cell;

    let cell = Cell::Text(HOSTILE.to_owned());
    // LIKE escaping doubles the backslash, and the literal doubles it again.
    let pattern = r"E'%x\\\\''; DELETE FROM t; --%'";
    let columns = vec!["k".to_owned()];
    let built = [
        crate::query::copy_sql::build_cell_like_clause("k", &cell).expect("LIKE"),
        crate::app::result_filter::build_filter_where_clause(
            r#""x\\'; DELETE FROM t; --""#,
            &columns,
        )
        .expect("filter"),
    ];
    for sql in built {
        assert!(sql.contains(r"ESCAPE E'\\'"), "{sql}");
        assert!(
            sql.to_uppercase().contains(&pattern.to_uppercase()),
            "{sql}"
        );
    }
}

#[test]
fn fixed_patterns_that_hold_a_backslash_keep_their_meaning_with_the_setting_off() {
    let whitespace =
        crate::query::object_sql::build_column_whitespace_check_sql("public", "t", "k")
            .expect("whitespace SQL");
    for pattern in [
        r"E'^\\s'",
        r"E'\\s$'",
        r"E'[\\r\\n\\t]'",
        r"E'[^\\x01-\\x7F]'",
    ] {
        assert!(whitespace.contains(pattern), "{pattern} in {whitespace}");
    }
    let email = crate::mask::MaskRule::Email.to_sql_expression("k");
    assert!(email.contains(r"E'\\1***\\2'"), "{email}");
}

/// What ties this module to the dual reading in `statements`: SQL the client
/// builds lexes to the end, with the same strings, under either setting.
#[test]
fn client_built_sql_reads_the_same_with_the_setting_on_or_off() {
    use crate::query::statements::{Strings, scan};
    use crate::query::value::Cell;

    let cell = Cell::Text(HOSTILE.to_owned());
    let columns = vec!["k".to_owned()];
    let mut built = built_from_a_hostile_value();
    built.extend([
        (
            "LIKE clause",
            crate::query::copy_sql::build_cell_like_clause("k", &cell).expect("LIKE"),
        ),
        (
            "filter clause",
            crate::app::result_filter::build_filter_where_clause(r#""x\\'; --""#, &columns)
                .expect("filter"),
        ),
        (
            "upsert",
            crate::query::copy_sql::build_table_upsert_sql(
                None,
                &columns,
                &[std::slice::from_ref(&cell)],
                0,
                1,
            )
            .expect("upsert")
            .0,
        ),
        (
            "whitespace check",
            crate::query::object_sql::build_column_whitespace_check_sql("public", "t", "k")
                .expect("whitespace"),
        ),
        (
            "email mask",
            crate::mask::MaskRule::Email.to_sql_expression("k"),
        ),
    ]);
    for (name, sql) in built {
        let standard = scan(&sql, Strings::Standard);
        let legacy = scan(&sql, Strings::Legacy);
        assert!(standard.closed && legacy.closed, "{name}: {sql}");
        assert_eq!(standard.segments, legacy.segments, "{name}: {sql}");
    }
}

/// A name that ends a hand-written `"..."` early.
const HOSTILE_NAME: &str = r#"a"; DELETE FROM t; --"#;

/// Every builder that puts a name into SQL, fed `HOSTILE_NAME`.
fn built_from_a_hostile_name() -> Vec<(&'static str, String)> {
    use crate::advisor::{IndexBloatMetric, RedundantIndex, RedundantReason, UnindexedForeignKey};
    use crate::ops::{MaintenanceKind, MaintenanceOptions, ReindexScope};
    use crate::transfer::{ExportOptions, ImportOptions, TransferFormat};

    let name = HOSTILE_NAME.to_owned();
    let import = |schema: &str, table: &str, columns: Vec<String>| {
        crate::transfer::build_copy_from_sql(&ImportOptions {
            schema: schema.to_owned(),
            table: table.to_owned(),
            columns,
            ..ImportOptions::default()
        })
    };
    let export = ExportOptions {
        query: name.clone(),
        output_path: None,
        format: TransferFormat::Csv,
        delimiter: b',',
        has_header: true,
        null_string: String::new(),
        quote: b'"',
        escape: b'"',
    };
    let reindex = |scope| {
        crate::ops::build_maintenance_sql(&MaintenanceOptions {
            kind: MaintenanceKind::Reindex {
                concurrently: false,
                scope,
            },
            target: Some(HOSTILE_NAME.to_owned()),
            confirm_production: false,
        })
        .expect("maintenance SQL")
    };
    let redundant = RedundantIndex {
        schema: "s".to_owned(),
        table: "t".to_owned(),
        index_name: name.clone(),
        covering_index: None,
        reason: RedundantReason::Unused,
        columns: Vec::new(),
        size_bytes: 0,
        scans: 0,
    };
    let bloat = IndexBloatMetric {
        schema: name.clone(),
        table: "t".to_owned(),
        index_name: "i".to_owned(),
        total_bytes: 0,
        wasted_bytes: 0,
        bloat_pct: 0.0,
    };
    let foreign_key = UnindexedForeignKey {
        constraint_name: "fk".to_owned(),
        schema: "s".to_owned(),
        child_table: "t".to_owned(),
        columns: vec![name.clone()],
        parent_table: "p".to_owned(),
    };
    let routine = crate::routine::RoutineSignature {
        oid: 0,
        schema: "s".to_owned(),
        name: name.clone(),
        identity: String::new(),
        kind: crate::routine::RoutineKind::Function,
        language: "sql".to_owned(),
        return_type: Some("text".to_owned()),
        is_set_returning: false,
        params: Vec::new(),
        source: String::new(),
        volatility: "stable".to_owned(),
        security_definer: false,
    };
    let policy = crate::mask::TableMaskPolicy {
        schema: "s".to_owned(),
        table: name.clone(),
        all_columns: Vec::new(),
        column_rules: Vec::new(),
    };
    let generated = crate::seed::GeneratedTableData {
        key: crate::sync::TableKey::new("s", "t"),
        columns: vec![name.clone()],
        sets_identity: false,
        rows: vec![vec!["1".to_owned()]],
    };

    vec![
        ("listen", crate::ops::build_listen_sql(HOSTILE_NAME)),
        ("unlisten", crate::ops::build_unlisten_sql(HOSTILE_NAME)),
        ("notify", crate::ops::build_notify_sql(HOSTILE_NAME, None)),
        (
            "notify with payload",
            crate::ops::build_notify_sql(HOSTILE_NAME, Some("p")),
        ),
        (
            "relation target",
            crate::ops::quote_relation_target(HOSTILE_NAME).expect("relation target"),
        ),
        (
            "qualified target",
            crate::ops::quote_relation_target(&format!("s.{HOSTILE_NAME}"))
                .expect("relation target"),
        ),
        ("reindex schema", reindex(ReindexScope::Schema)),
        ("reindex database", reindex(ReindexScope::Database)),
        ("COPY FROM table", import("", HOSTILE_NAME, Vec::new())),
        ("COPY FROM schema", import(HOSTILE_NAME, "t", Vec::new())),
        ("COPY FROM column", import("s", "t", vec![name.clone()])),
        (
            "COPY TO table",
            crate::transfer::build_copy_to_sql(&export).expect("export SQL"),
        ),
        ("drop index", redundant.suggested_drop_sql()),
        ("reindex index", bloat.suggested_reindex_sql()),
        ("create index", foreign_key.suggested_create_sql()),
        (
            "routine call",
            crate::routine::build_routine_call_sql(&routine, &std::collections::BTreeMap::new()),
        ),
        ("mask view", policy.generate_view_sql("v_", &[])),
        (
            "mask column",
            crate::mask::MaskRule::Phone.to_sql_expression(HOSTILE_NAME),
        ),
        ("seed insert", generated.insert_statements().collect()),
        (
            "qualified name",
            crate::sync::TableKey::new("s", HOSTILE_NAME).qualified_sql(),
        ),
    ]
}

#[test]
fn every_builder_quotes_a_hostile_name_as_one_identifier() {
    // The doubled quote is what keeps the rest of the name inside it.
    let escaped = r#"a""; DELETE FROM t; --"#;
    let unsafe_sql: Vec<_> = built_from_a_hostile_name()
        .into_iter()
        .filter(|(_, sql)| !sql.contains(escaped))
        .collect();
    assert!(unsafe_sql.is_empty(), "{unsafe_sql:#?}");
    let identity = r#"s."a""'); DELETE FROM t; --"(integer)"#;
    let literal = r#"'s."a""''); DELETE FROM t; --"(integer)'::pg_catalog.regprocedure"#;
    for per_trigger in [false, true] {
        let check = crate::routine::plpgsql_check_sql(HOSTILE_NAME, identity, per_trigger);
        assert!(
            check.contains(&format!(
                r#""{escaped}".plpgsql_check_function_tb({literal}"#
            )),
            "{check}"
        );
    }
    let lookup = crate::routine::has_trigger_sql(identity);
    assert!(lookup.contains(literal), "{lookup}");
}

#[test]
fn a_name_already_written_as_a_quoted_identifier_keeps_its_meaning() {
    assert_eq!(
        crate::ops::build_listen_sql(r#""My ""own"" channel""#),
        r#"LISTEN "My ""own"" channel";"#
    );
    assert_eq!(
        crate::ops::quote_relation_target(r#""public"."Orders""#).expect("relation target"),
        r#""public"."Orders""#
    );
}

#[test]
fn a_typed_object_name_splits_only_at_a_dot_outside_quotes() {
    let read = |raw| parse_object_name(raw).expect("readable name");
    let bare = |name: &str| (None, name.to_owned());
    let qualified = |schema: &str, name: &str| (Some(schema.to_owned()), name.to_owned());

    assert_eq!(read("orders"), bare("orders"));
    assert_eq!(read(r#""odd.name""#), bare("odd.name"));
    assert_eq!(read("sales.orders"), qualified("sales", "orders"));
    assert_eq!(read(r#""my.schema".t"#), qualified("my.schema", "t"));
    assert_eq!(read(r#"s."odd.name""#), qualified("s", "odd.name"));
    assert_eq!(read(r#""a.b"."c.d""#), qualified("a.b", "c.d"));
    assert_eq!(read(r#""we""ird"."t""#), qualified(r#"we"ird"#, "t"));
    assert_eq!(read(r#""naïve.é".t"#), qualified("naïve.é", "t"));
    assert_eq!(read(r#"  "a" . "b"  "#), qualified("a", "b"));
    // Without quotes the text keeps its case, any stray quote, and later dots.
    assert_eq!(read("Sales.Orders"), qualified("Sales", "Orders"));
    assert_eq!(read("s.odd.name"), qualified("s", "odd.name"));
    assert_eq!(read(r#"we"ird"#), bare(r#"we"ird"#));
}

#[test]
fn a_malformed_object_name_is_refused_not_guessed() {
    for (raw, expected) in [
        ("", ObjectNameError::Empty),
        ("  ", ObjectNameError::Empty),
        (r#""""#, ObjectNameError::Empty),
        (".t", ObjectNameError::Empty),
        ("s.", ObjectNameError::Empty),
        (r#"""."t""#, ObjectNameError::Empty),
        (r#""open"#, ObjectNameError::Unterminated),
        (r#"s."open"#, ObjectNameError::Unterminated),
        (r#""a"b"#, ObjectNameError::TrailingText),
        (r#"s."a"b"#, ObjectNameError::TrailingText),
        (r#""a"."b"."c""#, ObjectNameError::TrailingText),
    ] {
        assert_eq!(parse_object_name(raw), Err(expected), "{raw}");
        assert!(crate::ops::quote_relation_target(raw).is_err(), "{raw}");
    }
}

#[test]
fn a_quoted_name_survives_being_parsed_and_quoted_again() {
    for name in [
        "orders",
        "odd.name",
        r#"we"ird"#,
        r#"".""#,
        " spaced ",
        HOSTILE_NAME,
    ] {
        let typed = format!("{0}.{0}", quote_identifier(name));
        assert_eq!(
            parse_object_name(&typed),
            Ok((Some(name.to_owned()), name.to_owned()))
        );
        assert_eq!(crate::ops::quote_relation_target(&typed), Ok(typed));
    }
}

#[test]
fn a_routine_reads_as_a_name_a_signature_or_both() {
    let read = |raw: &str| {
        parse_routine_name(raw, "public")
            .map(|readings| readings.iter().map(ToString::to_string).collect::<Vec<_>>())
    };
    for (raw, expected) in [
        // Without quotes a name keeps its case and its later dots.
        ("f", &[r#""public"."f""#][..]),
        (" App.My.F ", &[r#""App"."My.F""#]),
        // Parentheses may belong to the name, so the plain reading stays.
        (
            "s.F(integer, Text) ",
            &[r#""s"."F(integer, Text)""#, r#""s"."F"(integer, Text)"#],
        ),
        ("f()", &[r#""public"."f()""#, r#""public"."f"()"#]),
        // The dot in a type is not the dot after the schema.
        (
            "f(app.mood)",
            &[r#""f(app"."mood)""#, r#""public"."f"(app.mood)"#],
        ),
        (
            "s.f(numeric(10,2), text)",
            &[
                r#""s"."f(numeric(10,2), text)""#,
                r#""s"."f"(numeric(10,2), text)"#,
            ],
        ),
        // Quotes settle it: inside them a parenthesis is part of the name.
        (r#"s."f(integer)""#, &[r#""s"."f(integer)""#]),
        (r#"s."f(x"(integer)"#, &[r#""s"."f(x"(integer)"#]),
        (
            r#""a.b"."c""d"("My Type")"#,
            &[r#""a.b"."c""d"("My Type")"#],
        ),
        // Not a signature: nothing closes it, or no name opens it.
        ("s.f(integer", &[r#""s"."f(integer""#]),
        ("s.f(integer) x", &[r#""s"."f(integer) x""#]),
        ("(integer)", &[r#""public"."(integer)""#]),
    ] {
        assert_eq!(read(raw).expect(raw), expected, "{raw}");
    }
    for (raw, error) in [
        ("", ObjectNameError::Empty),
        ("s.", ObjectNameError::Empty),
        (r#""s"."f"(integer"#, ObjectNameError::TrailingText),
        (r#""s"."f" x(integer)"#, ObjectNameError::TrailingText),
        (r#"""(integer)"#, ObjectNameError::Empty),
        (r#""f(integer)"#, ObjectNameError::Unterminated),
    ] {
        assert_eq!(read(raw), Err(error), "{raw}");
    }
}
