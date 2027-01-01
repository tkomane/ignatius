//! Sidecar tests for schema documentation rendering.

use super::*;

fn fixture() -> SchemaDocument {
    let mut orders = RelationDocument {
        name: "orders".to_owned(),
        kind: RelationKind::Table,
        comment: Some("Customer orders | one row per order".to_owned()),
        estimated_rows: Some(42),
        rls_enabled: true,
        rls_forced: false,
        columns: vec![
            ColumnDocument {
                ordinal: 2,
                name: "note".to_owned(),
                data_type: "text".to_owned(),
                nullable: true,
                default: None,
                primary_key: false,
                references: None,
                one_to_one: Vec::new(),
                comment: Some("free text".to_owned()),
            },
            ColumnDocument {
                ordinal: 1,
                name: "order_id".to_owned(),
                data_type: "integer".to_owned(),
                nullable: false,
                default: Some("nextval('orders_order_id_seq'::regclass)".to_owned()),
                primary_key: true,
                references: None,
                one_to_one: Vec::new(),
                comment: None,
            },
            ColumnDocument {
                ordinal: 3,
                name: "customer_id".to_owned(),
                data_type: "integer".to_owned(),
                nullable: false,
                default: None,
                primary_key: false,
                references: Some("public.customers.customer_id".to_owned()),
                one_to_one: Vec::new(),
                comment: None,
            },
        ],
        indexes: vec![IndexDocument {
            name: "orders_pkey".to_owned(),
            definition: "CREATE UNIQUE INDEX orders_pkey ON public.orders USING btree (order_id)"
                .to_owned(),
            unique: true,
            primary: true,
        }],
        constraints: vec![ConstraintDocument {
            name: "orders_customer_fk".to_owned(),
            kind: "f".to_owned(),
            definition: "FOREIGN KEY (customer_id) REFERENCES customers(customer_id)".to_owned(),
        }],
        policies: vec![PolicyDocument {
            name: "tenant_read".to_owned(),
            command: "SELECT".to_owned(),
            roles: vec!["app".to_owned()],
            using: Some("tenant_id = current_setting('app.tenant')::int".to_owned()),
            with_check: None,
        }],
    };
    orders.sort();

    let customers = RelationDocument {
        name: "customers".to_owned(),
        kind: RelationKind::Table,
        comment: None,
        estimated_rows: Some(7),
        rls_enabled: false,
        rls_forced: false,
        columns: vec![ColumnDocument {
            ordinal: 1,
            name: "customer_id".to_owned(),
            data_type: "integer".to_owned(),
            nullable: false,
            default: None,
            primary_key: true,
            references: None,
            one_to_one: Vec::new(),
            comment: None,
        }],
        indexes: Vec::new(),
        constraints: Vec::new(),
        policies: Vec::new(),
    };

    let mut document = SchemaDocument::new("demo", "public", "2026-11-12T10:00:00+02:00");
    document.relations = vec![orders, customers];
    document.sort();
    document
}

#[test]
fn markdown_lists_relations_columns_keys_indexes_constraints_and_policies() {
    let text = render_markdown(&fixture());

    assert!(text.contains("# Data dictionary: demo.public"));
    assert!(text.contains("- [customers](#customers)"));
    assert!(text.contains("- [orders](#orders)"));
    assert!(text.contains("| 1 | order_id | integer | NO |"));
    assert!(text.contains("| PK |"));
    assert!(text.contains("public.customers.customer_id"));
    assert!(text.contains("### Indexes"));
    assert!(text.contains("### Constraints"));
    assert!(text.contains("### Row-level security policies"));
    assert!(text.contains("tenant_read"));
    assert!(
        text.contains("Customer orders \\| one row per order"),
        "a pipe in a comment cannot break the table"
    );
    assert!(text.contains("catalog metadata. No row data is included."));
}

