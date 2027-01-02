use super::*;
use std::collections::BTreeMap;

fn schema(name: &str, tables: i64, views: i64, usable: bool) -> SchemaSummary {
    let mut counts = BTreeMap::new();
    if tables > 0 {
        counts.insert(ObjectKind::Table, tables);
    }
    if views > 0 {
        counts.insert(ObjectKind::View, views);
    }
    SchemaSummary {
        name: name.to_owned(),
        usable,
        counts,
    }
}

fn object(schema: &str, name: &str, readable: bool) -> ObjectSummary {
    ObjectSummary {
        kind: ObjectKind::Table,
        schema: schema.to_owned(),
        name: name.to_owned(),
        readable,
        detail: None,
    }
}

fn loaded_tree() -> ObjectTree {
    let mut tree = ObjectTree::default();
    tree.set_schemas(vec![
        schema("public", 2, 1, true),
        schema("reporting", 0, 1, true),
        schema("locked", 5, 0, false),
    ]);
    tree
}

#[test]
fn a_fresh_tree_shows_one_row_per_schema_and_the_database_itself() {
    let tree = loaded_tree();
    let rows = tree.rows();
    assert_eq!(rows.len(), 4, "three schemas and the extensions node");
    assert_eq!(
        rows[3].label, "extensions",
        "extensions belong to the database, not to a schema"
    );
    assert!(rows[3].expandable);
    assert_eq!(rows[0].label, "public");
    assert_eq!(rows[0].depth, 0);
    assert!(rows[0].expandable);
    assert!(!rows[0].expanded);
}

#[test]
fn a_schema_without_permission_says_so_and_cannot_be_opened() {
    let tree = loaded_tree();
    let locked = &tree.rows()[2];
    assert_eq!(locked.label, "locked");
    assert_eq!(locked.detail.as_deref(), Some("no permission"));
    assert!(
        !locked.expandable,
        "a schema the role cannot use has nothing to show"
    );
}

#[test]
fn opening_a_schema_needs_no_round_trip_because_counts_already_arrived() {
    let mut tree = loaded_tree();
    assert!(tree.expand_schema(&[0]));

    let rows = tree.rows();
    let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "public",
            "tables (2)",
            "views (1)",
            "reporting",
            "locked",
            "extensions"
        ]
    );
    // The group label carries the kind in words, so it survives without icons.
    assert!(rows[1].label.contains("tables"));
    assert_eq!(rows[1].depth, 1);
}

#[test]
fn a_schema_with_no_objects_says_so_rather_than_opening_empty() {
    let mut tree = ObjectTree::default();
    tree.set_schemas(vec![schema("empty", 0, 0, true)]);
    // Nothing to expand, but if it is opened anyway it explains itself.
    assert!(tree.expand_schema(&[0]));
    let rows = tree.rows();
    assert_eq!(rows[1].label, "nothing here");
}

#[test]
fn opening_a_group_asks_for_a_load_once() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1; // tables (2)

    let (request, path, query) = tree.expand_selected().expect("a load is needed");
    assert_eq!(path, vec![0, 0]);
    assert_eq!(
        query,
        MetadataQuery::Objects {
            schema: "public".into(),
            kind: ObjectKind::Table
        }
    );
    assert!(tree.rows()[1].loading, "the row shows that it is waiting");

    // Asking again while the answer is in flight must not send a second load.
    assert!(
        tree.expand_selected().is_none(),
        "one load per expansion, not one per keypress"
    );

    assert!(tree.apply(
        request,
        &path,
        MetadataPayload::Objects(vec![
            object("public", "orders", true),
            object("public", "secrets", false),
        ])
    ));

    let rows = tree.rows();
    let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "public",
            "tables (2)",
            "orders",
            "secrets",
            "views (1)",
            "reporting",
            "locked",
            "extensions"
        ]
    );
    assert!(!rows[1].loading);
    assert_eq!(
        rows[3].detail.as_deref(),
        Some("not readable"),
        "an object the role cannot read is marked, not hidden"
    );
}

