use super::*;

#[test]
fn table_key_formatting() {
    let key = TableKey::new("public", "users");
    assert_eq!(key.display(), "public.users");
    assert_eq!(key.qualified_sql(), "\"public\".\"users\"");

    let escaped = TableKey::new("my\"schema", "order\"items");
    assert_eq!(
        escaped.qualified_sql(),
        "\"my\"\"schema\".\"order\"\"items\""
    );
}

#[test]
fn topological_ordering_linear_chain() {
    let users = TableKey::new("public", "users");
    let orders = TableKey::new("public", "orders");
    let items = TableKey::new("public", "order_items");

    let tables = vec![items.clone(), orders.clone(), users.clone()];
    let edges = vec![
        ForeignKeyEdge {
            from: items.clone(),
            to: orders.clone(),
            constraint_name: "fk_items_orders".to_string(),
        },
        ForeignKeyEdge {
            from: orders.clone(),
            to: users.clone(),
            constraint_name: "fk_orders_users".to_string(),
        },
    ];

    let graph = DependencyGraph::build(&tables, &edges);
    let plan = graph.compute_sync_plan();

    assert!(!plan.has_cycles);
    assert!(plan.cyclic_tables.is_empty());

    // Insert order: users -> orders -> items
    let users_idx = plan.insert_order.iter().position(|k| k == &users).unwrap();
    let orders_idx = plan.insert_order.iter().position(|k| k == &orders).unwrap();
    let items_idx = plan.insert_order.iter().position(|k| k == &items).unwrap();
    assert!(
        users_idx < orders_idx,
        "users must be inserted before orders"
    );
    assert!(
        orders_idx < items_idx,
        "orders must be inserted before items"
    );

    // Truncate order: items -> orders -> users
    let users_trunc = plan
        .truncate_order
        .iter()
        .position(|k| k == &users)
        .unwrap();
    let orders_trunc = plan
        .truncate_order
        .iter()
        .position(|k| k == &orders)
        .unwrap();
    let items_trunc = plan
        .truncate_order
        .iter()
        .position(|k| k == &items)
        .unwrap();
    assert!(
        items_trunc < orders_trunc,
        "items must be truncated before orders"
    );
    assert!(
        orders_trunc < users_trunc,
        "orders must be truncated before users"
    );
}

#[test]
fn topological_ordering_diamond_graph() {
    let a = TableKey::new("public", "a");
    let b = TableKey::new("public", "b");
    let c = TableKey::new("public", "c");
    let d = TableKey::new("public", "d");

    let tables = vec![d.clone(), c.clone(), b.clone(), a.clone()];
    let edges = vec![
        ForeignKeyEdge {
            from: b.clone(),
            to: a.clone(),
            constraint_name: "fk_b_a".to_string(),
        },
        ForeignKeyEdge {
            from: c.clone(),
            to: a.clone(),
            constraint_name: "fk_c_a".to_string(),
        },
        ForeignKeyEdge {
            from: d.clone(),
            to: b.clone(),
            constraint_name: "fk_d_b".to_string(),
        },
        ForeignKeyEdge {
            from: d.clone(),
            to: c.clone(),
            constraint_name: "fk_d_c".to_string(),
        },
    ];

    let graph = DependencyGraph::build(&tables, &edges);
    let plan = graph.compute_sync_plan();

    assert!(!plan.has_cycles);
    let pos_a = plan.insert_order.iter().position(|k| k == &a).unwrap();
    let pos_b = plan.insert_order.iter().position(|k| k == &b).unwrap();
    let pos_c = plan.insert_order.iter().position(|k| k == &c).unwrap();
    let pos_d = plan.insert_order.iter().position(|k| k == &d).unwrap();

    assert!(pos_a < pos_b);
    assert!(pos_a < pos_c);
    assert!(pos_b < pos_d);
    assert!(pos_c < pos_d);
}

#[test]
fn self_referential_foreign_keys_do_not_block_topological_sort() {
    let emp = TableKey::new("public", "employees");
    let tables = vec![emp.clone()];
    let edges = vec![ForeignKeyEdge {
        from: emp.clone(),
        to: emp.clone(),
        constraint_name: "fk_manager".to_string(),
    }];

    let graph = DependencyGraph::build(&tables, &edges);
    let plan = graph.compute_sync_plan();

    assert!(!plan.has_cycles);
    assert_eq!(plan.insert_order, vec![emp]);
}

