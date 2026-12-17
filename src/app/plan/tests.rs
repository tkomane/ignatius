use super::*;
use crate::query::plan::PlanDocument;

fn view() -> PlanView {
    let json = r#"[{"Plan":{"Node Type":"Nested Loop","Plans":[{"Node Type":"Seq Scan","Plans":[{"Node Type":"Result"}]},{"Node Type":"Index Scan"}]}}]"#;
    let mut view = PlanView::default();
    view.ready(PlanDocument::parse(json, false).expect("fixture"));
    view
}

#[test]
fn visible_paths_are_depth_first_and_selection_moves_locally() {
    let mut view = view();
    assert_eq!(
        view.visible_paths(),
        vec![vec![], vec![0], vec![0, 0], vec![1]]
    );
    view.move_selection(1);
    assert_eq!(view.selected_path, vec![0]);
    view.move_selection(1);
    assert_eq!(view.selected_path, vec![0, 0]);
    view.move_selection(100);
    assert_eq!(view.selected_path, vec![1]);
}

#[test]
fn collapsing_hides_descendants_and_keeps_the_selection_on_the_branch() {
    let mut view = view();
    view.move_selection(1);
    view.toggle_selected();
    assert_eq!(view.visible_paths(), vec![vec![], vec![0], vec![1]]);
    assert_eq!(view.selected_path, vec![0]);
    view.toggle_selected();
    assert_eq!(view.visible_paths().len(), 4);
}

#[test]
fn selection_recovers_when_a_selected_descendant_is_hidden() {
    let mut view = view();
    view.move_selection(2);
    assert_eq!(view.selected_path, vec![0, 0]);
    view.selected_path = vec![0, 0];
    view.collapsed.insert(vec![0]);
    view.ensure_selection_visible();
    assert_eq!(view.selected_path, Vec::<usize>::new());
}

#[test]
fn leaves_have_no_expand_action() {
    let mut view = view();
    view.move_selection(2);
    view.toggle_selected();
    assert!(view.collapsed.is_empty());
}