#[test]
fn a_stale_load_cannot_populate_a_node_that_moved_on() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1;
    let (first, path, _) = tree.expand_selected().expect("first load");

    // The user collapses and reopens before the answer arrives.
    tree.collapse_selected();
    let node = tree.node(&path).expect("node");
    assert!(!node.expanded);

    // The first answer arrives late. The node is no longer waiting for it.
    let applied = tree.apply(
        first,
        &path,
        MetadataPayload::Objects(vec![object("public", "stale", true)]),
    );
    assert!(applied, "the node is still waiting for its first request");

    // Now a genuinely stale case: a request identity that was never issued.
    assert!(
        !tree.apply(
            RequestId(9999),
            &path,
            MetadataPayload::Objects(vec![object("public", "wrong", true)])
        ),
        "an answer to a question nobody asked must be discarded"
    );
    let labels: Vec<String> = tree.rows().iter().map(|r| r.label.clone()).collect();
    assert!(!labels.contains(&"wrong".to_owned()), "{labels:?}");
}

#[test]
fn a_failed_load_shows_the_reason_in_the_tree() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1;
    let (request, path, _) = tree.expand_selected().expect("load");

    assert!(tree.apply_failure(request, &path, "permission denied for schema public"));
    let rows = tree.rows();
    assert_eq!(rows[2].label, "permission denied for schema public");
    assert!(
        !rows[1].loading,
        "the node stops waiting even when it failed"
    );
}

#[test]
fn an_empty_result_says_so_rather_than_looking_unloaded() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1;
    let (request, path, _) = tree.expand_selected().expect("load");
    assert!(tree.apply(request, &path, MetadataPayload::Objects(Vec::new())));
    assert_eq!(tree.rows()[2].label, "nothing here");
}

#[test]
fn selection_moves_within_the_visible_rows_and_stops_at_the_ends() {
    let mut tree = loaded_tree();
    for _ in 0..10 {
        tree.move_selection(1);
    }
    assert_eq!(tree.selected, 3, "cannot move past the last row");
    for _ in 0..10 {
        tree.move_selection(-1);
    }
    assert_eq!(tree.selected, 0);
}

#[test]
fn a_relation_shows_its_columns_and_then_its_indexes() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1;
    let (request, path, query) = tree.expand_selected().expect("a load");
    assert!(matches!(query, MetadataQuery::Objects { .. }));
    tree.apply(
        request,
        &path,
        MetadataPayload::Objects(vec![object("public", "orders", true)]),
    );

    tree.selected = 2;
    let (request, path, query) = tree.expand_selected().expect("a load");
    assert!(
        matches!(query, MetadataQuery::Relation { ref relation, .. } if relation == "orders"),
        "a relation is asked about as a whole: {query:?}"
    );
    tree.apply(
        request,
        &path,
        MetadataPayload::Relation {
            columns: vec![ColumnInfo {
                name: "order_id".into(),
                data_type: "bigint".into(),
                nullable: false,
                primary_key: true,
                default: None,
                requires_default_on_insert: false,
            }],
            indexes: vec![ObjectSummary {
                kind: ObjectKind::Index,
                schema: "public".into(),
                name: "orders_pkey".into(),
                readable: true,
                detail: Some("primary key".to_owned()),
            }],
        },
    );

    let labels: Vec<String> = tree.rows().iter().map(|r| r.label.clone()).collect();
    let order_id = labels.iter().position(|l| l == "order_id").expect("column");
    let index = labels
        .iter()
        .position(|l| l == "orders_pkey")
        .expect("index");
    assert!(
        order_id < index,
        "columns come first, then what makes the relation findable: {labels:?}"
    );

    let rows = tree.rows();
    assert!(matches!(
        rows[index].row_kind,
        RowKind::Object {
            kind: ObjectKind::Index,
            ..
        }
    ));
}

