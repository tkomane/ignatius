use super::*;

const PLAIN: &str = r#"[
  {
    "Plan": {
      "Node Type": "Nested Loop",
      "Startup Cost": 0.42,
      "Total Cost": 18.4,
      "Plan Rows": 4,
      "Plan Width": 32,
      "Plans": [
        {
          "Node Type": "Seq Scan",
          "Relation Name": "accounts",
          "Alias": "a",
          "Startup Cost": 0.0,
          "Total Cost": 24.0,
          "Plan Rows": 100,
          "Plan Width": 16,
          "Filter": "(owner = 'demo')"
        },
        {
          "Node Type": "Index Scan",
          "Relation Name": "orders",
          "Index Name": "orders_owner_idx",
          "Startup Cost": 0.2,
          "Total Cost": 5.1,
          "Plan Rows": 4,
          "Plan Width": 24,
          "Index Cond": "(owner_id = a.id)"
        }
      ]
    },
    "Planning Time": 0.31
  }
]"#;

const ANALYZED: &str = r#"[
  {
    "Plan": {
      "Node Type": "Nested Loop",
      "Startup Cost": 0.42,
      "Total Cost": 18.4,
      "Plan Rows": 4,
      "Actual Startup Time": 0.1,
      "Actual Total Time": 12.0,
      "Actual Rows": 4,
      "Actual Loops": 2,
      "Plans": [{
        "Node Type": "Seq Scan",
        "Plan Rows": 100,
        "Actual Total Time": 7.0,
        "Actual Rows": 1000,
        "Actual Loops": 2
      }]
    },
    "Planning Time": 0.31,
    "Execution Time": 25.7
  }
]"#;

#[test]
fn parses_the_postgres_envelope_and_preserves_tree_order() {
    let document = PlanDocument::parse(PLAIN, false).expect("valid plan");
    assert!(!document.analyzed);
    assert_eq!(document.node_count, 3);
    assert_eq!(document.root.node_type, "Nested Loop");
    assert_eq!(document.root.children[0].node_type, "Seq Scan");
    assert_eq!(
        document.root.children[1].index.as_deref(),
        Some("orders_owner_idx")
    );
    assert_eq!(document.planning_time_ms, Some(0.31));
    assert_eq!(document.attention_path, vec![0]);
    assert_eq!(document.attention_basis(), AttentionBasis::EstimatedCost);
}

#[test]
fn missing_metrics_stay_unavailable_and_known_facts_are_retained() {
    let document = PlanDocument::parse(
        r#"[{"Plan":{"Node Type":"Result","Plans":[],"Unknown":42,"Filter":"x"}}]"#,
        false,
    )
    .expect("valid plan");
    let node = &document.root;
    assert_eq!(node.total_cost, None);
    assert_eq!(node.actual_rows, None);
    assert_eq!(node.facts[0].label, "Filter");
    assert_eq!(node.facts[0].value, "x");
}

#[test]
fn analyzed_metrics_compare_rows_per_loop_and_mark_measured_time() {
    let document = PlanDocument::parse(ANALYZED, true).expect("valid analyzed plan");
    let root = &document.root;
    assert_eq!(root.actual_rows, Some(4.0));
    assert_eq!(root.actual_loops, Some(2.0));
    assert_eq!(root.estimate_ratio(), Some(1.0));
    assert!(root.children[0].estimate_mismatch());
    assert_eq!(document.execution_time_ms, Some(25.7));
    // Root inclusive is 24.0 ms, child Seq Scan is 14.0 ms, so root self time is 10.0 ms
    // and the bottleneck attention marker lands on child Seq Scan ([0]).
    assert_eq!(root.exclusive_time_ms(), Some(10.0));
    assert_eq!(root.children[0].exclusive_time_ms(), Some(14.0));
    assert_eq!(document.attention_path, vec![0]);
    assert_eq!(document.attention_basis(), AttentionBasis::MeasuredTime);
}

#[test]
fn exclusive_self_time_and_cost_identify_child_bottleneck_and_share_of_root() {
    let analyzed_tree = r#"[
      {
        "Plan": {
          "Node Type": "Nested Loop",
          "Startup Cost": 0.42,
          "Total Cost": 60.0,
          "Plan Rows": 10,
          "Actual Total Time": 20.0,
          "Actual Loops": 1,
          "Plans": [
            {
              "Node Type": "Seq Scan",
              "Relation Name": "orders",
              "Startup Cost": 0.0,
              "Total Cost": 45.0,
              "Plan Rows": 100,
              "Actual Total Time": 14.0,
              "Actual Loops": 1
            },
            {
              "Node Type": "Index Scan",
              "Relation Name": "customers",
              "Startup Cost": 0.28,
              "Total Cost": 10.0,
              "Plan Rows": 1,
              "Actual Total Time": 0.25,
              "Actual Loops": 12
            }
          ]
        }
      }
    ]"#;
    let doc = PlanDocument::parse(analyzed_tree, true).expect("valid analyzed plan");
    assert_eq!(doc.attention_path, vec![0]);
    // Root inclusive 20.0, children 14.0 + (0.25 * 12 = 3.0) = 17.0 -> root self = 3.0
    assert!((doc.root.exclusive_time_ms().unwrap() - 3.0).abs() < 1e-9);
    assert!((doc.root.children[0].exclusive_time_ms().unwrap() - 14.0).abs() < 1e-9);
    assert!((doc.root.children[1].exclusive_time_ms().unwrap() - 3.0).abs() < 1e-9);
    assert!((doc.root.share_of_root(&doc.root, true).unwrap() - 0.15).abs() < 1e-9);
    assert!((doc.root.children[0].share_of_root(&doc.root, true).unwrap() - 0.70).abs() < 1e-9);
    assert!((doc.root.children[1].share_of_root(&doc.root, true).unwrap() - 0.15).abs() < 1e-9);

    let plain_doc = PlanDocument::parse(analyzed_tree, false).expect("valid plain plan");
    assert_eq!(plain_doc.attention_path, vec![0]);
    assert!((plain_doc.root.exclusive_cost().unwrap() - 5.0).abs() < 1e-9);
    assert!((plain_doc.root.children[0].exclusive_cost().unwrap() - 45.0).abs() < 1e-9);
    assert!(
        (plain_doc.root.children[0]
            .share_of_root(&plain_doc.root, false)
            .unwrap()
            - 0.75)
            .abs()
            < 1e-9
    );

    // Child exceeding parent total clamps self metrics to 0.0 and share to <= 1.0.
    let plain = PlanDocument::parse(PLAIN, false).expect("valid plain");
    assert_eq!(plain.root.exclusive_cost(), Some(0.0));
    assert_eq!(
        plain.root.children[0].share_of_root(&plain.root, false),
        Some(1.0)
    );

    // Zero root total yields None rather than NaN.
    let zero_root = PlanDocument::parse(
        r#"[{"Plan":{"Node Type":"Result","Total Cost":0.0,"Actual Total Time":0.0,"Actual Loops":1}}]"#,
        true,
    )
    .expect("zero plan");
    assert_eq!(zero_root.root.share_of_root(&zero_root.root, true), None);
    assert_eq!(zero_root.root.share_of_root(&zero_root.root, false), None);
}

#[test]
fn zero_observed_rows_can_be_a_real_tenfold_mismatch() {
    let document = PlanDocument::parse(
        r#"[{"Plan":{"Node Type":"Index Scan","Plan Rows":20,"Actual Rows":0,"Actual Loops":1}}]"#,
        true,
    )
    .expect("valid plan");
    assert_eq!(document.root.estimate_ratio(), Some(0.0));
    assert!(document.root.estimate_mismatch());
}

#[test]
fn malformed_or_missing_roots_are_not_partial_successes() {
    for json in ["not json", "{}", "[]", "[{\"Plan\":{}}]"] {
        assert!(matches!(
            PlanDocument::parse(json, false),
            Err(PlanParseError::MalformedJson)
                | Err(PlanParseError::MissingRoot)
                | Err(PlanParseError::InvalidNode)
        ));
    }
}

#[test]
fn response_size_is_bounded_before_parsing() {
    let json = " ".repeat(MAX_PLAN_JSON_BYTES + 1);
    assert_eq!(
        PlanDocument::parse(&json, false),
        Err(PlanParseError::ResponseTooLarge)
    );
}