#[test]
fn markdown_orders_columns_by_ordinal_and_relations_by_name() {
    let text = render_markdown(&fixture());
    let order_id = text.find("| 1 | order_id").expect("order_id row");
    let note = text.find("| 2 | note").expect("note row");
    let customer = text.find("| 3 | customer_id").expect("customer row");
    assert!(order_id < note && note < customer);

    let customers = text.find("## customers").expect("customers section");
    let orders = text.find("## orders").expect("orders section");
    assert!(customers < orders, "relations are alphabetical");
}

#[test]
fn an_empty_schema_says_so_instead_of_rendering_an_empty_table() {
    let document = SchemaDocument::new("demo", "empty", "2026-11-12T10:00:00+02:00");
    let text = render_markdown(&document);
    assert!(text.contains("_No relations are visible in this schema._"));
}

#[test]
fn truncation_is_stated_in_the_document() {
    let mut document = fixture();
    document.truncated = true;
    let text = render_markdown(&document);
    assert!(text.contains("reached a limit on what is read"));
}

#[test]
fn json_round_trips_and_keeps_stable_field_names() {
    let document = fixture();
    let json = render_json(&document).expect("serialize");
    let value: serde_json::Value = serde_json::from_str(&json).expect("parse");
    assert_eq!(value["version"], DOCUMENT_VERSION);
    assert_eq!(value["database"], "demo");
    assert_eq!(value["schema"], "public");
    assert_eq!(value["relations"].as_array().unwrap().len(), 2);
    assert_eq!(value["relations"][1]["name"], "orders");
    assert_eq!(value["relations"][1]["kind"], "table");
    let restored: SchemaDocument = serde_json::from_str(&json).expect("round trip");
    assert_eq!(restored, document);
}

#[test]
fn mermaid_renders_entities_and_a_foreign_key_relationship() {
    let text = render_mermaid(&fixture());
    assert!(text.starts_with("erDiagram\n"));
    assert!(text.contains("\"public.orders\" {"));
    assert!(text.contains("\"public.customers\" {"));
    assert!(text.contains("integer order_id PK"));
    assert!(
        text.contains(
            "\"public.orders\" }o--|| \"public.customers\" : \"customer_id.customer_id\""
        ),
        "{text}"
    );
}

#[test]
fn a_mermaid_relationship_keeps_an_optional_key_and_the_schema_it_points_to() {
    let mut document = fixture();
    for relation in &mut document.relations {
        for column in &mut relation.columns {
            if column.references.is_some() {
                column.nullable = true;
                column.references = Some("crm.customers.customer_id".to_owned());
            }
        }
    }
    let text = render_mermaid(&document);
    assert!(
        text.contains("\"public.orders\" }o--o| \"crm.customers\" : \"customer_id.customer_id\""),
        "{text}"
    );
}

#[test]
fn hostile_text_cannot_escape_a_markdown_cell_or_mermaid_label() {
    assert_eq!(markdown_cell("a|b\nc\td\u{1b}"), "a\\|b<br>c d ");
    assert_eq!(mermaid_label("say \"hi\"\u{1b}"), "say #quot;hi#quot; ");

    let hostile = "safe\u{202E}evil\u{2066}iso\u{2067}\u{2068}\u{2069}\u{061C}\u{200E}\u{200F}\u{202A}\u{202B}\u{202C}\u{202D}\x1b[31m\x1b]52;c;YQ==\x07";
    let md = markdown_cell(hostile);
    let mm = mermaid_label(hostile);
    for out in [&md, &mm] {
        assert!(
            !out.chars().any(|c| c.is_control() || is_bidi_control(c)),
            "raw control or BiDi char leaked: {out:?}"
        );
        assert!(out.contains("safe"), "{out:?}");
        assert!(out.contains("evil"), "{out:?}");
    }
}