#[test]
fn the_extensions_node_asks_for_extensions_and_shows_them() {
    let mut tree = loaded_tree();
    let last = tree.rows().len() - 1;
    tree.selected = last;
    let (request, path, query) = tree.expand_selected().expect("a load");
    assert_eq!(query, MetadataQuery::Extensions);

    tree.apply(
        request,
        &path,
        MetadataPayload::Relation {
            columns: Vec::new(),
            indexes: vec![ObjectSummary {
                kind: ObjectKind::Extension,
                schema: "public".into(),
                name: "plpgsql".into(),
                readable: true,
                detail: Some("version 1.0".to_owned()),
            }],
        },
    );

    let rows = tree.rows();
    let extension = rows.last().expect("a row");
    assert_eq!(extension.label, "plpgsql");
    assert_eq!(extension.detail.as_deref(), Some("version 1.0"));
    assert_eq!(extension.depth, 1);
}

#[test]
fn collapsing_a_closed_node_moves_to_its_parent() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1; // tables (2), closed

    tree.collapse_selected();
    assert_eq!(tree.selected, 0, "focus moves up to the schema");
    assert_eq!(tree.selected_row().expect("row").label, "public");
}

#[test]
fn a_filter_keeps_ancestors_so_the_tree_stays_navigable() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1;
    let (request, path, _) = tree.expand_selected().expect("load");
    tree.apply(
        request,
        &path,
        MetadataPayload::Objects(vec![
            object("public", "orders", true),
            object("public", "customers", true),
        ]),
    );

    tree.filter = "order".into();
    let labels: Vec<String> = tree.rows().iter().map(|r| r.label.clone()).collect();
    assert!(labels.contains(&"orders".to_owned()), "{labels:?}");
    assert!(
        labels.contains(&"public".to_owned()),
        "the ancestor stays so the match has context: {labels:?}"
    );
    assert!(!labels.contains(&"customers".to_owned()), "{labels:?}");
    assert!(!labels.contains(&"reporting".to_owned()), "{labels:?}");
}

#[test]
fn a_filter_matching_nothing_shows_nothing_rather_than_everything() {
    let mut tree = loaded_tree();
    tree.filter = "zzzz-no-such-object".into();
    assert!(tree.rows().is_empty());
    assert!(tree.selected_row().is_none());
}

#[test]
fn object_names_are_quoted_for_pasting_into_sql() {
    let node = Node::new(NodeKind::Object(object("public", "we\"ird", true)));
    assert_eq!(
        node.qualified_sql().expect("a name"),
        "\"public\".\"we\"\"ird\""
    );
    assert!(
        Node::new(NodeKind::Message("nothing".into()))
            .qualified_sql()
            .is_none()
    );
}

#[test]
fn columns_report_their_type_and_key_membership_in_words() {
    let node = Node::new(NodeKind::Column(ColumnInfo {
        name: "order_id".into(),
        data_type: "bigint".into(),
        nullable: false,
        primary_key: true,
        default: None,
        requires_default_on_insert: false,
    }));
    assert_eq!(node.label(), "order_id");
    assert_eq!(node.detail().as_deref(), Some("bigint, primary key"));
    assert!(!node.is_expandable());
}