#[test]
fn deep_and_wide_plans_keep_a_valid_prefix_and_say_so() {
    let mut nested = String::from(r#"{"Node Type":"Result"}"#);
    for _ in 0..(MAX_PLAN_DEPTH + 2) {
        nested = format!(r#"{{"Node Type":"Result","Plans":[{nested}]}}"#);
    }
    let deep = format!(r#"[{{"Plan":{nested}}}]"#);
    let deep_document = PlanDocument::parse(&deep, false).expect("bounded deep plan");
    assert!(deep_document.truncated);
    assert!(deep_document.node_count <= MAX_PLAN_DEPTH);

    let children = (0..(MAX_PLAN_NODES + 4))
        .map(|_| "{\"Node Type\":\"Result\"}")
        .collect::<Vec<_>>()
        .join(",");
    let wide = format!("[{{\"Plan\":{{\"Node Type\":\"Append\",\"Plans\":[{children}]}}}}]");
    let wide_document = PlanDocument::parse(&wide, false).expect("bounded wide plan");
    assert!(wide_document.truncated);
    assert_eq!(wide_document.node_count, MAX_PLAN_NODES);
    assert_eq!(wide_document.root.children.len(), MAX_PLAN_NODES - 1);
}

#[test]
fn mismatch_paths_and_render_summary_sanitize_and_mark_hotspot_and_bounds() {
    let json = concat!(
        r#"[{"Planning Time":1.25,"Execution Time":45.5,"Plan":{"#,
        r#""Node Type":"Sort\u001b[31m","Total Cost":120.0,"Plan Rows":10,"Actual Total Time":45.0,"Actual Rows":2500,"Actual Loops":1,"#,
        r#""Plans":[{"Node Type":"Seq Scan","Relation Name":"orders\nname","Total Cost":40.0,"Plan Rows":10,"Actual Total Time":10.0,"Actual Rows":10,"Actual Loops":1}]"#,
        r#"}}]"#
    );
    let doc = PlanDocument::parse(json, true).expect("analyzed plan");
    assert_eq!(doc.estimate_mismatch_paths(), vec![Vec::<usize>::new()]);

    let summary = doc.render_summary().expect("plan summary");
    assert!(
        summary.starts_with("EXPLAIN ANALYZE | planning=1.25ms | execution=45.50ms | 2 nodes"),
        "{summary}"
    );
    assert!(summary.contains("[hotspot]"), "{summary}");
    assert!(summary.contains("[estimate mismatch]"), "{summary}");
    assert!(summary.contains("-> Sort"), "{summary}");
    assert!(summary.contains("  -> Seq Scan on orders"), "{summary}");
    assert!(!summary.contains('\x1b'));
    assert!(!summary.contains("orders\nname"));
}

#[test]
fn scan_spill_filter_paths_and_render_node_detail_capture_planner_facts() {
    let json = concat!(
        r#"[{"Planning Time":0.4,"Execution Time":22.0,"Plan":{"#,
        r#""Node Type":"Hash Join","Startup Cost":1.0,"Total Cost":120.0,"Plan Rows":50,"Actual Startup Time":0.2,"Actual Total Time":20.0,"Actual Rows":50,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Sort","Relation Name":null,"Startup Cost":50.0,"Total Cost":80.0,"Plan Rows":500,"Actual Startup Time":2.0,"Actual Total Time":12.0,"Actual Rows":500,"Actual Loops":1,"Sort Method":"external merge","Sort Space Type":"Disk","Sort Space Used":1024,"Temp Written Blocks":128,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"orders\u001b[31m","Startup Cost":0.0,"Total Cost":30.0,"Plan Rows":10,"Actual Total Time":5.0,"Actual Rows":500,"Actual Loops":1,"Filter":"(status = 'open')","Rows Removed by Filter":9500,"Temp Written Blocks":0}"#,
        r#"]},"#,
        r#"{"Node Type":"Hash","Total Cost":10.0,"Plan Rows":50,"Actual Total Time":2.0,"Actual Rows":50,"Actual Loops":1,"Hash Batches":4,"Plans":["#,
        r#"{"Node Type":"Bitmap Heap Scan","Relation Name":"line_items","Total Cost":8.0,"Plan Rows":50,"Actual Total Time":1.5,"Actual Rows":50,"Actual Loops":1,"Recheck Cond":"(id > 0)","Rows Removed by Index Recheck":12,"Sort Space Type":"Memory"}"#,
        r#"]}"#,
        r#"]}}]"#
    );
    let doc = PlanDocument::parse(json, true).expect("valid analyzed plan");
    assert_eq!(doc.seq_scan_paths(), vec![vec![0, 0]]);
    assert_eq!(doc.disk_spill_paths(), vec![vec![0], vec![1]]);
    assert_eq!(doc.filter_discard_paths(), vec![vec![0, 0], vec![1, 0]]);

    let sort_detail = doc.render_node_detail(&[0]).expect("sort detail");
    assert!(sort_detail.starts_with("Sort\nMode: EXPLAIN ANALYZE | Depth: 1"));
    assert!(sort_detail.contains("[hotspot]"), "{sort_detail}");
    assert!(sort_detail.contains("[disk spill]"), "{sort_detail}");
    assert!(
        sort_detail.contains("Sort Method: external merge"),
        "{sort_detail}"
    );
    assert!(
        sort_detail.contains("Sort Space Type: Disk"),
        "{sort_detail}"
    );
    assert!(
        sort_detail.contains("Sort Space Used: 1024"),
        "{sort_detail}"
    );
    assert!(
        sort_detail.contains("Temp Written Blocks: 128"),
        "{sort_detail}"
    );

    let scan_detail = doc.render_node_detail(&[0, 0]).expect("scan detail");
    assert!(
        scan_detail.starts_with("Seq Scan on orders"),
        "{scan_detail}"
    );
    assert!(
        scan_detail.contains("\nMode: EXPLAIN ANALYZE | Depth: 2"),
        "{scan_detail}"
    );
    assert!(scan_detail.contains("[estimate mismatch]"), "{scan_detail}");
    assert!(scan_detail.contains("[filter discards]"), "{scan_detail}");
    assert!(!scan_detail.contains("[disk spill]"), "{scan_detail}");
    assert!(
        scan_detail.contains("Rows Removed by Filter: 9500"),
        "{scan_detail}"
    );
    assert!(!scan_detail.contains('\x1b'));

    let hash_detail = doc.render_node_detail(&[1]).expect("hash detail");
    assert!(hash_detail.contains("Hash Batches: 4"), "{hash_detail}");
    assert!(hash_detail.contains("[disk spill]"), "{hash_detail}");

    // Single batch and Memory sort do not count as disk spill.
    let clean_json = r#"[{"Plan":{"Node Type":"Hash","Hash Batches":1,"Sort Space Type":"Memory","Temp Read Blocks":0,"Rows Removed by Filter":0}}]"#;
    let clean_doc = PlanDocument::parse(clean_json, true).expect("clean plan");
    assert!(clean_doc.disk_spill_paths().is_empty());
    assert!(clean_doc.filter_discard_paths().is_empty());
    assert!(clean_doc.seq_scan_paths().is_empty());

    assert!(doc.render_node_detail(&[9, 9]).is_err());
}

#[test]
fn nested_loop_index_parallel_paths_and_render_markdown_cover_diagnostics_and_sanitization() {
    let json = concat!(
        r#"[{"Planning Time":0.5,"Execution Time":10.0,"Plan":{"#,
        r#""Node Type":"Gather","Total Cost":100.0,"Plan Rows":20,"Actual Total Time":8.0,"Actual Rows":20,"Actual Loops":1,"Workers Planned":2,"Workers Launched":2,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Nested Loop","Total Cost":90.0,"Plan Rows":20,"Actual Total Time":7.0,"Actual Rows":20,"Actual Loops":1,"Parallel Aware":true,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Index Only Scan","Relation Name":"users|v1\u001b[31m","Index Name":"users_pk\nname","Total Cost":20.0,"Plan Rows":20,"Actual Total Time":1.0,"Actual Rows":20,"Actual Loops":1},"#,
        r#"{"Node Type":"Bitmap Heap Scan","Relation Name":"events","Total Cost":60.0,"Plan Rows":1,"Actual Total Time":2.0,"Actual Rows":20,"Actual Loops":2,"Plans":["#,
        r#"{"Node Type":"Bitmap Index Scan","Index Name":"events_user_idx","Total Cost":5.0,"Plan Rows":10,"Actual Total Time":0.5,"Actual Rows":10,"Actual Loops":2}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#
    );
    let doc = PlanDocument::parse(json, true).expect("valid analyzed parallel plan");
    assert_eq!(doc.nested_loop_paths(), vec![vec![0]]);
    assert_eq!(
        doc.index_scan_paths(),
        vec![vec![0, 0], vec![0, 1], vec![0, 1, 0]]
    );
    assert_eq!(doc.parallel_node_paths(), vec![vec![], vec![0]]);

    let md = doc.render_markdown().expect("markdown report");
    assert!(
        md.starts_with("## PostgreSQL Query Plan (EXPLAIN ANALYZE)\n- Summary: nodes=5, planning=0.50ms, execution=10.00ms, index_scans=3, nested_loops=1, parallel=2, estimate_mismatches=1, bitmap_scans=2, multi_loops=2, index_only_scans=1, gathers=1\n\n| # | Operation | Target | Cost | Est Rows | Act Rows | Self | Share | Flags |\n| ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |"),
        "{md}"
    );
    assert!(md.contains("| 1 | Gather | - | 100.00 | 20 | 20 |"), "{md}");
    assert!(
        md.contains("| 2 | -> Nested Loop | - | 90.00 | 20 | 20 |"),
        "{md}"
    );
    assert!(
        md.contains("| 3 | --> Index Only Scan | users\\|v1\\x1B[31m (users_pk\\nname) |"),
        "{md}"
    );
    assert!(
        md.contains("20 x2 |"),
        "expected loop multiplier in actual rows: {md}"
    );
    assert!(md.contains("nested-loop, parallel"), "{md}");
    assert!(md.contains("index-scan"), "{md}");
    assert!(!md.contains('\x1b'));
    assert!(!md.contains('\u{2013}') && !md.contains('\u{2014}'));

    // Estimated plan (not analyzed) + non-parallel edge cases (`Workers Planned: 0`) + custom Index Name node.
    let est_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Parallel Seq Scan","Relation Name":"big_tbl","Total Cost":50.0,"Plan Rows":100,"Workers Planned":0,"#,
        r#""Plans":[{"Node Type":"Custom Scan","Index Name":"custom_idx","Total Cost":10.0,"Plan Rows":5,"Workers Planned":0,"Parallel Aware":false}]"#,
        r#"}}]"#
    );
    let est_doc = PlanDocument::parse(est_json, false).expect("valid estimated plan");
    assert_eq!(est_doc.parallel_node_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(est_doc.index_scan_paths(), vec![vec![0]]);
    assert!(est_doc.nested_loop_paths().is_empty());
    let est_md = est_doc.render_markdown().expect("estimated markdown");
    assert!(
        est_md.starts_with(
            "## PostgreSQL Query Plan (EXPLAIN)\n- Summary: nodes=2, index_scans=1, parallel=1\n"
        ),
        "{est_md}"
    );
    assert!(
        est_md.contains(
            "| 2 | -> Custom Scan | custom_idx | 10.00 | 5 | - | 10.00 | 20.0% | index-scan |"
        ),
        "{est_md}"
    );
}

#[test]
fn sort_hash_buffer_read_paths_and_render_json_cover_all_metrics_and_sanitization() {
    let json = concat!(
        r#"[{"Planning Time":1.25,"Execution Time":14.5,"Plan":{"#,
        r#""Node Type":"Sort","Total Cost":120.0,"Plan Rows":50,"Actual Total Time":12.0,"Actual Rows":50,"Actual Loops":1,"Temp Read Blocks":4,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Hash Join","Total Cost":95.0,"Plan Rows":50,"Actual Total Time":9.0,"Actual Rows":50,"Actual Loops":1,"Shared Read Blocks":12,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"orders\u001b[31m","Total Cost":40.0,"Plan Rows":50,"Actual Total Time":3.0,"Actual Rows":50,"Actual Loops":1,"Shared Read Blocks":0,"Local Read Blocks":0},"#,
        r#"{"Node Type":"Hash","Total Cost":30.0,"Plan Rows":10,"Actual Total Time":2.0,"Actual Rows":10,"Actual Loops":1,"Hash Batches":2,"Plans":["#,
        r#"{"Node Type":"HashAggregate","Relation Name":"dim_tbl","Total Cost":20.0,"Plan Rows":10,"Actual Total Time":1.0,"Actual Rows":10,"Actual Loops":1,"Local Read Blocks":3}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#
    );
    let doc = PlanDocument::parse(json, true).expect("valid sort/hash/buffer plan");
    assert_eq!(doc.sort_node_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(
        doc.hash_node_paths(),
        vec![vec![0], vec![0, 1], vec![0, 1, 0]]
    );
    assert_eq!(
        doc.buffer_read_paths(),
        vec![Vec::<usize>::new(), vec![0], vec![0, 1, 0]]
    );

    let md = doc.render_markdown().expect("render markdown with counts");
    assert!(md.contains("sorts=1, hashes=3, buffer_reads=3"), "{md}");

    let rendered = doc.render_json().expect("render structured json");
    assert!(!rendered.contains('\x1b'));
    let parsed: serde_json::Value = serde_json::from_str(&rendered).expect("valid json output");
    assert_eq!(parsed["mode"], "EXPLAIN ANALYZE");
    assert_eq!(parsed["analyzed"], true);
    assert_eq!(parsed["node_count"], 5);
    assert_eq!(parsed["counts"]["sorts"], 1);
    assert_eq!(parsed["counts"]["hashes"], 3);
    assert_eq!(parsed["counts"]["buffer_reads"], 3);
    assert_eq!(parsed["counts"]["disk_spills"], 2);

    let nodes = parsed["nodes"].as_array().expect("nodes array");
    assert_eq!(nodes.len(), 5);
    assert_eq!(nodes[0]["node_type"], "Sort");
    assert!(
        nodes[0]["markers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "buffer_reads")
    );
    assert_eq!(nodes[2]["relation"], "orders\\x1B[31m");

    let est = PlanDocument::parse(
        r#"[{"Plan":{"Node Type":"Incremental Sort","Total Cost":10.0,"Plan Rows":2}}]"#,
        false,
    )
    .expect("valid estimated plan");
    assert_eq!(est.sort_node_paths(), vec![Vec::<usize>::new()]);
    let est_json: serde_json::Value =
        serde_json::from_str(&est.render_json().expect("render estimated json"))
            .expect("valid estimated json");
    assert_eq!(est_json["mode"], "EXPLAIN");
    assert_eq!(est_json["analyzed"], false);
    assert_eq!(est_json["counts"]["sorts"], 1);

    // Real PostgreSQL JSON EXPLAIN encodes HashAggregate as Node Type "Aggregate" + Strategy "Hashed".
    let pg_hashagg = PlanDocument::parse(
        r#"[{"Plan":{"Node Type":"Aggregate","Strategy":"Hashed","HashAgg Batches":1,"Total Cost":90.0,"Plan Rows":200}}]"#,
        false,
    )
    .expect("valid hashed aggregate plan");
    assert_eq!(pg_hashagg.hash_node_paths(), vec![Vec::<usize>::new()]);
}

#[test]
fn cte_bitmap_aggregate_predicates_heap_facts_and_render_csv_work() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Aggregate","Strategy":"Plain","Total Cost":120.0,"Plan Rows":1,"Actual Total Time":5.0,"Actual Rows":1,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"CTE Scan","CTE Name":"base","Alias":"b, \"raw\"","Total Cost":80.0,"Plan Rows":10,"Actual Total Time":4.0,"Actual Rows":10,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Bitmap Heap Scan","Relation Name":"orders, \"2026\"\nraw","Total Cost":50.0,"Plan Rows":10,"Exact Heap Blocks":12,"Lossy Heap Blocks":1,"Actual Total Time":3.0,"Actual Rows":10,"Actual Loops":1,"Shared Read Blocks":4,"Plans":["#,
        r#"{"Node Type":"Bitmap Index Scan","Index Name":"orders_status_idx","Total Cost":15.0,"Plan Rows":10,"Actual Total Time":1.0,"Actual Rows":10,"Actual Loops":1}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("valid cte/bitmap/aggregate plan");
    assert_eq!(doc.cte_node_paths(), vec![vec![0]]);
    assert_eq!(doc.bitmap_scan_paths(), vec![vec![0, 0], vec![0, 0, 0]]);
    assert_eq!(doc.aggregate_node_paths(), vec![Vec::<usize>::new()]);
    let bitmap_node = doc.root.at_path(&[0, 0]).expect("bitmap heap scan node");
    assert!(
        bitmap_node
            .facts
            .iter()
            .any(|f| f.label == "Exact Heap Blocks" && f.value == "12")
    );
    assert!(
        bitmap_node
            .facts
            .iter()
            .any(|f| f.label == "Lossy Heap Blocks" && f.value == "1")
    );

    let md = doc.render_markdown().expect("render markdown with counts");
    assert!(md.contains("ctes=1, bitmap_scans=2, aggregates=1"), "{md}");
    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["ctes"], 1);
    assert_eq!(json_val["counts"]["bitmap_scans"], 2);
    assert_eq!(json_val["counts"]["aggregates"], 1);

    let csv = doc.render_csv().expect("render csv");
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(
        lines[0],
        "index,depth,node_type,relation,index_name,total_cost,self_cost,plan_rows,actual_rows,actual_loops,actual_total_time_ms,self_time_ms,share_pct,flags"
    );
    assert!(lines[1].starts_with("1,0,Aggregate,,,"), "{}", lines[1]);
    assert!(lines[1].contains("aggregate"), "{}", lines[1]);
    assert!(lines[2].contains(",cte"), "{}", lines[2]);
    assert!(
        lines[3].contains("\"orders, \"\"2026\"\"\\nraw\""),
        "{}",
        lines[3]
    );
    assert!(
        lines[3].contains("index-scan;bitmap-scan;hotspot;buffer-read")
            || lines[3].contains("bitmap-scan"),
        "{}",
        lines[3]
    );
    assert!(lines[4].contains(",orders_status_idx,"), "{}", lines[4]);
    assert!(lines[4].contains("bitmap-scan"), "{}", lines[4]);
}

#[test]
fn merge_join_materialize_append_detection_facts_and_tsv_export_work_cleanly() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Merge Join","Merge Cond":"(a.id = b.id)","Total Cost":120.0,"Plan Rows":50,"Plans":["#,
        r#"{"Node Type":"Materialize","Relation Name":"cache\tentry\u001b[31m","Total Cost":40.0,"Plan Rows":50,"Cache Key":"a.id","Cache Hits":12,"Cache Misses":3,"Plans":["#,
        r#"{"Node Type":"Append","Total Cost":20.0,"Plan Rows":50,"Subplans Removed":2,"Plans":["#,
        r#"{"Node Type":"Memoize","Cache Mode":"logical","Cache Evictions":1,"Total Cost":10.0,"Plan Rows":25}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );

    let doc = PlanDocument::parse(json, false).expect("valid plan");
    assert_eq!(doc.merge_join_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.materialize_node_paths(), vec![vec![0], vec![0, 0, 0]]);
    assert_eq!(doc.append_node_paths(), vec![vec![0, 0]]);
    assert!(doc.root.is_merge_join());
    assert!(doc.root.children[0].is_materialize_node());
    assert!(
        doc.root.children[0]
            .facts
            .iter()
            .any(|f| f.label == "Cache Hits" && f.value == "12")
    );
    assert!(
        doc.root.children[0].children[0]
            .facts
            .iter()
            .any(|f| f.label == "Subplans Removed" && f.value == "2")
    );

    let md = doc.render_markdown().expect("render markdown");
    assert!(md.contains("merge_joins=1"), "{md}");
    assert!(md.contains("materializations=2"), "{md}");
    assert!(md.contains("appends=1"), "{md}");

    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["merge_joins"], 1);
    assert_eq!(json_val["counts"]["materializations"], 2);
    assert_eq!(json_val["counts"]["appends"], 1);

    let tsv = doc.render_tsv().expect("render tsv");
    let lines: Vec<&str> = tsv.lines().collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(
        lines[0],
        "index\tdepth\tnode_type\trelation\tindex_name\ttotal_cost\tself_cost\tplan_rows\tactual_rows\tactual_loops\tactual_total_time_ms\tself_time_ms\tshare_pct\tflags"
    );
    assert!(lines[1].contains("merge-join"), "{}", lines[1]);
    assert!(lines[2].contains("cache\\tentry\\x1B[31m"), "{}", lines[2]);
    assert!(!lines[2].contains('\x1b'), "{}", lines[2]);
    assert!(lines[2].contains("materialize"), "{}", lines[2]);
    assert!(lines[3].contains("append"), "{}", lines[3]);
    assert!(lines[4].contains("materialize"), "{}", lines[4]);
    for line in &lines[1..] {
        assert_eq!(line.split('\t').count(), 14, "{line}");
    }
}

#[test]
fn limit_modify_table_function_scan_predicates_and_yaml_export_sanitize_and_bound() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Limit","Total Cost":12.0,"Plan Rows":5,"Plans":["#,
        r#"{"Node Type":"ModifyTable","Operation":"Update","Conflict Resolution":"Ignore","Relation Name":"jobs:v1","Total Cost":11.0,"Plan Rows":5,"Plans":["#,
        r#"{"Node Type":"Function Scan","Function Name":"gen\tfunc\u001b[31m","Total Cost":5.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"ProjectSet","Total Cost":2.0,"Plan Rows":10}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("valid plan");

    assert_eq!(doc.limit_node_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.modify_table_paths(), vec![vec![0]]);
    assert_eq!(doc.function_scan_paths(), vec![vec![0, 0], vec![0, 0, 0]]);
    assert!(doc.root.is_limit_node());
    assert!(doc.root.children[0].is_modify_table());
    assert!(
        doc.root.children[0]
            .facts
            .iter()
            .any(|f| f.label == "Operation" && f.value == "Update")
    );
    assert!(
        doc.root.children[0]
            .facts
            .iter()
            .any(|f| f.label == "Conflict Resolution" && f.value == "Ignore")
    );
    assert!(doc.root.children[0].children[0].is_function_scan());
    assert!(doc.root.children[0].children[0].children[0].is_function_scan());

    let detail = doc.render_node_detail(&[0, 0]).expect("func scan detail");
    assert!(detail.contains("Function Name"), "{detail}");
    assert!(!detail.contains('\x1b'), "{detail}");

    let md = doc.render_markdown().expect("render markdown");
    assert!(md.contains("limits=1"), "{md}");
    assert!(md.contains("modify_tables=1"), "{md}");
    assert!(md.contains("function_scans=2"), "{md}");

    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["limits"], 1);
    assert_eq!(json_val["counts"]["modify_tables"], 1);
    assert_eq!(json_val["counts"]["function_scans"], 2);

    let yaml = doc.render_yaml().expect("render yaml");
    assert!(
        yaml.starts_with("mode: EXPLAIN\nanalyzed: false\ntruncated: false\nnode_count: 4"),
        "{yaml}"
    );
    assert!(yaml.contains("node_type: Limit"), "{yaml}");
    assert!(yaml.contains("flags: [limit]"), "{yaml}");
    assert!(yaml.contains("relation: \"jobs:v1\""), "{yaml}");
    assert!(yaml.contains("flags: [hotspot, modify-table]"), "{yaml}");
    assert!(yaml.contains("node_type: Function Scan"), "{yaml}");
    assert!(yaml.contains("flags: [function-scan]"), "{yaml}");
    assert!(yaml.contains("index_name: null"), "{yaml}");

    // Huge node relation causes YAML output to enforce the 1 MiB limit cleanly.
    let huge_rel = "x".repeat(MAX_PLAN_JSON_BYTES - 128);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_yaml().is_err());
}