#[test]
fn mermaid_preserves_dotted_and_multiple_foreign_keys() {
    let mut document = SchemaDocument::new("demo", "sales", "2026-11-12T10:00:00+02:00");
    let mut column_refs = None;
    append_reference(&mut column_refs, "auth", "users", "id");
    append_reference(&mut column_refs, "app.v1", "user.profiles", "user.id");
    // Duplicate references on the same column are deduplicated without losing earlier ones.
    append_reference(&mut column_refs, "auth", "users", "id");

    document.relations.push(RelationDocument {
        name: "orders".to_owned(),
        kind: RelationKind::Table,
        comment: None,
        estimated_rows: None,
        rls_enabled: false,
        rls_forced: false,
        columns: vec![ColumnDocument {
            ordinal: 1,
            name: "owner_id".to_owned(),
            data_type: "integer".to_owned(),
            nullable: false,
            default: None,
            primary_key: false,
            references: column_refs.clone(),
            one_to_one: Vec::new(),
            comment: None,
        }],
        indexes: Vec::new(),
        constraints: Vec::new(),
        policies: Vec::new(),
    });

    assert_eq!(
        column_refs.as_deref(),
        Some("auth.users.id, \"app.v1\".\"user.profiles\".\"user.id\"")
    );

    let markdown = render_markdown(&document);
    assert!(
        markdown.contains("auth.users.id, \"app.v1\".\"user.profiles\".\"user.id\""),
        "{markdown}"
    );

    let mermaid = render_mermaid(&document);
    assert!(
        mermaid.contains("\"sales.orders\" }o--|| \"auth.users\" : \"owner_id.id\""),
        "cross-schema FK target must stay intact:\n{mermaid}"
    );
    assert!(
        mermaid.contains("\"sales.orders\" }o--|| \"app.v1.user.profiles\" : \"owner_id.user.id\""),
        "dotted schema/table/column identifiers must stay intact:\n{mermaid}"
    );
}

#[test]
fn count_reports_columns_across_relations() {
    assert_eq!(fixture().column_count(), 4);
}

#[test]
fn names_that_need_care_keep_links_and_diagrams_working() {
    let mut document = fixture();
    document.relations[1].name = "order_items".to_owned();
    document.relations[1].columns[0].name = "1st note (é)".to_owned();
    assert!(render_markdown(&document).contains("](#order_items)"));
    let diagram = render_mermaid(&document);
    assert!(diagram.contains(" _1st_note__é_"), "{diagram}");
}

#[test]
fn qa_references_round_trip_commas_quotes_dots_spaces_and_legacy_forms() {
    let mut column_refs = None;
    append_reference(&mut column_refs, "my.s,1", "t\"2", " col 3 ");
    append_reference(&mut column_refs, "my.s,1", "t\"2", " col 3 ");
    append_reference(&mut column_refs, "plain", "é.t", "a,b\"c");

    let raw = column_refs.expect("refs");
    let parsed = parse_references(&raw, "fallback");
    assert_eq!(
        parsed,
        vec![
            ("my.s,1".to_owned(), "t\"2".to_owned(), " col 3 ".to_owned()),
            ("plain".to_owned(), "é.t".to_owned(), "a,b\"c".to_owned()),
        ]
    );
    assert_eq!(
        parse_references("orders.id, ,", "public"),
        vec![("public".to_owned(), "orders".to_owned(), "id".to_owned())]
    );
    assert_eq!(unquote_ref_segment("\""), "\"");
    assert_eq!(unquote_ref_segment("\"é\""), "é");
}

/// A foreign key that is unique has one row at most on its own side.
#[test]
fn a_unique_foreign_key_is_drawn_as_one_row() {
    let mut document = fixture();
    let found = document
        .relations
        .iter_mut()
        .flat_map(|relation| &mut relation.columns)
        .find(|column| column.references.is_some())
        .unwrap();
    append_reference(&mut found.references, "crm", "people", "id");
    found.one_to_one = vec![("crm".into(), "people".into(), "id".into())];
    let text = render_mermaid(&document);
    assert!(
        text.contains("\"public.orders\" |o--|| \"crm.people\" : \"customer_id.id\""),
        "{text}"
    );
    assert!(
        text.contains("\"public.orders\" }o--|| \"public.customers\""),
        "{text}"
    );
    assert!(!render_json(&document).unwrap().contains("one_to_one"));
}