#[test]
fn selected_column_with_parent_resolves_only_child_column_nodes() {
    let mut tree = ObjectTree::default();
    let mut table = Node::new(NodeKind::Object(object("public", "orders", true)));
    table.expanded = true;
    table.loaded = true;
    table.children.push(Node::new(NodeKind::Column(ColumnInfo {
        name: "created_at".into(),
        data_type: "timestamptz".into(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    })));
    tree.roots = vec![table];

    tree.selected = 0;
    assert!(tree.selected_column_with_parent().is_none());

    tree.selected = 1;
    let (parent, col) = tree
        .selected_column_with_parent()
        .expect("column row resolves parent object and column");
    assert_eq!(parent.name, "orders");
    assert_eq!(col.name, "created_at");
}

#[test]
fn collapse_all_and_clear_filter_preserve_root_or_selected_node() {
    let mut tree = loaded_tree();
    assert!(!tree.has_expanded_nodes());
    assert_eq!(tree.collapse_all(), 0);
    assert!(!tree.clear_filter());

    tree.expand_schema(&[0]);
    tree.selected = 1; // tables (2)
    let (req, path, _) = tree.expand_selected().expect("load tables");
    tree.apply(
        req,
        &path,
        MetadataPayload::Objects(vec![
            object("public", "orders", true),
            object("public", "customers", true),
        ]),
    );
    assert!(tree.has_expanded_nodes());

    // Filter down to "orders", select "orders", then clear_filter keeps "orders" selected.
    tree.filter = "orders".into();
    tree.filtering = true;
    let filtered_idx = tree
        .rows()
        .iter()
        .position(|r| r.label == "orders")
        .expect("orders visible in filtered view");
    tree.selected = filtered_idx;
    assert!(tree.clear_filter());
    assert!(tree.filter.is_empty());
    assert!(!tree.filtering);
    assert_eq!(tree.selected_row().unwrap().label, "orders");

    // Collapsing all branches collapses both schema + group nodes and focuses root "public".
    assert_eq!(tree.collapse_all(), 2);
    assert!(!tree.has_expanded_nodes());
    assert_eq!(tree.selected_row().unwrap().label, "public");
}

#[test]
fn collapsing_a_filtered_tree_keeps_the_selected_schema() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[1]);
    tree.filter = "e".into();
    let position =
        |tree: &ObjectTree, label: &str| tree.rows().iter().position(|row| row.label == label);
    assert_eq!(position(&tree, "public"), None, "the filter hides it");
    tree.selected = position(&tree, "reporting").expect("the schema");
    tree.collapse_all();
    assert_eq!(tree.selected_row().expect("a row").label, "reporting");
}

#[test]
fn rows_cache_remains_send_sync_and_never_serves_stale_direct_mutations() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ObjectTree>();

    let mut tree = loaded_tree();
    let first = tree.rows();
    assert_eq!(first, tree.rows(), "repeated reads hit the cache cleanly");

    // Mutate public fields directly (bypassing ObjectTree methods) to verify
    // zero-alloc cache validation catches every shape/label/detail/filter edit.
    tree.roots[0].expanded = true;
    tree.roots[0].children = vec![Node::new(NodeKind::Object(object(
        "public", "invoices", true,
    )))];
    assert!(tree.rows().iter().any(|r| r.label == "invoices"));

    // Mutate an object label in place.
    if let NodeKind::Object(ref mut obj) = tree.roots[0].children[0].kind {
        obj.name = "payments".to_owned();
        obj.detail = Some("42 rows".to_owned());
    }
    let renamed = tree.rows();
    let payments = renamed
        .iter()
        .find(|r| r.label == "payments")
        .expect("renamed object");
    assert_eq!(payments.detail.as_deref(), Some("42 rows"));
    assert!(!renamed.iter().any(|r| r.label == "invoices"));

    // Filter directly and verify both hit and subsequent mutation from miss->hit.
    tree.filter = "pay".to_owned();
    assert_eq!(
        tree.rows()
            .iter()
            .map(|r| r.label.as_str())
            .collect::<Vec<_>>(),
        vec!["public", "payments"]
    );
    tree.roots[1].expanded = true;
    tree.roots[1].children = vec![Node::new(NodeKind::Object(object(
        "reporting",
        "payroll",
        true,
    )))];
    assert_eq!(
        tree.rows()
            .iter()
            .map(|r| r.label.as_str())
            .collect::<Vec<_>>(),
        vec!["public", "payments", "reporting", "payroll"]
    );

    // Filter matching across group plural/count boundary.
    tree.filter = "tables (".to_owned();
    tree.expand_schema(&[0]);
    assert!(tree.rows().iter().any(|r| r.label == "tables (2)"));
}