#[test]
fn jump_hotspot_mismatch_expand_all_and_collapse_all_work_locally() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Nested Loop","Total Cost":15.0,"Plan Rows":5,"Actual Total Time":5.0,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Hash Join","Total Cost":20.0,"Plan Rows":2,"Actual Total Time":10.0,"Actual Rows":100,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Total Cost":90.0,"Plan Rows":1,"Actual Total Time":50.0,"Actual Rows":1,"Actual Loops":1}"#,
        r#"]},"#,
        r#"{"Node Type":"Index Scan","Total Cost":5.0,"Plan Rows":100,"Actual Total Time":1.0,"Actual Rows":1,"Actual Loops":1}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    view.ready(PlanDocument::parse(json, true).expect("plan with hotspot and mismatches"));

    assert_eq!(view.collapse_all(), 1);
    assert_eq!(view.visible_paths(), vec![vec![], vec![0], vec![1]]);

    let hotspot = view.jump_to_hotspot().expect("hotspot node");
    assert_eq!(hotspot.node_type, "Seq Scan");
    assert_eq!(view.selected_path, vec![0, 0]);
    assert!(view.collapsed.is_empty());

    view.selected_path = Vec::new();
    assert_eq!(view.jump_to_next_mismatch(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);
    assert_eq!(view.jump_to_next_mismatch(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![1]);
    assert_eq!(view.jump_to_next_mismatch(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.collapse_all(), 1);
    assert_eq!(view.expand_all(), 1);
    assert_eq!(view.visible_paths().len(), 4);
}

#[test]
fn jump_scan_spill_filter_and_selected_preorder_index_work_locally() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Hash Join","Total Cost":20.0,"Plan Rows":10,"Actual Total Time":10.0,"Actual Rows":10,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Sort","Total Cost":12.0,"Plan Rows":10,"Actual Total Time":5.0,"Actual Rows":10,"Actual Loops":1,"Sort Space Type":"Disk","Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"a","Total Cost":5.0,"Plan Rows":10,"Actual Total Time":2.0,"Actual Rows":10,"Actual Loops":1,"Rows Removed by Filter":25}"#,
        r#"]},"#,
        r#"{"Node Type":"Seq Scan","Relation Name":"b","Total Cost":6.0,"Plan Rows":5,"Actual Total Time":3.0,"Actual Rows":5,"Actual Loops":1,"Temp Read Blocks":4,"Rows Removed by Index Recheck":8}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    assert_eq!(view.selected_preorder_index(), None);
    view.ready(PlanDocument::parse(json, true).expect("valid plan"));
    assert_eq!(view.selected_preorder_index(), Some(0));

    assert_eq!(view.collapse_all(), 1);
    assert_eq!(view.jump_to_next_seq_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert_eq!(view.selected_preorder_index(), Some(2));
    assert!(view.collapsed.is_empty());

    assert_eq!(view.jump_to_next_seq_scan(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![1]);
    assert_eq!(view.selected_preorder_index(), Some(3));

    assert_eq!(view.jump_to_next_seq_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.collapse_all(), 1);
    assert!(view.selected_path.is_empty());
    assert_eq!(view.jump_to_next_disk_spill(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);
    assert_eq!(view.jump_to_next_disk_spill(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![1]);
    assert_eq!(view.jump_to_next_disk_spill(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_filter_discard(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert_eq!(view.jump_to_next_filter_discard(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![1]);
}

#[test]
fn jump_nested_loop_index_scan_and_parallel_expand_ancestors_and_cycle() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Gather","Total Cost":50.0,"Plan Rows":10,"Actual Total Time":5.0,"Actual Rows":10,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Nested Loop","Total Cost":40.0,"Plan Rows":10,"Actual Total Time":4.0,"Actual Rows":10,"Actual Loops":1,"Parallel Aware":true,"Plans":["#,
        r#"{"Node Type":"Index Scan","Relation Name":"a","Index Name":"a_pk","Total Cost":10.0,"Plan Rows":5,"Actual Total Time":1.0,"Actual Rows":5,"Actual Loops":1},"#,
        r#"{"Node Type":"Index Only Scan","Relation Name":"b","Index Name":"b_pk","Total Cost":20.0,"Plan Rows":5,"Actual Total Time":2.0,"Actual Rows":5,"Actual Loops":1}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    assert_eq!(view.jump_to_next_nested_loop(), None);
    assert_eq!(view.jump_to_next_index_scan(), None);
    assert_eq!(view.jump_to_next_parallel(), None);

    view.ready(PlanDocument::parse(json, true).expect("valid plan"));
    assert_eq!(view.collapse_all(), 1);

    assert_eq!(view.jump_to_next_index_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert!(view.collapsed.is_empty());

    assert_eq!(view.jump_to_next_index_scan(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 1]);
    assert_eq!(view.jump_to_next_index_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_nested_loop(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    view.selected_path = Vec::new();
    assert_eq!(view.jump_to_next_parallel(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0]);
    assert_eq!(view.jump_to_next_parallel(), Some((1, 2)));
    assert!(view.selected_path.is_empty());

    // Sequential plan has no parallel or nested loop nodes.
    let seq_json = r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"t","Total Cost":1.0}}]"#;
    view.ready(PlanDocument::parse(seq_json, false).expect("valid seq plan"));
    assert_eq!(view.jump_to_next_nested_loop(), None);
    assert_eq!(view.jump_to_next_index_scan(), None);
    assert_eq!(view.jump_to_next_parallel(), None);
}

#[test]
fn jump_sort_hash_and_buffer_read_expand_ancestors_and_cycle() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Sort","Total Cost":80.0,"Plan Rows":10,"Actual Total Time":12.0,"Actual Rows":10,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Hash Join","Total Cost":60.0,"Plan Rows":10,"Actual Total Time":6.0,"Actual Rows":10,"Actual Loops":1,"Shared Read Blocks":5,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"a","Total Cost":10.0,"Plan Rows":5,"Actual Total Time":1.0,"Actual Rows":5,"Actual Loops":1},"#,
        r#"{"Node Type":"Hash","Total Cost":20.0,"Plan Rows":5,"Actual Total Time":2.0,"Actual Rows":5,"Actual Loops":1,"Local Read Blocks":2}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    assert_eq!(view.jump_to_next_sort(), None);
    assert_eq!(view.jump_to_next_hash(), None);
    assert_eq!(view.jump_to_next_buffer_read(), None);

    view.ready(PlanDocument::parse(json, true).expect("valid plan"));
    assert_eq!(view.collapse_all(), 1);

    assert_eq!(view.jump_to_next_buffer_read(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);
    assert_eq!(view.jump_to_next_buffer_read(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 1]);
    assert!(view.collapsed.is_empty());
    assert_eq!(view.jump_to_next_buffer_read(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_hash(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 1]);
    assert_eq!(view.jump_to_next_hash(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_sort(), Some((1, 1)));
    assert!(view.selected_path.is_empty());

    let plain_json = r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"t","Total Cost":1.0}}]"#;
    view.ready(PlanDocument::parse(plain_json, false).expect("valid plain plan"));
    assert_eq!(view.jump_to_next_sort(), None);
    assert_eq!(view.jump_to_next_hash(), None);
    assert_eq!(view.jump_to_next_buffer_read(), None);
}

#[test]
fn jump_cte_bitmap_and_aggregate_expand_ancestors_and_cycle() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Aggregate","Total Cost":100.0,"Plan Rows":1,"Plans":["#,
        r#"{"Node Type":"CTE Scan","CTE Name":"base","Total Cost":80.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"Bitmap Heap Scan","Relation Name":"items","Total Cost":50.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"Bitmap Index Scan","Index Name":"items_idx","Total Cost":15.0,"Plan Rows":10}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    assert_eq!(view.jump_to_next_cte(), None);
    assert_eq!(view.jump_to_next_bitmap_scan(), None);
    assert_eq!(view.jump_to_next_aggregate(), None);

    view.ready(PlanDocument::parse(json, false).expect("valid plan"));
    assert_eq!(view.collapse_all(), 2);

    assert_eq!(view.jump_to_next_bitmap_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert_eq!(view.jump_to_next_bitmap_scan(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 0, 0]);
    assert!(view.collapsed.is_empty());
    assert_eq!(view.jump_to_next_bitmap_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_cte(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_aggregate(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn jump_to_next_merge_join_materialize_and_append_cycle_and_expand_collapsed_ancestors() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Merge Join","Total Cost":100.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"Materialize","Total Cost":80.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"Append","Total Cost":50.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"Memoize","Total Cost":15.0,"Plan Rows":10}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    assert_eq!(view.jump_to_next_merge_join(), None);
    assert_eq!(view.jump_to_next_materialize(), None);
    assert_eq!(view.jump_to_next_append(), None);

    view.ready(PlanDocument::parse(json, false).expect("valid plan"));
    assert_eq!(view.collapse_all(), 2);

    assert_eq!(view.jump_to_next_materialize(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);
    assert_eq!(view.jump_to_next_materialize(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 0, 0]);
    assert!(view.collapsed.is_empty());
    assert_eq!(view.jump_to_next_materialize(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_append(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_merge_join(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn jump_to_next_limit_modify_table_and_function_scan_cycle_and_expand() {
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Limit","Total Cost":100.0,"Plan Rows":5,"Plans":["#,
        r#"{"Node Type":"ModifyTable","Operation":"Delete","Total Cost":80.0,"Plan Rows":5,"Plans":["#,
        r#"{"Node Type":"Function Scan","Total Cost":40.0,"Plan Rows":5,"Plans":["#,
        r#"{"Node Type":"Values Scan","Total Cost":10.0,"Plan Rows":5}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    assert_eq!(view.jump_to_next_limit(), None);
    assert_eq!(view.jump_to_next_modify_table(), None);
    assert_eq!(view.jump_to_next_function_scan(), None);

    view.ready(PlanDocument::parse(json, false).expect("valid plan"));
    assert_eq!(view.collapse_all(), 2);

    assert_eq!(view.jump_to_next_function_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert_eq!(view.jump_to_next_function_scan(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 0, 0]);
    assert!(view.collapsed.is_empty());
    assert_eq!(view.jump_to_next_function_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_modify_table(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_limit(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn plan_view_jumps_cycle_across_tid_scan_window_and_multi_loop_nodes() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"WindowAgg","Total Cost":55.0,"Plan Rows":5,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Nested Loop","Total Cost":50.0,"Plan Rows":5,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Tid Scan","Relation Name":"a","Total Cost":4.0,"Plan Rows":1,"Actual Rows":1,"Actual Loops":2},"#,
        r#"{"Node Type":"Tid Range Scan","Relation Name":"b","Total Cost":12.0,"Plan Rows":4,"Actual Rows":4,"Actual Loops":4}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let mut view = PlanView::default();
    assert_eq!(view.jump_to_next_tid_scan(), None);
    assert_eq!(view.jump_to_next_window(), None);
    assert_eq!(view.jump_to_next_multi_loop(), None);

    view.ready(PlanDocument::parse(json, true).expect("valid analyzed plan"));
    assert_eq!(view.collapse_all(), 1);

    assert_eq!(view.jump_to_next_tid_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert_eq!(view.jump_to_next_tid_scan(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 1]);
    assert!(view.collapsed.is_empty());
    assert_eq!(view.jump_to_next_tid_scan(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_multi_loop(), Some((2, 2)));
    assert_eq!(view.selected_path, vec![0, 1]);
    assert_eq!(view.jump_to_next_multi_loop(), Some((1, 2)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_window(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn jump_to_next_subquery_scan_setop_and_lock_rows_cycle_and_wrap() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"LockRows","Total Cost":30.0,"Plan Rows":2,"#,
        r#""Plans":["#,
        r#"{"Node Type":"SetOp","Command":"Except","Total Cost":25.0,"Plan Rows":2,"Plans":["#,
        r#"{"Node Type":"Subquery Scan","Total Cost":12.0,"Plan Rows":2,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"orders","Total Cost":10.0,"Plan Rows":2}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("parse plan");
    let mut view = PlanView::default();
    view.ready(doc);

    assert_eq!(view.jump_to_next_subquery_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert_eq!(view.jump_to_next_subquery_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_setop(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_lock_rows(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn jump_to_next_values_scan_unique_and_result_cycle_and_wrap() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Result","Total Cost":20.0,"Plan Rows":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Unique","Total Cost":15.0,"Plan Rows":2,"Plans":["#,
        r#"{"Node Type":"Values Scan","Relation Name":"*VALUES*","Total Cost":5.0,"Plan Rows":2}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("parse plan");
    let mut view = PlanView::default();
    view.ready(doc);

    assert_eq!(view.jump_to_next_values_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert_eq!(view.jump_to_next_values_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0, 0]);

    assert_eq!(view.jump_to_next_unique(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_result(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn jump_to_next_project_set_recursive_union_and_worktable_scan_cycle_and_expand() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Recursive Union","Total Cost":30.0,"Plan Rows":10,"#,
        r#""Plans":["#,
        r#"{"Node Type":"ProjectSet","Total Cost":5.0,"Plan Rows":3},"#,
        r#"{"Node Type":"WorkTable Scan","Relation Name":"r","Total Cost":12.0,"Plan Rows":7}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("parse plan");
    let mut view = PlanView::default();
    view.ready(doc);

    // Collapse root to verify jump expands ancestor path.
    view.collapsed.insert(Vec::new());

    assert_eq!(view.jump_to_next_project_set(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);
    assert!(view.collapsed.is_empty());
    assert_eq!(view.jump_to_next_project_set(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_worktable_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![1]);

    assert_eq!(view.jump_to_next_recursive_union(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn jump_to_next_sample_scan_table_function_and_group_cycle_and_expand() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Group","Total Cost":12.0,"Plan Rows":5,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Sample Scan","Relation Name":"orders","Sampling Method":"system","Total Cost":4.0,"Plan Rows":3},"#,
        r#"{"Node Type":"Table Function Scan","Table Function Name":"xmltable","Total Cost":2.0,"Plan Rows":2}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("parse plan");
    let mut view = PlanView::default();
    view.ready(doc);

    view.collapsed.insert(Vec::new());

    assert_eq!(view.jump_to_next_sample_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);
    assert!(view.collapsed.is_empty());
    assert_eq!(view.jump_to_next_sample_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_table_function(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![1]);

    assert_eq!(view.jump_to_next_group(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn plan_view_jumps_across_memoize_incremental_sort_and_subplan() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Incremental Sort","Total Cost":15.0,"Plan Rows":5,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Memoize","Total Cost":8.0,"Plan Rows":5},"#,
        r#"{"Node Type":"Aggregate","Subplan Name":"InitPlan 1","Total Cost":4.0,"Plan Rows":1}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("parse plan");
    let mut view = PlanView::default();
    view.ready(doc);

    view.collapsed.insert(Vec::new());

    assert_eq!(view.jump_to_next_memoize(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);
    assert!(view.collapsed.is_empty());

    assert_eq!(view.jump_to_next_subplan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![1]);

    assert_eq!(view.jump_to_next_incremental_sort(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn plan_view_jumps_across_index_only_scan_gather_and_merge_append() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Merge Append","Total Cost":25.0,"Plan Rows":10,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Gather","Total Cost":15.0,"Plan Rows":5,"Plans":[{"Node Type":"Index Only Scan","Total Cost":5.0,"Plan Rows":5}]},"#,
        r#"{"Node Type":"Append","Total Cost":4.0,"Plan Rows":2}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("parse plan");
    let mut view = PlanView::default();
    view.ready(doc);

    view.collapsed.insert(Vec::new());
    view.collapsed.insert(vec![0]);

    assert_eq!(view.jump_to_next_index_only_scan(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0, 0]);
    assert!(view.collapsed.is_empty());

    assert_eq!(view.jump_to_next_gather(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);

    assert_eq!(view.jump_to_next_merge_append(), Some((1, 1)));
    assert!(view.selected_path.is_empty());
}

#[test]
fn plan_view_jumps_across_anti_semi_and_outer_joins() {
    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Hash Join","Join Type":"Left","Total Cost":25.0,"Plan Rows":10,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Hash Join","Join Type":"Anti","Total Cost":15.0,"Plan Rows":5},"#,
        r#"{"Node Type":"Hash Join","Join Type":"Semi","Total Cost":8.0,"Plan Rows":4}"#,
        r#"]}}]"#,
    );
    let doc = PlanDocument::parse(json, false).expect("parse plan");
    let mut view = PlanView::default();
    view.ready(doc);

    view.collapsed.insert(Vec::new());
    assert_eq!(view.jump_to_next_anti_join(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![0]);
    assert!(view.collapsed.is_empty());

    assert_eq!(view.jump_to_next_semi_join(), Some((1, 1)));
    assert_eq!(view.selected_path, vec![1]);

    assert_eq!(view.jump_to_next_outer_join(), Some((1, 1)));
    assert!(view.selected_path.is_empty());

    let plain_doc = PlanDocument::parse(
        r#"[{"Plan":{"Node Type":"Seq Scan","Total Cost":1.0,"Plan Rows":1}}]"#,
        false,
    )
    .expect("plain");
    let mut empty_view = PlanView::default();
    empty_view.ready(plain_doc);
    assert_eq!(empty_view.jump_to_next_anti_join(), None);
    assert_eq!(empty_view.jump_to_next_semi_join(), None);
    assert_eq!(empty_view.jump_to_next_outer_join(), None);
}

#[test]
fn plan_view_jumps_to_heap_fetches_lossy_bitmap_worker_shortfall_and_never_executed() {
    type Jump = fn(&mut PlanView) -> Option<(usize, usize)>;
    let cases: [(&str, Jump, Vec<usize>); 4] = [
        (
            include_str!("../../query/plan/testdata/heap_fetches.json"),
            PlanView::jump_to_next_heap_fetches,
            vec![],
        ),
        (
            include_str!("../../query/plan/testdata/lossy_bitmap.json"),
            PlanView::jump_to_next_lossy_bitmap,
            vec![0],
        ),
        (
            include_str!("../../query/plan/testdata/worker_shortfall.json"),
            PlanView::jump_to_next_worker_shortfall,
            vec![0],
        ),
        (
            include_str!("../../query/plan/testdata/never_executed.json"),
            PlanView::jump_to_next_never_executed,
            vec![0],
        ),
    ];
    for (json, jump, path) in cases {
        let mut view = PlanView::default();
        view.ready(PlanDocument::parse(json, true).expect("real plan"));
        view.collapsed.insert(Vec::new());
        assert_eq!(jump(&mut view), Some((1, 1)));
        assert_eq!(view.selected_path, path);
        if !path.is_empty() {
            assert!(view.collapsed.is_empty(), "{path:?}");
        }
        // A second call wraps to the same node.
        assert_eq!(jump(&mut view), Some((1, 1)));
        assert_eq!(view.selected_path, path);

        let mut empty = self::view();
        assert_eq!(jump(&mut empty), None);
        assert!(empty.selected_path.is_empty());
    }
}