#[test]
fn circular_dependencies_detected() {
    let t1 = TableKey::new("public", "table_1");
    let t2 = TableKey::new("public", "table_2");

    let tables = vec![t1.clone(), t2.clone()];
    let edges = vec![
        ForeignKeyEdge {
            from: t1.clone(),
            to: t2.clone(),
            constraint_name: "fk_1_2".to_string(),
        },
        ForeignKeyEdge {
            from: t2.clone(),
            to: t1.clone(),
            constraint_name: "fk_2_1".to_string(),
        },
    ];

    let graph = DependencyGraph::build(&tables, &edges);
    let plan = graph.compute_sync_plan();

    assert!(plan.has_cycles);
    assert_eq!(plan.cyclic_tables.len(), 2);
    assert_eq!(plan.insert_order.len(), 2);
}

#[test]
fn format_helpers() {
    assert_eq!(truncate_str("short", 10).to_string(), "short");
    assert_eq!(
        truncate_str("very_long_string_that_exceeds", 10).to_string(),
        "very_lo..."
    );

    assert_eq!(format_bytes(500), "500 B");
    assert_eq!(format_bytes(2048), "2.00 KiB");
    assert_eq!(format_bytes(5 * 1024 * 1024), "5.00 MiB");
    assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GiB");
}

#[test]
fn sync_report_renderers() {
    let report = SyncReport {
        source_endpoint: "localhost:5432/source_db".to_string(),
        target_endpoint: "localhost:5432/target_db".to_string(),
        total_rows: 1500,
        total_bytes: 450000,
        total_duration_ms: 1250,
        has_cycles: false,
        table_progress: vec![SyncTableProgress {
            key: TableKey::new("public", "users"),
            status: SyncTableStatus::Completed,
            rows_copied: 1500,
            bytes_transferred: 450000,
            duration_ms: 1250,
            message: None,
        }],
        ..Default::default()
    };

    let table = report.render_table();
    assert!(table.contains("Ignatius Cross-Database Sync Pipeline"));
    assert!(table.contains("source_db"));
    assert!(table.contains("users"));
    assert!(table.contains("COMPLETED"));

    let plain = report.render_plain();
    assert_eq!(table, plain);

    let json = report.render_json();
    assert!(json.contains("\"total_rows\": 1500"));
    assert!(json.contains("\"Completed\""));

    let cyclic = SyncReport {
        has_cycles: true,
        ..report
    };
    assert!(
        cyclic
            .render_table()
            .contains("A transfer uses the destination's configured constraints.")
    );
}

#[test]
fn the_report_escapes_every_server_text() {
    crate::query::value::tests::assert_report_is_safe(|name| {
        SyncReport {
            source_endpoint: name("source"),
            target_endpoint: name("target"),
            table_progress: vec![SyncTableProgress {
                key: TableKey {
                    schema: name("s"),
                    table: name("t"),
                },
                status: SyncTableStatus::Completed,
                rows_copied: 1,
                bytes_transferred: 1,
                duration_ms: 1,
                message: None,
            }],
            triggers: vec![name("trigger")],
            sequences: vec![name("sequence")],
            ..Default::default()
        }
        .render_plain()
    });
}

#[test]
fn an_edge_never_adds_a_table_to_the_plan() {
    let orders = TableKey::new("public", "orders");
    let elsewhere = TableKey::new("other", "audit");
    let graph = DependencyGraph::build(
        std::slice::from_ref(&orders),
        &[ForeignKeyEdge {
            from: elsewhere,
            to: orders.clone(),
            constraint_name: "fk".to_owned(),
        }],
    );
    assert_eq!(graph.compute_sync_plan().insert_order, [orders]);
}

#[test]
fn a_dry_run_never_reads_as_a_finished_copy() {
    let report = SyncReport {
        dry_run: true,
        total_rows: 7,
        total_duration_ms: 1000,
        table_progress: vec![SyncTableProgress {
            key: TableKey::new("public", "users"),
            status: SyncTableStatus::DryRun,
            rows_copied: 7,
            bytes_transferred: 0,
            duration_ms: 1,
            message: None,
        }],
        ..Default::default()
    };
    let text = report.render_table();
    assert!(text.contains("Dry run: nothing was written."), "{text}");
    assert!(text.contains("DRY RUN"), "{text}");
    assert!(!text.contains("COMPLETED"), "{text}");
    assert!(!text.contains("rows/s"), "{text}");
}

#[test]
fn the_report_names_triggers_that_ran_and_sequences_left_behind() {
    let quiet = SyncReport::default().render_table();
    assert!(!quiet.contains("Notice"), "{quiet}");
    let text = SyncReport {
        triggers: vec!["audit on app.t".to_owned()],
        sequences: vec!["app.t_id_seq".to_owned()],
        ..Default::default()
    }
    .render_table();
    assert!(text.contains("rows can differ from the source: audit on app.t"));
    assert!(text.contains("sync does not advance sequences"));
    assert!(text.contains("app.t_id_seq"));
}