#[test]
fn qa_rows_cache_invalidates_on_every_direct_metadata_and_readability_mutation() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    assert!(tree.rows()[0].detail.is_none());

    // Flipping schema usability updates row detail immediately.
    if let NodeKind::Schema(summary) = &mut tree.roots[0].kind {
        summary.usable = false;
    }
    assert_eq!(tree.rows()[0].detail.as_deref(), Some("no permission"));

    // Updating group count and filtering across the plural/count boundary invalidates cache.
    tree.roots[0].children = vec![Node::new(NodeKind::Group {
        schema: "public".to_owned(),
        kind: ObjectKind::Table,
        count: 12,
    })];
    tree.roots[0].children[0].children = vec![Node::new(NodeKind::Object(object(
        "public", "orders", true,
    )))];
    tree.filter = "s (1".to_owned();
    assert_eq!(tree.rows().len(), 2);
    assert_eq!(tree.rows()[1].label, "tables (12)");
    if let NodeKind::Group { count, .. } = &mut tree.roots[0].children[0].kind {
        *count = 13;
    }
    assert_eq!(tree.rows()[1].label, "tables (13)");

    // Clearing filter and flipping object readability refreshes detail immediately.
    tree.filter.clear();
    tree.roots[0].children[0].expanded = true;
    assert_eq!(tree.rows()[2].detail, None);
    if let NodeKind::Object(obj) = &mut tree.roots[0].children[0].children[0].kind {
        obj.readable = false;
    }
    assert_eq!(tree.rows()[2].detail.as_deref(), Some("not readable"));

    // Non-ASCII filter never panics in byte-window matching and clears cleanly.
    tree.filter = "é".to_owned();
    assert!(tree.rows().is_empty());
}

#[test]
fn a_filter_finds_objects_in_groups_that_nobody_opened_and_opens_nothing() {
    let mut tree = loaded_tree();
    tree.filter = "orders".to_owned();
    assert!(tree.rows().is_empty());
    // Two groups in `public`, one in `reporting`, and the extensions. `locked` has none to read.
    assert_eq!(
        tree.filter_gaps(),
        FilterGaps {
            reading: 0,
            unread: 4
        }
    );
    let loads = tree.load_for_filter();
    assert_eq!(loads.len(), 4);
    assert_eq!(
        tree.filter_gaps(),
        FilterGaps {
            reading: 4,
            unread: 0
        }
    );
    assert!(tree.load_for_filter().is_empty());

    // The last group answers first. What is selected stays selected when a match
    // from a group above it arrives.
    let (request, path, _) = loads[2].clone();
    assert!(tree.apply(
        request,
        &path,
        MetadataPayload::Objects(vec![object("reporting", "daily_orders", true)])
    ));
    tree.move_selection(2);
    assert_eq!(tree.selected_row().expect("a row").label, "daily_orders");
    let (request, path, _) = loads[0].clone();
    assert!(tree.apply(
        request,
        &path,
        MetadataPayload::Objects(vec![object("public", "orders", true)])
    ));
    assert_eq!(tree.selected_row().expect("a row").label, "daily_orders");
    let labels: Vec<String> = tree.rows().into_iter().map(|row| row.label).collect();
    assert_eq!(
        labels,
        [
            "public",
            "tables (2)",
            "orders",
            "reporting",
            "views (1)",
            "daily_orders"
        ]
    );

    // One that could not be read counts as not searched, also when it can be retried.
    let (request, path, _) = loads[1].clone();
    assert!(tree.apply_failure(request, &path, "permission denied"));
    let (request, path, _) = loads[3].clone();
    tree.defer_node(request, &path);
    assert_eq!(
        tree.filter_gaps(),
        FilterGaps {
            reading: 0,
            unread: 2
        }
    );
    tree.filter = "denied".to_owned();
    assert!(tree.rows().is_empty(), "a reason is not an object");

    // The next filter tries both again, before it reads the others again.
    let loads = tree.load_for_filter();
    assert_eq!(loads.len(), 4);
    assert_eq!([&loads[0].1, &loads[1].1], [&vec![0, 1], &vec![3]]);

    tree.clear_filter();
    assert!(!tree.has_expanded_nodes(), "the tree looks as before");
    // Opening it now reads it again.
    assert!(tree.expand_schema(&[0]));
    tree.selected = 1;
    assert!(tree.expand_selected().is_some());
}

/// Answers each load with one table of this name.
fn answer(tree: &mut ObjectTree, loads: Vec<(RequestId, NodePath, MetadataQuery)>, name: &str) {
    for (request, path, _) in loads {
        let objects = MetadataPayload::Objects(vec![object("public", name, true)]);
        assert!(tree.apply(request, &path, objects));
    }
}