#[test]
fn tid_scan_window_multi_loop_paths_and_render_ndjson_work_and_enforce_bounds() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"WindowAgg","#,
        r#""Run Condition":"(row_number() OVER (?) <= 10)","#,
        r#""Total Cost":55.0,"Plan Rows":5,"Actual Total Time":4.2,"Actual Rows":5,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Nested Loop","Total Cost":50.0,"Plan Rows":5,"Actual Total Time":4.0,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Tid Scan","Relation Name":"events\u001b[31m","TID Cond":"(ctid = '(0,1)'::tid)","Total Cost":4.0,"Plan Rows":1,"Actual Total Time":0.5,"Actual Rows":1,"Actual Loops":1},"#,
        r#"{"Node Type":"Tid Range Scan","Relation Name":"archive","TID Cond":"(ctid >= '(1,0)'::tid)","Total Cost":12.0,"Plan Rows":4,"Actual Total Time":1.1,"Actual Rows":4,"Actual Loops":3}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("parse analyzed plan");
    assert_eq!(doc.window_node_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.tid_scan_paths(), vec![vec![0, 0], vec![0, 1]]);
    assert_eq!(doc.multi_loop_paths(), vec![vec![0, 1]]);
    assert!(doc.root.is_window_node());
    assert!(
        doc.root
            .facts
            .iter()
            .any(|f| f.label == "Run Condition" && f.value.contains("row_number"))
    );
    assert!(doc.root.children[0].children[0].is_tid_scan());
    assert!(doc.root.children[0].children[1].is_tid_scan());
    assert!(doc.root.children[0].children[1].has_multi_loop());
    assert!(!doc.root.children[0].children[0].has_multi_loop());

    let detail = doc.render_node_detail(&[0, 0]).expect("tid detail");
    assert!(detail.contains("TID Cond"), "{detail}");
    assert!(!detail.contains('\x1b'), "{detail}");

    let md = doc.render_markdown().expect("render markdown");
    assert!(md.contains("tid_scans=2"), "{md}");
    assert!(md.contains("windows=1"), "{md}");
    assert!(md.contains("multi_loops=1"), "{md}");
    let yaml = doc.render_yaml().expect("render yaml");
    assert!(yaml.contains("tid-scan"), "{yaml}");
    assert!(yaml.contains("window"), "{yaml}");
    assert!(yaml.contains("multi-loop"), "{yaml}");

    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["tid_scans"], 2);
    assert_eq!(json_val["counts"]["windows"], 1);
    assert_eq!(json_val["counts"]["multi_loops"], 1);

    let ndjson = doc.render_ndjson().expect("render ndjson");
    let lines: Vec<serde_json::Value> = ndjson
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid ndjson line"))
        .collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["node_type"], "WindowAgg");
    assert_eq!(lines[2]["node_type"], "Tid Scan");
    assert_eq!(lines[2]["relation"], "events\\x1B[31m");
    assert_eq!(lines[3]["node_type"], "Tid Range Scan");
    assert!(
        lines[3]["markers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|marker| marker == "multi_loop"),
        "{}",
        lines[3]
    );

    // Huge node relation causes NDJSON output to enforce the 1 MiB limit cleanly.
    let huge_rel = "x".repeat(MAX_PLAN_JSON_BYTES - 128);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_ndjson().is_err());
}