mod preflight {
    use crate::sync::TableKey;
    use crate::sync::preflight::*;

    fn column(name: &str, data_type: &str) -> ColumnShape {
        ColumnShape {
            name: name.to_owned(),
            data_type: data_type.to_owned(),
            type_identity: vec![Some(data_type.to_owned())],
            generated: None,
            holds_object_ids: false,
        }
    }

    fn table(columns: Vec<ColumnShape>) -> TableShape {
        TableShape {
            key: TableKey::new("app", "t"),
            relkind: Some("r".to_owned()),
            row_security: false,
            foreign_partition: false,
            triggers: Vec::new(),
            sequences: Vec::new(),
            columns,
        }
    }

    /// The refusal of one destination table, or an empty text.
    fn refused(from: &TableShape, to: &TableShape, allow_triggers: bool) -> String {
        let (from, to) = (std::slice::from_ref(from), std::slice::from_ref(to));
        check_destination(from, to, allow_triggers)
            .map_or_else(|error| error.render_plain(true), |()| String::new())
    }

    #[test]
    fn both_copies_name_the_source_columns_and_leave_generated_ones_out() {
        let mut total = column("total", "integer");
        total.generated = Some("(a * 2)".to_owned());
        let mut shape = table(vec![column("a", "integer"), total, column("B b", "text")]);
        let (from, to) = shape.copy_statements();
        assert_eq!(
            from,
            r#"COPY "app"."t" ("a", "B b") TO STDOUT (FORMAT BINARY)"#
        );
        assert_eq!(
            to,
            r#"COPY "app"."t" ("a", "B b") FROM STDIN (FORMAT BINARY)"#
        );
        assert_eq!(shape.own_rows_sql(), r#"ONLY "app"."t""#);

        shape.relkind = Some("p".to_owned());
        assert_eq!(
            shape.copy_statements().0,
            r#"COPY (SELECT "a", "B b" FROM "app"."t") TO STDOUT (FORMAT BINARY)"#
        );
        assert_eq!(shape.own_rows_sql(), r#""app"."t""#);

        let empty = table(Vec::new());
        assert_eq!(
            empty.copy_statements().0,
            r#"COPY "app"."t" TO STDOUT (FORMAT BINARY)"#
        );
    }

    #[test]
    fn only_the_order_of_the_columns_may_differ() {
        let source = table(vec![column("a", "integer"), column("b", "text")]);
        let same = table(vec![column("b", "text"), column("a", "integer")]);
        assert_eq!(refused(&source, &same, false), "");

        let mut missing = same.clone();
        missing.relkind = None;
        let mut view = same.clone();
        view.relkind = Some("v".to_owned());
        let mut foreign = same.clone();
        foreign.foreign_partition = true;
        let mut generated = same.clone();
        generated.columns[1].generated = Some("1".to_owned());
        let mut lookalike = same.clone();
        lookalike.columns[1].type_identity = vec![Some("schema other".to_owned())];
        for (other, reason) in [
            (missing, "app.t does not exist on the destination"),
            (view, "app.t is not a table on the destination"),
            (foreign, "outside its transaction"),
            (generated, "app.t.a is generated only on the destination"),
            (lookalike, "these are different types"),
            (
                table(vec![column("a", "bigint"), column("b", "text")]),
                "app.t.a is integer on the source and bigint on the destination",
            ),
            (
                table(vec![column("a", "integer")]),
                "app.t.b exists only on the source",
            ),
            (
                table(vec![
                    column("a", "integer"),
                    column("b", "text"),
                    column("c", "text"),
                ]),
                "app.t.c exists only on the destination",
            ),
        ] {
            let text = refused(&source, &other, true);
            assert!(text.contains(reason), "{reason}: {text}");
            assert!(text.contains("nothing was copied"), "{text}");
        }
    }

    #[test]
    fn a_generated_column_has_to_be_computed_the_same_way() {
        let with = |expression: &str| {
            let mut total = column("total", "integer");
            total.generated = Some(expression.to_owned());
            table(vec![total])
        };
        assert_eq!(refused(&with("(a * 2)"), &with("(a * 2)"), false), "");
        assert!(
            refused(&with("(a * 2)"), &with("(a * 3)"), false).contains("different expressions")
        );
        assert!(
            refused(&with("1"), &table(vec![column("total", "integer")]), false)
                .contains("generated only on the source")
        );
    }

    #[test]
    fn triggers_need_an_explicit_option_and_row_security_has_none() {
        let source = table(vec![column("a", "integer")]);
        let mut busy = source.clone();
        busy.triggers = vec!["audit".to_owned(), "stamp".to_owned()];
        let text = refused(&source, &busy, false);
        assert!(text.contains("audit on app.t; stamp on app.t"), "{text}");
        assert!(text.contains("--allow-triggers"), "{text}");
        assert_eq!(refused(&source, &busy, true), "");
        assert_eq!(triggers_of(&[busy]), ["audit on app.t", "stamp on app.t"]);

        let mut filtered = source.clone();
        filtered.row_security = true;
        assert!(
            refused(&source, &filtered, true).contains("row-level security on the destination")
        );
        let text = check_source(&[filtered]).unwrap_err().render_plain(false);
        assert!(text.contains("row-level security on the source"), "{text}");
        assert!(text.contains("app.t"), "{text}");
    }

    #[test]
    fn object_ids_of_another_server_are_refused() {
        let mut config = column("search_config", "regconfig");
        config.holds_object_ids = true;
        let text = check_source(&[table(vec![config])])
            .unwrap_err()
            .render_plain(false);
        assert!(text.contains("app.t.search_config is regconfig"), "{text}");
    }

    #[test]
    fn a_long_list_of_problems_is_cut_with_a_count() {
        let names = ["a", "b", "c", "d", "e", "f", "g"];
        let source = table(names.iter().map(|name| column(name, "text")).collect());
        let text = refused(&source, &table(Vec::new()), false);
        assert!(text.contains("app.t.e exists only"), "{text}");
        assert!(!text.contains("app.t.f"), "{text}");
        assert!(text.contains("and 2 more"), "{text}");
    }

    #[test]
    fn a_name_selects_exactly_one_table() {
        let known = [
            TableKey::new("a", "users"),
            TableKey::new("b", "orders"),
            TableKey::new("b", "users"),
            TableKey::new("b", "odd.name"),
        ];
        let select = |schema: Option<&str>, names: &[&str]| {
            let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            select_tables(&known, schema, &names)
        };
        assert_eq!(select(None, &[]).unwrap(), known);
        assert_eq!(select(Some("a"), &[]).unwrap(), known[..1]);
        assert_eq!(select(None, &["orders", "b.orders"]).unwrap(), known[1..2]);
        assert_eq!(select(Some("b"), &["users"]).unwrap(), known[2..3]);
        assert_eq!(select(None, &["b.odd.name"]).unwrap(), known[3..]);
        assert_eq!(select(None, &["b.\"odd.name\""]).unwrap(), known[3..]);

        assert_eq!(
            select(None, &["orders", "users"]),
            Err(SelectionError::Ambiguous(vec![
                known[0].clone(),
                known[2].clone()
            ]))
        );
        assert_eq!(
            select(None, &["Orders"]),
            Err(SelectionError::NoMatch {
                schema: None,
                table: "Orders".to_owned()
            })
        );
        assert_eq!(
            select(Some("a"), &["orders"]),
            Err(SelectionError::NoMatch {
                schema: Some("a".to_owned()),
                table: "orders".to_owned()
            })
        );
        assert_eq!(
            select(Some("nope"), &["users"]),
            Err(SelectionError::EmptySchema("nope".to_owned()))
        );
        for names in [&["b.users"][..], &["\"users"][..]] {
            assert!(matches!(
                select(Some("a"), names),
                Err(SelectionError::Unusable(_))
            ));
        }
    }
}

#[test]
fn a_table_below_a_cycle_comes_after_its_parents() {
    // `m` and `n` reference each other, and so do `x`, `y` and `z`, which are above
    // them. `a` is below both, `b` below `a`, and `r` is above everything.
    let table = |name: &str| TableKey::new("public", name);
    let names = ["a", "b", "m", "n", "r", "x", "y", "z"];
    let tables = names.map(table);
    let references = [
        ("a", "n"),
        ("b", "a"),
        ("m", "n"),
        ("n", "m"),
        ("m", "z"),
        ("x", "y"),
        ("y", "z"),
        ("z", "x"),
        ("x", "r"),
    ];
    let edges = references.map(|(from, to)| ForeignKeyEdge {
        from: table(from),
        to: table(to),
        constraint_name: format!("fk_{from}_{to}"),
    });
    let plan = DependencyGraph::build(&tables, &edges).compute_sync_plan();

    let order: Vec<&str> = plan
        .insert_order
        .iter()
        .map(|key| key.table.as_str())
        .collect();
    assert_eq!(order.len(), names.len(), "{order:?}");
    let place = |name: &str| order.iter().position(|other| *other == name).unwrap();
    for (child, parent) in [("a", "n"), ("b", "a"), ("m", "z"), ("n", "x"), ("x", "r")] {
        assert!(place(parent) < place(child), "{child} in {order:?}");
    }
    assert!(plan.has_cycles);
    assert_eq!(plan.cyclic_tables, ["m", "n", "x", "y", "z"].map(table));
}