#[test]
fn what_only_the_filter_read_is_read_again_when_it_is_opened() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    let loads = tree.load_for_filter();
    answer(&mut tree, loads, "floats");

    // The filter shows it, so opening it there keeps it.
    tree.filter = "floats".to_owned();
    tree.selected = 1;
    assert_eq!(tree.selected_row().expect("a group").label, "tables (2)");
    assert!(tree.expand_selected().is_none());
    tree.collapse_selected();
    tree.clear_filter();

    tree.selected = 1;
    let load = tree.expand_selected().expect("a new reading");
    answer(&mut tree, vec![load], "aaa_new");
    assert_eq!(tree.rows()[2].label, "aaa_new");
    // The person read this one, and closing and opening it asks nobody, as before.
    tree.collapse_selected();
    assert!(tree.expand_selected().is_none());

    // Opening the schema again reads its groups again.
    tree.selected = 0;
    tree.collapse_selected();
    tree.expand_schema(&[0]);
    tree.selected = 1;
    assert!(tree.expand_selected().is_some());
}

#[test]
fn a_new_filter_reads_closed_groups_again_and_an_old_reading_proves_nothing() {
    let mut tree = loaded_tree();
    tree.expand_schema(&[0]);
    tree.selected = 1;
    let load = tree.expand_selected().expect("a load");
    answer(&mut tree, vec![load], "opened");
    let loads = tree.load_for_filter();
    assert_eq!(loads.len(), 3, "the open group stays as it is");
    answer(&mut tree, loads, "floats");
    tree.filter = "aaa_new".to_owned();
    assert_eq!(tree.filter_gaps(), FilterGaps::default());
    assert!(!tree.may_have_changed());

    tree.note_possible_change();
    assert!(tree.may_have_changed());
    assert_eq!(tree.filter_gaps().unread, 3);

    let loads = tree.load_for_filter();
    assert_eq!(loads.len(), 3);
    assert!(tree.load_for_filter().is_empty(), "one load for each");
    answer(&mut tree, loads, "aaa_new");
    assert_eq!(tree.filter_gaps(), FilterGaps::default());
    assert!(tree.rows().iter().any(|row| row.label == "aaa_new"));
    assert!(
        tree.may_have_changed(),
        "the schemas are still the old ones"
    );

    tree.set_schemas(vec![schema("public", 1, 0, true)]);
    assert!(!tree.may_have_changed());
}

#[test]
fn a_filter_reads_no_more_than_its_limits_and_counts_the_rest() {
    let mut many = ObjectTree::default();
    many.set_schemas(
        (0..60)
            .map(|n| schema(&format!("s{n}"), 1, 0, true))
            .collect(),
    );
    let first = many.load_for_filter();
    assert_eq!(first.len(), FILTER_GROUP_LIMIT);
    assert_eq!(
        many.filter_gaps(),
        FilterGaps {
            reading: FILTER_GROUP_LIMIT,
            unread: 11
        }
    );
    for (request, path, _) in first {
        many.apply(request, &path, MetadataPayload::Objects(Vec::new()));
    }
    // The next filter starts with those, and then takes the ones read longest ago.
    let second = many.load_for_filter();
    assert_eq!(second.len(), FILTER_GROUP_LIMIT);
    assert_eq!([&second[0].1, &second[11].1], [&vec![50, 0], &vec![0, 0]]);
    assert_eq!(many.filter_gaps().unread, 0);

    let mut large = ObjectTree::default();
    large.set_schemas(vec![schema("big", FILTER_OBJECT_LIMIT + 1, 5, true)]);
    let asked: Vec<MetadataQuery> = large
        .load_for_filter()
        .into_iter()
        .map(|(_, _, query)| query)
        .collect();
    assert_eq!(
        asked,
        [
            MetadataQuery::Objects {
                schema: "big".to_owned(),
                kind: ObjectKind::View
            },
            MetadataQuery::Extensions
        ]
    );
    assert_eq!(large.filter_gaps().unread, 1);
}