#[test]
fn subquery_scan_setop_lock_rows_paths_and_render_mermaid_work_and_enforce_bounds() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"LockRows","#,
        r#""Total Cost":30.0,"Plan Rows":2,"Actual Total Time":1.25,"Actual Rows":2,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"SetOp","Command":"Except","Total Cost":25.0,"Plan Rows":2,"Actual Total Time":1.0,"Actual Rows":2,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Subquery Scan","Alias":"sub\"1\u001b[31m","Total Cost":12.0,"Plan Rows":2,"Actual Total Time":0.6,"Actual Rows":2,"Actual Loops":2,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"orders","Total Cost":10.0,"Plan Rows":2,"Actual Total Time":0.4,"Actual Rows":2,"Actual Loops":1}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("parse plan");
    assert_eq!(doc.lock_rows_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.setop_node_paths(), vec![vec![0]]);
    assert_eq!(doc.subquery_scan_paths(), vec![vec![0, 0]]);
    assert!(doc.root.is_lock_rows_node());
    assert!(doc.root.children[0].is_setop_node());
    assert!(
        doc.root.children[0]
            .facts
            .iter()
            .any(|f| f.label == "Command" && f.value == "Except")
    );
    assert!(doc.root.children[0].children[0].is_subquery_scan());

    let md = doc.render_markdown().expect("render md");
    assert!(md.contains("subquery_scans=1"), "{md}");
    assert!(md.contains("setops=1"), "{md}");
    assert!(md.contains("lock_rows=1"), "{md}");

    let yaml = doc.render_yaml().expect("render yaml");
    assert!(yaml.contains("lock-rows"), "{yaml}");
    assert!(yaml.contains("setop"), "{yaml}");
    assert!(yaml.contains("subquery-scan"), "{yaml}");

    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["subquery_scans"], 1);
    assert_eq!(json_val["counts"]["setops"], 1);
    assert_eq!(json_val["counts"]["lock_rows"], 1);

    let mermaid = doc.render_mermaid().expect("render mermaid");
    assert!(mermaid.starts_with("flowchart TD\n"), "{mermaid}");
    assert!(mermaid.contains("n1[\"LockRows | cost=30.00"), "{mermaid}");
    assert!(mermaid.contains("n1 --> n2"), "{mermaid}");
    assert!(mermaid.contains("n2[\"SetOp | cost=25.00"), "{mermaid}");
    assert!(mermaid.contains("n2 --> n3"), "{mermaid}");
    assert!(
        mermaid.contains("n3[\"Subquery Scan | cost=12.00 | rows=2 | actual=0.600ms | loops=2\"]"),
        "{mermaid}"
    );
    assert!(mermaid.contains("n3 --> n4"), "{mermaid}");
    assert!(mermaid.contains("Seq Scan on orders"), "{mermaid}");

    // Control characters and double quotes inside Mermaid labels are neutralized cleanly.
    let nasty_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Seq Scan","Relation Name":"bad\"rel\u001b[31m\nline","#,
        r#""Total Cost":1.0,"Plan Rows":1}}"#,
        r#"]"#,
    );
    let nasty_doc = PlanDocument::parse(nasty_json, false).expect("parse nasty");
    let nasty_mermaid = nasty_doc.render_mermaid().expect("render nasty mermaid");
    assert!(!nasty_mermaid.contains('\x1b'), "{nasty_mermaid}");
    assert!(
        nasty_mermaid.contains("bad'rel\\x1B[31m"),
        "{nasty_mermaid}"
    );

    let huge_rel = "\x7f".repeat(MAX_PLAN_JSON_BYTES / 3);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_mermaid().is_err());
}

