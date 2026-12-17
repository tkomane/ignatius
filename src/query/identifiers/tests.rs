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
            crate::transfer::build_copy_to_sql(&export),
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