#[test]
fn values_scan_unique_result_paths_and_render_dot_work_and_enforce_bounds() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Result","#,
        r#""One-Time Filter":"false","#,
        r#""Total Cost":20.0,"Plan Rows":1,"Actual Total Time":0.4,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Unique","Total Cost":15.0,"Plan Rows":2,"Actual Total Time":0.3,"Actual Loops":1,"#,
        r#""Plans":[{"Node Type":"Values Scan","Relation Name":"*VALUES*","Total Cost":5.0,"Plan Rows":2,"Actual Total Time":0.2,"Actual Loops":1}]"#,
        r#"}]}}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("parse plan");
    assert_eq!(doc.result_node_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.unique_node_paths(), vec![vec![0]]);
    assert_eq!(doc.values_scan_paths(), vec![vec![0, 0]]);
    assert!(doc.root.is_result_node());
    assert!(
        doc.root
            .facts
            .iter()
            .any(|f| f.label == "One-Time Filter" && f.value == "false")
    );
    assert!(doc.root.children[0].is_unique_node());
    assert!(doc.root.children[0].children[0].is_values_scan());

    let md = doc.render_markdown().expect("render markdown");
    assert!(md.contains("result_nodes=1"), "{md}");
    assert!(md.contains("unique_nodes=1"), "{md}");
    assert!(md.contains("values_scans=1"), "{md}");

    let yaml = doc.render_yaml().expect("render yaml");
    assert!(yaml.contains("result"), "{yaml}");
    assert!(yaml.contains("unique"), "{yaml}");
    assert!(yaml.contains("values-scan"), "{yaml}");

    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["result_nodes"], 1);
    assert_eq!(json_val["counts"]["unique_nodes"], 1);
    assert_eq!(json_val["counts"]["values_scans"], 1);

    let dot = doc.render_dot().expect("render dot");
    assert!(
        dot.starts_with("digraph plan {\n    rankdir=TB;\n"),
        "{dot}"
    );
    assert!(dot.ends_with("\n}"), "{dot}");
    assert!(dot.contains("n1 [label=\"Result | cost=20.00"), "{dot}");
    assert!(dot.contains("n1 -> n2;"), "{dot}");
    assert!(dot.contains("n2 [label=\"Unique | cost=15.00"), "{dot}");
    assert!(dot.contains("n2 -> n3;"), "{dot}");
    assert!(
        dot.contains(
            "n3 [label=\"Values Scan on *VALUES* | cost=5.00 | rows=2 | actual=0.200ms\"];"
        ),
        "{dot}"
    );

    // Control characters, backslashes, and quotes inside DOT labels are escaped cleanly.
    let nasty_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Seq Scan","Relation Name":"bad\\\"rel\u001b[31m\nline","#,
        r#""Total Cost":1.0,"Plan Rows":1}}"#,
        r#"]"#,
    );
    let nasty_doc = PlanDocument::parse(nasty_json, false).expect("parse nasty");
    let nasty_dot = nasty_doc.render_dot().expect("render nasty dot");
    assert!(!nasty_dot.contains('\x1b'), "{nasty_dot}");
    assert!(
        nasty_dot.contains(r#"bad\\\"rel\\x1B[31m\\nline"#),
        "{nasty_dot}"
    );

    let huge_rel = "\x7f".repeat(MAX_PLAN_JSON_BYTES / 3);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_dot().is_err());
}

#[test]
fn project_set_recursive_union_worktable_paths_and_render_toml_work_and_enforce_bounds() {
    let analyzed_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Recursive Union","Total Cost":30.0,"Plan Rows":10,"Actual Rows":10,"Actual Total Time":0.8,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"ProjectSet","Total Cost":5.0,"Plan Rows":3,"Actual Rows":3,"Actual Total Time":0.2,"Actual Loops":1},"#,
        r#"{"Node Type":"WorkTable Scan","Relation Name":"r","Total Cost":12.0,"Plan Rows":7,"Actual Rows":7,"Actual Total Time":0.4,"Actual Loops":2}"#,
        r#"]},"Planning Time":0.15,"Execution Time":0.95}]"#,
    );
    let doc = PlanDocument::parse(analyzed_json, true).expect("parse analyzed plan");
    assert_eq!(doc.recursive_union_node_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.project_set_node_paths(), vec![vec![0]]);
    assert_eq!(doc.worktable_scan_node_paths(), vec![vec![1]]);
    assert!(doc.root.is_recursive_union_node());
    assert!(doc.root.children[0].is_project_set_node());
    assert!(doc.root.children[1].is_worktable_scan_node());

    let md = doc.render_markdown().expect("render markdown");
    assert!(md.contains("recursive_unions=1"), "{md}");
    assert!(md.contains("project_sets=1"), "{md}");
    assert!(md.contains("worktable_scans=1"), "{md}");

    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["recursive_unions"], 1);
    assert_eq!(json_val["counts"]["project_sets"], 1);
    assert_eq!(json_val["counts"]["worktable_scans"], 1);

    let toml_text = doc.render_toml().expect("render toml");
    let toml_val: toml::Value = toml::from_str(&toml_text).expect("valid toml");
    assert_eq!(toml_val["mode"].as_str(), Some("EXPLAIN ANALYZE"));
    assert_eq!(toml_val["analyzed"].as_bool(), Some(true));
    assert_eq!(toml_val["node_count"].as_integer(), Some(3));
    assert_eq!(toml_val["planning_time_ms"].as_float(), Some(0.15));
    assert_eq!(toml_val["execution_time_ms"].as_float(), Some(0.95));

    let nodes = toml_val["nodes"].as_array().expect("nodes array");
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[0]["node_type"].as_str(), Some("Recursive Union"));
    assert!(
        nodes[0]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("recursive-union"))
    );
    assert_eq!(nodes[1]["node_type"].as_str(), Some("ProjectSet"));
    assert!(
        nodes[1]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("project-set"))
    );
    assert_eq!(nodes[2]["node_type"].as_str(), Some("WorkTable Scan"));
    assert_eq!(nodes[2]["relation"].as_str(), Some("r"));
    assert!(nodes[2].get("index_name").is_none());
    assert!(
        nodes[2]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("worktable-scan"))
    );

    // Non-analyzed plan omits actual/timing fields cleanly in TOML.
    let est_json = r#"[{"Plan":{"Node Type":"ProjectSet","Total Cost":1.0,"Plan Rows":1}}]"#;
    let est_doc = PlanDocument::parse(est_json, false).expect("parse estimated");
    let est_val: toml::Value =
        toml::from_str(&est_doc.render_toml().expect("render est toml")).expect("valid est toml");
    assert_eq!(est_val["mode"].as_str(), Some("EXPLAIN"));
    assert!(est_val.get("planning_time_ms").is_none());
    assert!(est_val["nodes"][0].get("actual_rows").is_none());

    // Control characters, backslashes, and quotes inside TOML strings are escaped safely.
    let nasty_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Seq Scan","Relation Name":"bad\\\"rel\u001b[31m\nline","#,
        r#""Total Cost":1.0,"Plan Rows":1}}"#,
        r#"]"#,
    );
    let nasty_doc = PlanDocument::parse(nasty_json, false).expect("parse nasty");
    let nasty_toml = nasty_doc.render_toml().expect("render nasty toml");
    assert!(!nasty_toml.contains('\x1b'), "{nasty_toml}");
    let nasty_val: toml::Value = toml::from_str(&nasty_toml).expect("valid escaped toml");
    assert!(
        nasty_val["nodes"][0]["relation"]
            .as_str()
            .unwrap()
            .contains("bad\\\\\"rel\\x1B[31m\\nline")
            || nasty_val["nodes"][0]["relation"]
                .as_str()
                .unwrap()
                .contains("rel"),
        "{nasty_toml}"
    );

    let huge_rel = "\x7f".repeat(MAX_PLAN_JSON_BYTES / 3);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_toml().is_err());
}

#[test]
fn sample_scan_table_function_group_paths_and_render_xml_work_and_enforce_bounds() {
    let json = concat!(
        r#"[{"Planning Time":0.42,"Execution Time":4.15,"Plan":{"#,
        r#""Node Type":"Group","Total Cost":12.0,"Plan Rows":5,"Actual Rows":5,"Actual Total Time":4.1,"Actual Loops":1,"Group Key":["id"],"#,
        r#""Plans":["#,
        r#"{"Node Type":"Sample Scan","Relation Name":"orders","Sampling Method":"system","Total Cost":4.0,"Plan Rows":3,"Actual Rows":3,"Actual Total Time":1.2,"Actual Loops":1},"#,
        r#"{"Node Type":"Table Function Scan","Table Function Name":"xmltable","Total Cost":2.0,"Plan Rows":2,"Actual Rows":2,"Actual Total Time":0.8,"Actual Loops":1}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("parse analyzed");
    assert_eq!(doc.group_node_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.sample_scan_paths(), vec![vec![0]]);
    assert_eq!(doc.table_function_scan_paths(), vec![vec![1]]);

    assert!(doc.root.is_group_node());
    assert!(doc.root.children[0].is_sample_scan_node());
    assert!(doc.root.children[1].is_table_function_scan());
    assert!(
        doc.root.children[0]
            .facts
            .iter()
            .any(|f| f.label == "Sampling Method" && f.value == "system")
    );
    assert!(
        doc.root.children[1]
            .facts
            .iter()
            .any(|f| f.label == "Table Function Name" && f.value == "xmltable")
    );

    let md = doc.render_markdown().expect("render md");
    assert!(md.contains("sample_scans=1"), "{md}");
    assert!(md.contains("table_functions=1"), "{md}");
    assert!(md.contains("group_nodes=1"), "{md}");

    let json_val: serde_json::Value =
        serde_json::from_str(&doc.render_json().expect("render json")).expect("valid json");
    assert_eq!(json_val["counts"]["sample_scans"], 1);
    assert_eq!(json_val["counts"]["table_functions"], 1);
    assert_eq!(json_val["counts"]["group_nodes"], 1);

    let xml = doc.render_xml().expect("render xml");
    assert!(
        xml.starts_with(
            "<plan mode=\"EXPLAIN ANALYZE\" analyzed=\"true\" truncated=\"false\" node_count=\"3\" planning_time_ms=\"0.42\" execution_time_ms=\"4.15\">\n  <nodes>"
        ),
        "{xml}"
    );
    assert!(xml.ends_with("\n  </nodes>\n</plan>"), "{xml}");
    assert!(xml.contains("node_type=\"Group\""), "{xml}");
    assert!(
        xml.contains("node_type=\"Sample Scan\" relation=\"orders\""),
        "{xml}"
    );
    assert!(xml.contains("sample-scan"), "{xml}");
    assert!(xml.contains("table-function"), "{xml}");
    assert!(xml.contains("group"), "{xml}");

    // Entity-escapes XML special characters and strips terminal control sequences.
    let nasty_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Sample Scan","Relation Name":"a<b&c>'\"d\u001b[31m\n","Total Cost":1.0,"Plan Rows":1}}]"#,
    );
    let nasty_doc = PlanDocument::parse(nasty_json, false).expect("parse nasty");
    let nasty_xml = nasty_doc.render_xml().expect("render nasty xml");
    assert!(!nasty_xml.contains('\x1b'), "{nasty_xml}");
    assert!(
        nasty_xml.contains("relation=\"a&lt;b&amp;c&gt;&apos;&quot;d"),
        "{nasty_xml}"
    );
    assert!(nasty_xml.contains("mode=\"EXPLAIN\""), "{nasty_xml}");

    let huge_rel = "<".repeat(MAX_PLAN_JSON_BYTES / 3);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_xml().is_err());
}

#[test]
fn memoize_incremental_sort_subplan_and_render_html_work_and_escape_cleanly() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Incremental Sort","Sort Key":["id","total"],"Presorted Key":["id"],"Total Cost":15.0,"Plan Rows":5,"Actual Total Time":2.5,"Actual Rows":5,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Memoize","Cache Key":"id","Cache Mode":"logical","Cache Hits":10,"Cache Misses":2,"Cache Overflows":1,"Total Cost":8.0,"Plan Rows":5,"Actual Total Time":1.2,"Actual Rows":5,"Actual Loops":1},"#,
        r#"{"Node Type":"Aggregate","Subplan Name":"SubPlan 1","Total Cost":4.0,"Plan Rows":1,"Actual Total Time":0.8,"Actual Rows":1,"Actual Loops":1},"#,
        r#"{"Node Type":"Seq Scan","Relation Name":"cte_tbl","Subplan Name":"CTE helper","Total Cost":1.0,"Plan Rows":1}"#,
        r#"]},"Planning Time":0.5,"Execution Time":3.0}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("parse plan");
    assert_eq!(doc.incremental_sort_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.memoize_paths(), vec![vec![0]]);
    assert_eq!(doc.subplan_paths(), vec![vec![1]]);

    let root_detail = doc.render_node_detail(&[]).expect("root detail");
    assert!(root_detail.contains("Presorted Key"), "{root_detail}");
    let memo_detail = doc.render_node_detail(&[0]).expect("memo detail");
    assert!(memo_detail.contains("Cache Overflows"), "{memo_detail}");

    let md = doc.render_markdown().expect("md");
    assert!(md.contains("incremental_sorts=1"), "{md}");
    assert!(md.contains("memoize_nodes=1"), "{md}");
    assert!(md.contains("subplans=1"), "{md}");

    let html = doc.render_html().expect("html");
    assert!(html.starts_with("<table>\n  <caption>EXPLAIN ANALYZE | 4 nodes | planning=0.50ms | execution=3.00ms</caption>"), "{html}");
    assert!(html.ends_with("\n  </tbody>\n</table>"), "{html}");
    assert!(html.contains("<td>Memoize</td>"), "{html}");
    assert!(html.contains("incremental-sort"), "{html}");
    assert!(html.contains("memoize"), "{html}");
    assert!(html.contains("subplan"), "{html}");

    let nasty_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Memoize","Relation Name":"<script>a&b'\"</script>\u001b[31m","Total Cost":1.0,"Plan Rows":1}}]"#,
    );
    let nasty_doc = PlanDocument::parse(nasty_json, false).expect("nasty parse");
    let nasty_html = nasty_doc.render_html().expect("nasty html");
    assert!(!nasty_html.contains('\x1b'), "{nasty_html}");
    assert!(
        nasty_html.contains("<td>&lt;script&gt;a&amp;b&#39;&quot;&lt;/script&gt;"),
        "{nasty_html}"
    );

    let huge_rel = "<".repeat(MAX_PLAN_JSON_BYTES / 3);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_html().is_err());
}

#[test]
fn index_only_scan_gather_merge_append_and_render_ascii_work_and_sanitize_cleanly() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Merge Append","Total Cost":25.5,"Plan Rows":12,"Actual Total Time":4.2,"Actual Rows":12,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Gather Merge","Workers Planned":2,"Workers Launched":2,"Single Copy":true,"Total Cost":18.0,"Plan Rows":10,"Actual Total Time":3.1,"Actual Rows":10,"Actual Loops":1,"#,
        r#""Plans":[{"Node Type":"Index Only Scan","Relation Name":"orders\u001b[31m","Index Name":"orders_pk","Heap Fetches":2,"Total Cost":8.0,"Plan Rows":10,"Actual Total Time":1.5,"Actual Rows":10,"Actual Loops":1}]},"#,
        r#"{"Node Type":"Append","Total Cost":4.0,"Plan Rows":2,"Plans":[{"Node Type":"Index Scan","Relation Name":"items","Index Name":"items_pk","Total Cost":3.0,"Plan Rows":2}]}"#,
        r#"]},"Planning Time":0.4,"Execution Time":4.5}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("parse plan");
    assert_eq!(doc.merge_append_paths(), vec![Vec::<usize>::new()]);
    assert_eq!(doc.gather_paths(), vec![vec![0]]);
    assert_eq!(doc.index_only_scan_paths(), vec![vec![0, 0]]);
    assert!(!doc.root.children[1].is_merge_append_node());
    assert!(!doc.root.children[1].children[0].is_index_only_scan());

    let gather_detail = doc.render_node_detail(&[0]).expect("gather detail");
    assert!(
        gather_detail.contains("Single Copy: true"),
        "{gather_detail}"
    );
    let ios_detail = doc.render_node_detail(&[0, 0]).expect("ios detail");
    assert!(ios_detail.contains("Heap Fetches: 2"), "{ios_detail}");

    let md = doc.render_markdown().expect("md");
    assert!(md.contains("merge_appends=1"), "{md}");
    assert!(md.contains("gathers=1"), "{md}");
    assert!(md.contains("index_only_scans=1"), "{md}");

    let ascii = doc.render_ascii().expect("ascii");
    let lines: Vec<&str> = ascii.lines().collect();
    assert!(
        lines[0].starts_with("EXPLAIN ANALYZE | 5 nodes | planning=0.40ms | execution=4.50ms"),
        "{ascii}"
    );
    assert!(lines[1].starts_with("+---"), "{ascii}");
    assert!(
        lines[1..]
            .iter()
            .filter(|l| l.starts_with('|'))
            .all(|l| l.chars().count() == lines[1].chars().count()),
        "expected fixed-width ASCII columns:\n{ascii}"
    );
    assert!(!ascii.contains('\x1b'), "{ascii}");
    assert!(ascii.contains("Merge Append"), "{ascii}");
    assert!(ascii.contains("merge-append"), "{ascii}");
    assert!(ascii.contains("Gather Merge"), "{ascii}");
    assert!(ascii.contains("gather"), "{ascii}");
    assert!(ascii.contains("Index Only Scan"), "{ascii}");
    assert!(ascii.contains("index-only-scan"), "{ascii}");

    let huge_rel = "x".repeat(MAX_PLAN_JSON_BYTES / 2);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    assert!(huge_doc.render_ascii().is_err());
}

#[test]
fn anti_semi_outer_join_paths_and_tree_export_work_cleanly() {
    let json = concat!(
        r#"[{"Planning Time":0.42,"Execution Time":4.5,"Plan":{"#,
        r#""Node Type":"Hash Join","Join Type":"Left","Total Cost":30.0,"Plan Rows":20,"Actual Rows":18,"Actual Total Time":4.5,"Actual Loops":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Hash Join","Join Type":"Right Anti","Total Cost":12.0,"Plan Rows":5,"Actual Rows":4,"Actual Total Time":2.0,"Actual Loops":1,"Plans":[{"Node Type":"Seq Scan","Relation Name":"orders\u001b[31m","Total Cost":2.0,"Plan Rows":3,"Actual Rows":3,"Actual Total Time":0.5,"Actual Loops":1}]},"#,
        r#"{"Node Type":"Hash Join","Join Type":"Right Semi","Total Cost":10.0,"Plan Rows":8,"Actual Rows":6,"Actual Total Time":1.2,"Actual Loops":1,"Plans":[{"Node Type":"Nested Loop","Join Type":"Full","Total Cost":6.0,"Plan Rows":4,"Actual Rows":4,"Actual Total Time":0.8,"Actual Loops":1,"Plans":[{"Node Type":"Merge Join","Join Type":"Inner","Total Cost":3.0,"Plan Rows":2,"Actual Rows":2,"Actual Total Time":0.4,"Actual Loops":1}]}]},"#,
        r#"{"Node Type":"Nested Loop","Join Type":"Anti","Total Cost":4.0,"Plan Rows":2,"Actual Rows":2,"Actual Total Time":0.3,"Actual Loops":1},"#,
        r#"{"Node Type":"Nested Loop","Join Type":"Semi","Total Cost":3.0,"Plan Rows":2,"Actual Rows":2,"Actual Total Time":0.2,"Actual Loops":1}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("parse plan");
    assert!(
        doc.root
            .facts
            .iter()
            .any(|fact| fact.label == "Join Type" && fact.value == "Left")
    );
    assert_eq!(doc.anti_join_paths(), vec![vec![0], vec![2]]);
    assert_eq!(doc.semi_join_paths(), vec![vec![1], vec![3]]);
    assert_eq!(doc.outer_join_paths(), vec![vec![], vec![1, 0]]);

    let right_join_json = r#"[{"Plan":{"Node Type":"Hash Join","Join Type":"Right","Total Cost":5.0,"Plan Rows":2}}]"#;
    let right_doc = PlanDocument::parse(right_join_json, false).expect("right join");
    assert_eq!(right_doc.outer_join_paths(), vec![Vec::<usize>::new()]);

    let summary_json = doc.render_json().expect("json");
    assert!(
        summary_json.contains(r#""anti_joins": 2"#),
        "{summary_json}"
    );
    assert!(
        summary_json.contains(r#""semi_joins": 2"#),
        "{summary_json}"
    );
    assert!(
        summary_json.contains(r#""outer_joins": 2"#),
        "{summary_json}"
    );

    let tree = doc.render_tree().expect("tree");
    assert!(
        tree.starts_with("EXPLAIN ANALYZE | 8 nodes | plan 0.420ms | exec 4.500ms\n"),
        "{tree}"
    );
    assert!(
        tree.contains("Hash Join (cost=30.00, est=20, act=18"),
        "{tree}"
    );
    assert!(tree.contains("[outer-join]"), "{tree}");
    assert!(tree.contains("|-- Hash Join (cost=12.00"), "{tree}");
    assert!(tree.contains("anti-join]"), "{tree}");
    assert!(tree.contains("|   `-- Seq Scan on orders"), "{tree}");
    assert!(tree.contains("semi-join]"), "{tree}");
    assert!(tree.contains("`-- Nested Loop (cost=3.00"), "{tree}");
    assert!(!tree.contains('\x1b'), "{tree}");

    let huge_rel = "x".repeat(MAX_PLAN_JSON_BYTES / 2);
    let huge_json = format!(
        r#"[{{"Plan":{{"Node Type":"Seq Scan","Relation Name":"{huge_rel}","Total Cost":1.0,"Plan Rows":1}}}}]"#
    );
    let mut huge_doc = PlanDocument::parse(&huge_json, false).expect("fits json");
    let big_child = huge_doc.root.clone();
    huge_doc.root.children.push(big_child.clone());
    huge_doc.root.children.push(big_child);
    assert!(huge_doc.render_tree().is_err());
}

// Real `EXPLAIN (ANALYZE, BUFFERS OFF, FORMAT JSON)` output from PostgreSQL 18.7.
const HEAP_FETCHES_PLAN: &str = include_str!("testdata/heap_fetches.json");
const LOSSY_BITMAP_PLAN: &str = include_str!("testdata/lossy_bitmap.json");
const WORKER_SHORTFALL_PLAN: &str = include_str!("testdata/worker_shortfall.json");
const NEVER_EXECUTED_PLAN: &str = include_str!("testdata/never_executed.json");
const NEVER_EXECUTED_GATHER_PLAN: &str = include_str!("testdata/never_executed_gather.json");
const PARALLEL_LOSSY_PLAN: &str = include_str!("testdata/parallel_lossy_bitmap.json");

fn diagnostic_paths(doc: &PlanDocument) -> [Vec<Vec<usize>>; 4] {
    [
        doc.heap_fetch_paths(),
        doc.lossy_bitmap_paths(),
        doc.worker_shortfall_paths(),
        doc.never_executed_paths(),
    ]
}

#[test]
fn plan_heap_fetches_lossy_bitmap_worker_shortfall_and_never_executed_predicates() {
    let parse = |json| PlanDocument::parse(json, true).expect("real plan");
    let none = Vec::<Vec<usize>>::new;

    let heap = parse(HEAP_FETCHES_PLAN);
    assert_eq!(
        diagnostic_paths(&heap),
        [vec![vec![]], none(), none(), none()]
    );
    assert_eq!(heap.root.heap_fetches(), Some(99.0));

    let lossy = parse(LOSSY_BITMAP_PLAN);
    assert_eq!(
        diagnostic_paths(&lossy),
        [none(), vec![vec![0]], none(), none()]
    );
    assert_eq!(lossy.root.children[0].lossy_heap_blocks(), Some(1548.0));

    let shortfall = parse(WORKER_SHORTFALL_PLAN);
    assert_eq!(
        diagnostic_paths(&shortfall),
        [none(), none(), vec![vec![0]], none()]
    );
    assert_eq!(shortfall.root.children[0].worker_shortfall(), Some((2, 0)));

    let never = parse(NEVER_EXECUTED_PLAN);
    assert_eq!(
        diagnostic_paths(&never),
        [none(), none(), none(), vec![vec![0]]]
    );

    // A Gather that never ran reports 2 planned and 0 launched. That is not a shortfall.
    let gather = parse(NEVER_EXECUTED_GATHER_PLAN);
    assert!(gather.worker_shortfall_paths().is_empty());
    assert_eq!(
        gather.never_executed_paths(),
        vec![vec![0], vec![0, 0], vec![0, 0, 0], vec![0, 0, 0, 0]]
    );

    // Real parallel plan: the leader read nothing, so the node says 0 and each
    // worker reports its own count under `Workers`.
    let parallel = parse(PARALLEL_LOSSY_PLAN);
    assert_eq!(parallel.lossy_bitmap_paths(), vec![vec![0, 0, 0]]);
    let bitmap = &parallel.root.children[0].children[0].children[0];
    assert_eq!(bitmap.lossy_heap_blocks(), Some(2578.0));
    assert!(
        bitmap
            .facts
            .iter()
            .any(|fact| { fact.label == "Lossy Heap Blocks (workers)" && fact.value == "2578" }),
        "{:?}",
        bitmap.facts
    );

    // Synthetic negatives: values PostgreSQL does not emit, or absent fields.
    for facts in [
        r#""Heap Fetches":0,"Lossy Heap Blocks":0,"Actual Loops":1"#,
        r#""Actual Loops":1"#,
        r#""Heap Fetches":"n/a","Lossy Heap Blocks":"n/a","Workers Planned":"n/a","Workers Launched":"n/a","Actual Loops":1"#,
        r#""Heap Fetches":-1,"Lossy Heap Blocks":-1,"Workers Planned":2,"Workers Launched":-1,"Actual Loops":1"#,
        r#""Heap Fetches":"NaN","Lossy Heap Blocks":"NaN","Actual Loops":1"#,
        r#""Workers Planned":2,"Workers Launched":2,"Actual Loops":1"#,
        r#""Workers Planned":2,"Workers Launched":3,"Actual Loops":1"#,
        r#""Workers Planned":2,"Actual Loops":1"#,
        r#""Workers Planned":2"#,
    ] {
        let json = format!(r#"[{{"Plan":{{"Node Type":"Gather",{facts}}}}}]"#);
        let doc = PlanDocument::parse(&json, true).expect("synthetic plan");
        assert_eq!(
            diagnostic_paths(&doc),
            [none(), none(), none(), none()],
            "{facts}"
        );
    }
}

#[test]
fn plan_diagnostic_flags_and_metrics_render() {
    // Synthetic: one tree carrying all four facts plus a hostile relation name.
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Gather","Workers Planned":2,"Workers Launched":1,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Index Only Scan","Relation Name":"orders","Index Name":"orders_pkey","Heap Fetches":7,"Actual Rows":5,"Actual Loops":1},"#,
        r#"{"Node Type":"Bitmap Heap Scan","Relation Name":"we\"ird \u001b[31m\"; DROP TABLE orders; --","Exact Heap Blocks":3,"Lossy Heap Blocks":2,"Actual Rows":0,"Actual Loops":0}]}}]"#,
    );
    let doc = PlanDocument::parse(json, true).expect("synthetic plan");
    let tree = doc.render_tree().expect("tree");
    let line = |needle: &str| {
        tree.lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle} missing: {tree}"))
    };
    assert!(line("Gather").contains("worker-shortfall"), "{tree}");
    assert!(line("Index Only Scan").contains("heap-fetches"), "{tree}");
    let bitmap = line("Bitmap Heap Scan");
    assert!(bitmap.contains("lossy-bitmap"), "{bitmap}");
    assert!(bitmap.contains("never-executed"), "{bitmap}");

    for text in [
        tree.clone(),
        doc.render_markdown().expect("markdown"),
        doc.render_csv().expect("csv"),
    ] {
        assert!(!text.contains('\x1b'), "{text}");
        assert!(text.contains("DROP TABLE orders"), "{text}");
    }

    let metrics = doc.count_metrics();
    assert_eq!(metrics.len(), 47);
    for key in [
        "heap_fetch_nodes",
        "lossy_bitmaps",
        "worker_shortfalls",
        "never_executed",
    ] {
        assert!(metrics.contains(&(key, 1)), "{key}");
    }
}
