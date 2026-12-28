use super::*;

#[test]
fn density_comfortable_can_teach_six_available_actions() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    assert_eq!(hint_actions(&model).len(), 6);
    let compact = model
        .presentation
        .clone()
        .with_density(crate::config::Density::Compact);
    assert_eq!(hint_actions_for(&model, &compact).len(), 4);
    assert_eq!(
        hint_actions(&model).len(),
        6,
        "an explicit override does not change the model"
    );
}

#[test]
fn pane_commands_are_discoverable_without_database_work_and_restore_is_current() {
    let mut model = Model::new(100);
    for action in [Action::ShrinkPane, Action::GrowPane, Action::ZoomPane] {
        assert!(action_is_available(&model, &action));
        assert!(palette_actions(&model).contains(&action));
        assert_eq!(action_prerequisite(&model, &action), None);
    }
    model.splits.zoomed = true;
    for focus in [Focus::Editor, Focus::Results, Focus::Objects] {
        model.focus = focus;
        assert_eq!(hint_actions(&model).first(), Some(&Action::ZoomPane));
    }
}
use crate::connection::Environment;
use crate::postgres::{SessionInfo, TlsState};
use crate::query::result::{Execution, ExecutionStatus, JobId, ResultSet, StatementResult};
use crate::query::value::Cell;
use std::time::Duration;

fn connected(model: &mut Model) {
    model.connection = ConnectionState::Connected(Box::new(SessionInfo {
        target: "app@localhost:5432/orders".into(),
        database: "orders".into(),
        user: "app".into(),
        server_version: "18.6".into(),
        backend_pid: "42".into(),
        search_path: "public".into(),
        read_only: false,
        tls: TlsState::Disabled,
        environment: Environment::Local,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    }));
}

fn rows_execution() -> Execution {
    let mut set = ResultSet::new(vec!["value".into()], 100);
    set.push(vec![Cell::Text("one".into())]);
    Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(1),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    }
}

#[test]
fn context_names_an_unusable_fresh_session() {
    let model = Model::new(100);
    let ctx = context(&model);
    assert_eq!(ctx.connection, ConnectionPosture::Disconnected);
    assert_eq!(ctx.result, ResultPosture::None);
    assert!(!action_is_available(&model, &Action::RunBuffer));
    assert!(action_is_available(&model, &Action::OpenPalette));
}

#[test]
fn offline_run_discovery_follows_the_local_psql_parser() {
    let mut model = Model::new(100);
    for (draft, available) in [
        (r"\?", true),
        ("  \\h;\r\n", true),
        (r"\x", true),
        (r#"\x "on""#, true),
        (r"\timing off;", true),
        (r"\watch stop", false),
        (r"\watch 1", false),
        (r"\dt users", false),
        (r"\conninfo", false),
        (r"\timing maybe", false),
        (r"\? extra", false),
        (r"\help", false),
        ("\\?\nSELECT 1;", false),
        ("SELECT 1;\n\\watch", false),
        (r"SELECT '\?' AS literal", false),
        (r#"SELECT "\timing" FROM t"#, false),
        (r"/* \h */", false),
        ("  ", false),
    ] {
        model.editor.set_text(draft);
        assert_eq!(
            action_is_available(&model, &Action::RunBuffer),
            available,
            "{draft:?}"
        );
        assert_eq!(
            palette_actions(&model).contains(&Action::RunBuffer),
            available,
            "{draft:?}"
        );
        assert_eq!(
            hint_actions(&model).first() == Some(&Action::RunBuffer),
            available,
            "{draft:?}"
        );
        assert!(!action_is_available(&model, &Action::RunStatement));
    }
    model.watch = Some(crate::app::model::WatchState {
        sql: "SELECT 1".to_owned(),
        interval_secs: 2,
        iteration: 1,
    });
    for draft in [r"\watch stop", r"\watch OFF;"] {
        model.editor.set_text(draft);
        assert!(action_is_available(&model, &Action::RunBuffer));
    }

    model.editor.set_text(r"\?");
    model.phase = crate::app::model::QueryPhase::Running {
        job: JobId(35),
        statements: 1,
    };
    assert!(!palette_actions(&model).contains(&Action::RunBuffer));
    assert_eq!(hint_actions(&model).first(), Some(&Action::Cancel));
}

#[test]
fn psql_removal_discovery_requires_a_supported_or_recoverable_command() {
    let mut model = Model::new(100);
    let action = Action::RemovePsqlCommand;
    for (sql, available) in [
        ("", false),
        (r"SELECT '\watch' AS label;", false),
        (r#"SELECT "\watch" FROM t;"#, false),
        (r"SELECT $$\watch 2$$;", false),
        (r"SELECT 1; /* \watch 2 */", false),
        (r"SELECT 1; -- \watch 2", false),
        (r"\unknown", false),
        ("SELECT 1;\n\\watch 0", true),
        (r"\x sometimes", true),
        (r"\x sometime else", false),
        ("SELECT 1;\n\\watch 2\nSELECT 3;\n\\watch 0", false),
        (r#"SELECT 1; \watch "OfF""#, false),
        (r"\?", true),
        ("SELECT 1;\r\n\\watch 2\r\n", true),
    ] {
        model.editor.set_text(sql);
        assert_eq!(action_is_available(&model, &action), available, "{sql:?}");
        assert_eq!(
            palette_actions(&model).contains(&action),
            available,
            "{sql:?}"
        );
        assert_eq!(
            action_prerequisite(&model, &action).as_deref(),
            (!available).then_some(crate::app::palette::PSQL_REMOVAL_UNAVAILABLE)
        );
    }
}

#[test]
fn local_formatting_is_discoverable_without_a_connection() {
    let mut model = Model::new(100);
    model.editor.set_text("SELECT 1;");
    assert!(action_is_available(&model, &Action::FormatBuffer));
    assert!(hint_actions(&model).contains(&Action::FormatBuffer));
    assert!(palette_actions(&model).contains(&Action::FormatBuffer));

    model.editor.set_text("");
    assert!(!action_is_available(&model, &Action::FormatBuffer));
    assert_eq!(
        action_prerequisite(&model, &Action::FormatBuffer),
        Some("SQL in the editor".to_owned())
    );
}

#[test]
fn connected_empty_editor_teaches_completion_and_safe_navigation() {
    let mut model = Model::new(100);
    connected(&mut model);
    let hints = hint_actions(&model);
    assert!(hints.contains(&Action::Complete));
    assert!(hints.contains(&Action::FocusNext));
    assert!(!hints.contains(&Action::RunBuffer));
    assert!(hints.len() <= MAX_CONTEXTUAL_HINTS);
}

#[test]
fn plan_actions_are_discoverable_only_for_one_ready_non_explain_statement() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.editor.set_text("SELECT 1;");
    assert!(action_is_available(&model, &Action::ExplainPlan));
    assert!(action_is_available(&model, &Action::AnalyzePlan));
    assert!(hint_actions(&model).contains(&Action::ExplainPlan));
    assert!(palette_actions(&model).contains(&Action::AnalyzePlan));

    model.editor.set_text("EXPLAIN SELECT 1;");
    assert!(!action_is_available(&model, &Action::ExplainPlan));
    assert!(
        action_prerequisite(&model, &Action::ExplainPlan)
            .expect("prerequisite")
            .contains("target statement")
    );

    let mut disconnected = Model::new(100);
    disconnected.editor.set_text("SELECT 1;");
    assert!(!action_is_available(&disconnected, &Action::AnalyzePlan));
    assert_eq!(
        action_prerequisite(&disconnected, &Action::AnalyzePlan),
        Some("connect first".to_owned())
    );

    // Local plan navigation and summary/node/markdown copy track ready plan, collapsed state, scans, joins, parallel, spills, and filter discards.
    for action in [
        Action::PlanJumpHotspot,
        Action::PlanJumpEstimateMismatch,
        Action::PlanJumpSeqScan,
        Action::PlanJumpNestedLoop,
        Action::PlanJumpIndexScan,
        Action::PlanJumpParallel,
        Action::PlanJumpSort,
        Action::PlanJumpHash,
        Action::PlanJumpBufferRead,
        Action::PlanJumpCte,
        Action::PlanJumpBitmapScan,
        Action::PlanJumpAggregate,
        Action::PlanJumpMergeJoin,
        Action::PlanJumpMaterialize,
        Action::PlanJumpAppend,
        Action::PlanJumpLimit,
        Action::PlanJumpModifyTable,
        Action::PlanJumpFunctionScan,
        Action::PlanJumpTidScan,
        Action::PlanJumpWindow,
        Action::PlanJumpMultiLoop,
        Action::PlanJumpSubqueryScan,
        Action::PlanJumpSetOp,
        Action::PlanJumpLockRows,
        Action::PlanJumpValuesScan,
        Action::PlanJumpUnique,
        Action::PlanJumpResult,
        Action::PlanJumpProjectSet,
        Action::PlanJumpRecursiveUnion,
        Action::PlanJumpWorkTableScan,
        Action::PlanJumpSampleScan,
        Action::PlanJumpTableFunction,
        Action::PlanJumpGroup,
        Action::PlanJumpMemoize,
        Action::PlanJumpIncrementalSort,
        Action::PlanJumpSubplan,
        Action::PlanJumpIndexOnlyScan,
        Action::PlanJumpGather,
        Action::PlanJumpMergeAppend,
        Action::PlanJumpAntiJoin,
        Action::PlanJumpSemiJoin,
        Action::PlanJumpOuterJoin,
        Action::PlanJumpHeapFetches,
        Action::PlanJumpLossyBitmap,
        Action::PlanJumpWorkerShortfall,
        Action::PlanJumpNeverExecuted,
        Action::PlanJumpDiskSpill,
        Action::PlanJumpFilterDiscard,
        Action::PlanExpandAll,
        Action::PlanCollapseAll,
        Action::CopyPlanSummary,
        Action::CopyPlanNode,
        Action::CopyPlanMarkdown,
        Action::CopyPlanJson,
        Action::CopyPlanCsv,
        Action::CopyPlanTsv,
        Action::CopyPlanYaml,
        Action::CopyPlanNdjson,
        Action::CopyPlanMermaid,
        Action::CopyPlanDot,
        Action::CopyPlanToml,
        Action::CopyPlanXml,
        Action::CopyPlanHtml,
        Action::CopyPlanAscii,
        Action::CopyPlanTree,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
        assert_eq!(palette_group(&action), "Results");
    }

    let json = concat!(
        r#"[{"Plan":{"Node Type":"Nested Loop","Total Cost":15.0,"Plan Rows":5,"Actual Total Time":10.0,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Sort","Total Cost":8.0,"Plan Rows":1,"Actual Total Time":5.0,"Actual Rows":100,"Actual Loops":1,"Sort Space Type":"Disk","Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"items","Total Cost":4.0,"Plan Rows":5,"Actual Total Time":2.0,"Actual Rows":5,"Actual Loops":1,"Rows Removed by Filter":42}"#,
        r#"]}]}}]"#,
    );
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(json, true).expect("plan"));
    assert!(action_is_available(&model, &Action::PlanJumpHotspot));
    assert!(action_is_available(
        &model,
        &Action::PlanJumpEstimateMismatch
    ));
    assert!(action_is_available(&model, &Action::PlanJumpSeqScan));
    assert!(action_is_available(&model, &Action::PlanJumpNestedLoop));
    assert!(!action_is_available(&model, &Action::PlanJumpIndexScan));
    assert!(!action_is_available(&model, &Action::PlanJumpParallel));
    assert!(action_is_available(&model, &Action::PlanJumpDiskSpill));
    assert!(action_is_available(&model, &Action::PlanJumpFilterDiscard));
    assert!(action_is_available(&model, &Action::PlanCollapseAll));
    assert!(action_is_available(&model, &Action::CopyPlanSummary));
    assert!(action_is_available(&model, &Action::CopyPlanNode));
    assert!(action_is_available(&model, &Action::CopyPlanMarkdown));
    assert!(!action_is_available(&model, &Action::PlanExpandAll));

    model.plan.collapse_all();
    assert!(action_is_available(&model, &Action::PlanExpandAll));

    let parallel_index_json = concat!(
        r#"[{"Plan":{"Node Type":"Gather","Total Cost":20.0,"Workers Planned":2,"Plans":["#,
        r#"{"Node Type":"Index Only Scan","Relation Name":"items","Index Name":"items_pk","Total Cost":10.0}"#,
        r#"]}}]"#,
    );
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(parallel_index_json, false).expect("plan"));
    assert!(!action_is_available(&model, &Action::PlanJumpNestedLoop));
    assert!(action_is_available(&model, &Action::PlanJumpIndexScan));
    assert!(action_is_available(&model, &Action::PlanJumpParallel));
    assert!(!action_is_available(&model, &Action::PlanJumpSort));
    assert!(!action_is_available(&model, &Action::PlanJumpHash));
    assert!(!action_is_available(&model, &Action::PlanJumpBufferRead));
    assert!(action_is_available(&model, &Action::CopyPlanJson));

    let sort_hash_buf_json = concat!(
        r#"[{"Plan":{"Node Type":"Sort","Total Cost":50.0,"Temp Read Blocks":2,"Plans":["#,
        r#"{"Node Type":"HashAggregate","Total Cost":20.0,"Shared Read Blocks":4}"#,
        r#"]}}]"#,
    );
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(sort_hash_buf_json, true).expect("plan"));
    assert!(action_is_available(&model, &Action::PlanJumpSort));
    assert!(action_is_available(&model, &Action::PlanJumpHash));
    assert!(action_is_available(&model, &Action::PlanJumpBufferRead));
    assert!(action_is_available(&model, &Action::CopyPlanJson));

    let cte_bitmap_agg_json = concat!(
        r#"[{"Plan":{"Node Type":"Aggregate","Total Cost":100.0,"Plans":["#,
        r#"{"Node Type":"CTE Scan","CTE Name":"base","Total Cost":80.0,"Plans":["#,
        r#"{"Node Type":"Bitmap Heap Scan","Relation Name":"items","Total Cost":40.0}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(cte_bitmap_agg_json, false).expect("plan"));
    assert!(action_is_available(&model, &Action::PlanJumpCte));
    assert!(action_is_available(&model, &Action::PlanJumpBitmapScan));
    assert!(action_is_available(&model, &Action::PlanJumpAggregate));
    assert!(action_is_available(&model, &Action::CopyPlanCsv));

    let merge_mat_append_json = concat!(
        r#"[{"Plan":{"Node Type":"Merge Join","Total Cost":100.0,"Plans":["#,
        r#"{"Node Type":"Materialize","Total Cost":50.0,"Plans":["#,
        r#"{"Node Type":"Append","Total Cost":25.0}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(merge_mat_append_json, false).expect("plan"),
    );
    assert!(action_is_available(&model, &Action::PlanJumpMergeJoin));
    assert!(action_is_available(&model, &Action::PlanJumpMaterialize));
    assert!(action_is_available(&model, &Action::PlanJumpAppend));
    assert!(action_is_available(&model, &Action::CopyPlanTsv));

    let limit_modify_func_json = concat!(
        r#"[{"Plan":{"Node Type":"Limit","Total Cost":100.0,"Plans":["#,
        r#"{"Node Type":"ModifyTable","Operation":"Delete","Total Cost":80.0,"Plans":["#,
        r#"{"Node Type":"Function Scan","Total Cost":25.0}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(limit_modify_func_json, false).expect("plan"),
    );
    assert!(action_is_available(&model, &Action::PlanJumpLimit));
    assert!(action_is_available(&model, &Action::PlanJumpModifyTable));
    assert!(action_is_available(&model, &Action::PlanJumpFunctionScan));
    assert!(action_is_available(&model, &Action::CopyPlanYaml));

    let tid_window_loop_json = concat!(
        r#"[{"Plan":{"Node Type":"WindowAgg","Total Cost":55.0,"Plan Rows":5,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Tid Scan","Relation Name":"orders","Total Cost":12.0,"Plan Rows":2,"Actual Rows":2,"Actual Loops":3}"#,
        r#"]}}]"#,
    );
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(tid_window_loop_json, true).expect("plan"));
    assert!(action_is_available(&model, &Action::PlanJumpTidScan));
    assert!(action_is_available(&model, &Action::PlanJumpWindow));
    assert!(action_is_available(&model, &Action::PlanJumpMultiLoop));
    assert!(action_is_available(&model, &Action::CopyPlanNdjson));

    let sub_setop_lock_json = concat!(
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
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(sub_setop_lock_json, false).expect("plan"));
    assert!(action_is_available(&model, &Action::PlanJumpSubqueryScan));
    assert!(action_is_available(&model, &Action::PlanJumpSetOp));
    assert!(action_is_available(&model, &Action::PlanJumpLockRows));
    assert!(action_is_available(&model, &Action::CopyPlanMermaid));
    assert!(action_is_available(&model, &Action::CopyPlanDot));

    let values_unique_result_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Result","Total Cost":20.0,"Plan Rows":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Unique","Total Cost":15.0,"Plan Rows":2,"Plans":["#,
        r#"{"Node Type":"Values Scan","Relation Name":"*VALUES*","Total Cost":5.0,"Plan Rows":2}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(values_unique_result_json, false).expect("plan"),
    );
    assert!(action_is_available(&model, &Action::PlanJumpValuesScan));
    assert!(action_is_available(&model, &Action::PlanJumpUnique));
    assert!(action_is_available(&model, &Action::PlanJumpResult));
    assert!(action_is_available(&model, &Action::CopyPlanDot));
    assert!(action_is_available(&model, &Action::CopyPlanToml));

    let project_set_recursive_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Recursive Union","Total Cost":30.0,"Plan Rows":10,"#,
        r#""Plans":["#,
        r#"{"Node Type":"ProjectSet","Total Cost":5.0,"Plan Rows":3},"#,
        r#"{"Node Type":"WorkTable Scan","Relation Name":"r","Total Cost":12.0,"Plan Rows":7}"#,
        r#"]}}]"#,
    );
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(project_set_recursive_json, false).expect("plan"),
    );
    assert!(action_is_available(&model, &Action::PlanJumpProjectSet));
    assert!(action_is_available(&model, &Action::PlanJumpRecursiveUnion));
    assert!(action_is_available(&model, &Action::PlanJumpWorkTableScan));
    assert!(action_is_available(&model, &Action::CopyPlanToml));

    let sample_tbl_group_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Group","Total Cost":12.0,"Plan Rows":5,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Sample Scan","Relation Name":"orders","Sampling Method":"system","Total Cost":4.0,"Plan Rows":3},"#,
        r#"{"Node Type":"Table Function Scan","Table Function Name":"xmltable","Total Cost":2.0,"Plan Rows":2}"#,
        r#"]}}]"#,
    );
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(sample_tbl_group_json, false).expect("plan"),
    );
    assert!(action_is_available(&model, &Action::PlanJumpSampleScan));
    assert!(action_is_available(&model, &Action::PlanJumpTableFunction));
    assert!(action_is_available(&model, &Action::PlanJumpGroup));
    assert!(action_is_available(&model, &Action::CopyPlanXml));

    let memoize_inc_sub_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Incremental Sort","Total Cost":15.0,"Plan Rows":5,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Memoize","Total Cost":8.0,"Plan Rows":5},"#,
        r#"{"Node Type":"Aggregate","Subplan Name":"SubPlan 1","Total Cost":4.0,"Plan Rows":1}"#,
        r#"]}}]"#,
    );
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(memoize_inc_sub_json, false).expect("plan"));
    assert!(action_is_available(&model, &Action::PlanJumpMemoize));
    assert!(action_is_available(
        &model,
        &Action::PlanJumpIncrementalSort
    ));
    assert!(action_is_available(&model, &Action::PlanJumpSubplan));
    assert!(action_is_available(&model, &Action::CopyPlanHtml));

    let ios_gather_merge_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Merge Append","Total Cost":25.0,"Plan Rows":10,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Gather","Total Cost":15.0,"Plan Rows":5,"Plans":[{"Node Type":"Index Only Scan","Total Cost":5.0,"Plan Rows":5}]}"#,
        r#"]}}]"#,
    );
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(ios_gather_merge_json, false).expect("plan"),
    );
    assert!(action_is_available(&model, &Action::PlanJumpIndexOnlyScan));
    assert!(action_is_available(&model, &Action::PlanJumpGather));
    assert!(action_is_available(&model, &Action::PlanJumpMergeAppend));
    assert!(action_is_available(&model, &Action::CopyPlanAscii));

    let anti_semi_outer_json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Hash Join","Join Type":"Left","Total Cost":25.0,"Plan Rows":10,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Hash Join","Join Type":"Anti","Total Cost":15.0,"Plan Rows":5},"#,
        r#"{"Node Type":"Hash Join","Join Type":"Semi","Total Cost":8.0,"Plan Rows":4}"#,
        r#"]}}]"#,
    );
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(anti_semi_outer_json, false).expect("plan"));
    assert!(action_is_available(&model, &Action::PlanJumpAntiJoin));
    assert!(action_is_available(&model, &Action::PlanJumpSemiJoin));
    assert!(action_is_available(&model, &Action::PlanJumpOuterJoin));
    assert!(action_is_available(&model, &Action::CopyPlanTree));
}

#[test]
fn hint_ordering_changes_with_results_and_object_focus() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.editor.set_text("SELECT 1;");

    model.focus = Focus::Results;
    assert_eq!(context(&model).result, ResultPosture::None);
    assert!(!hint_actions(&model).contains(&Action::Move(Direction::Down)));

    model.last_execution = Some(rows_execution());
    let result_hints = hint_actions(&model);
    assert_eq!(result_hints.first(), Some(&Action::Move(Direction::Down)));
    assert!(result_hints.contains(&Action::CopyValue));
    assert!(palette_actions(&model).contains(&Action::CopyValue));
    assert!(action_is_available(&model, &Action::Move(Direction::Down)));

    model.sidebar_visible = true;
    model.focus = Focus::Objects;
    assert_eq!(context(&model).objects, ObjectPosture::Empty);
    assert_eq!(hint_actions(&model).first(), Some(&Action::ReloadObjects));

    model.tree.begin_loading();
    assert_eq!(context(&model).objects, ObjectPosture::Loading);
    assert!(!hint_actions(&model).contains(&Action::ReloadObjects));

    model.tree.set_schemas(vec![crate::postgres::SchemaSummary {
        name: "public".to_owned(),
        usable: true,
        counts: std::collections::BTreeMap::new(),
    }]);
    assert_eq!(context(&model).objects, ObjectPosture::Populated);
    let object_hints = hint_actions(&model);
    assert_eq!(object_hints.first(), Some(&Action::Activate));
    assert!(action_is_available(&model, &Action::Activate));
    assert!(object_hints.contains(&Action::StartFilter));
    assert!(object_hints.len() <= MAX_CONTEXTUAL_HINTS);
}

#[test]
fn unusable_connection_postures_never_offer_to_run_plain_sql() {
    let mut model = Model::new(100);
    model.editor.set_text("SELECT 1;");
    for connection in [
        ConnectionState::Connecting {
            step: crate::app::model::ConnectingStep::ServerHandshake,
            target: String::new(),
        },
        ConnectionState::Lost {
            info: Box::new(SessionInfo {
                target: "app@localhost:5432/orders".into(),
                database: "orders".into(),
                user: "app".into(),
                server_version: "18.6".into(),
                backend_pid: "42".into(),
                search_path: "public".into(),
                read_only: false,
                tls: TlsState::Disabled,
                environment: Environment::Local,
                statement_timeout: None,
                lock_timeout: None,
                idle_in_transaction_session_timeout: None,
            }),
        },
        ConnectionState::Failed(Box::new(crate::diagnostics::Diagnostic::new(
            crate::diagnostics::DiagnosticKind::Connection,
            "unreachable",
            "connecting",
        ))),
    ] {
        model.connection = connection;
        assert!(!action_is_available(&model, &Action::RunBuffer));
        assert!(!hint_actions(&model).contains(&Action::RunBuffer));
    }
}

#[test]
fn busy_results_prioritise_cancellation_and_rows_teach_grid_actions() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Results;
    model.phase = crate::app::model::QueryPhase::Running {
        job: JobId(1),
        statements: 1,
    };
    assert_eq!(context(&model).result, ResultPosture::Running);
    assert_eq!(hint_actions(&model).first(), Some(&Action::Cancel));
    assert!(palette_actions(&model).contains(&Action::Cancel));

    model.phase = crate::app::model::QueryPhase::CancellationRequested { job: JobId(1) };
    assert_eq!(context(&model).result, ResultPosture::Running);
    assert!(!hint_actions(&model).contains(&Action::Cancel));
    assert!(!palette_actions(&model).contains(&Action::Cancel));

    model.phase = crate::app::model::QueryPhase::Idle;
    model.last_execution = Some(rows_execution());
    let hints = hint_actions(&model);
    assert_eq!(context(&model).result, ResultPosture::Rows);
    assert!(hints.contains(&Action::CopyValue));
    assert!(hints.contains(&Action::ToggleInspector));
    assert!(hints.contains(&Action::StartFilter));
    assert!(hints.len() <= MAX_CONTEXTUAL_HINTS);
}

#[test]
fn column_resize_is_discoverable_only_for_a_retained_result() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());

    assert!(action_is_available(&model, &Action::NarrowColumn));
    assert!(action_is_available(&model, &Action::WidenColumn));
    assert_eq!(action_prerequisite(&model, &Action::NarrowColumn), None);

    model.focus = Focus::Editor;
    assert!(!action_is_available(&model, &Action::NarrowColumn));
    assert_eq!(
        action_prerequisite(&model, &Action::NarrowColumn),
        Some("focus the Results pane".to_owned())
    );

    model.focus = Focus::Results;
    model.last_execution = None;
    assert!(!action_is_available(&model, &Action::WidenColumn));
    assert_eq!(
        action_prerequisite(&model, &Action::WidenColumn),
        Some("a retained result column to resize".to_owned())
    );
}

#[test]
fn cell_update_is_discoverable_only_for_a_retained_read_write_result_source() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    model.last_sql = Some("SELECT value FROM public.orders".into());
    assert!(action_is_available(&model, &Action::GenerateCellUpdate));
    assert!(hint_actions(&model).contains(&Action::GenerateCellUpdate));
    assert!(palette_actions(&model).contains(&Action::GenerateCellUpdate));

    let mut info = model.connection.info().expect("connection").clone();
    info.environment = Environment::Production;
    model.connection = ConnectionState::Connected(Box::new(info));
    assert!(!action_is_available(&model, &Action::GenerateCellUpdate));
    assert_eq!(
        action_prerequisite(&model, &Action::GenerateCellUpdate),
        Some("a connection not classified as production".into())
    );

    // What stops it now comes before what would stop it next.
    model.transaction = TransactionState::Failed;
    assert_eq!(
        action_prerequisite(&model, &Action::GenerateCellUpdate),
        Some("run ROLLBACK first".into())
    );
    let info = Box::new(model.connection.info().expect("connection").clone());
    model.connection = ConnectionState::Lost { info };
    assert_eq!(
        action_prerequisite(&model, &Action::GenerateCellUpdate),
        Some("connect to PostgreSQL first".into())
    );
}

#[test]
fn an_explain_without_a_space_is_an_explain() {
    for sql in [
        "EXPLAIN(ANALYZE) SELECT 1",
        "/* a */ explain (COSTS off) SELECT 1",
    ] {
        assert!(is_explain_statement(sql), "{sql}");
    }
    assert!(!is_explain_statement("SELECT 1"));
    assert!(!is_explain_statement("(SELECT 1)"));
}

#[test]
fn retained_result_refresh_uses_only_the_retained_single_read_source() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    model.last_sql = Some("SELECT value FROM public.orders".into());

    assert_eq!(
        retained_result_refresh_source(&model),
        Ok("SELECT value FROM public.orders".to_owned())
    );
    assert!(action_is_available(&model, &Action::RefreshResult));
    assert_eq!(hint_actions(&model).first(), Some(&Action::RefreshResult));
    assert!(palette_actions(&model).contains(&Action::RefreshResult));

    // Refresh is tied to the completed execution, never to whatever the
    // editor happens to contain now.
    model.editor.set_text("UPDATE editor_only SET value = 1;");
    assert!(action_is_available(&model, &Action::RefreshResult));

    for (source, prerequisite) in [
        (
            "SELECT value FROM public.orders; SELECT id FROM public.orders;",
            "one retained statement",
        ),
        ("UPDATE public.orders SET value = 1;", "writes"),
        (
            "ALTER TABLE public.orders ADD COLUMN note text;",
            "changes structure",
        ),
        ("DO $$ BEGIN PERFORM 1; END $$;", "writes"),
    ] {
        model.last_sql = Some(source.to_owned());
        assert!(
            !action_is_available(&model, &Action::RefreshResult),
            "{source}"
        );
        assert!(
            action_prerequisite(&model, &Action::RefreshResult)
                .expect("refresh prerequisite")
                .contains(prerequisite),
            "{source}"
        );
    }

    // A completed result with no rows is still a retained result and can
    // be refreshed when its source is a single read.
    model.last_sql = Some("SELECT value FROM public.orders;".into());
    model.last_execution.as_mut().expect("execution").statements[0]
        .result_set
        .as_mut()
        .expect("result")
        .rows
        .clear();
    assert!(action_is_available(&model, &Action::RefreshResult));
}

#[test]
fn filtered_empty_and_failed_transaction_are_distinct() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.last_execution = Some(rows_execution());
    model.result_filter = "missing".into();
    assert_eq!(context(&model).result, ResultPosture::FilteredEmpty);

    model.transaction = TransactionState::Failed;
    assert_eq!(context(&model).result, ResultPosture::FailedTransaction);
    let note = palette_note(&model);
    assert!(note.contains("ROLLBACK"), "{note}");
}

#[test]
fn recovery_actions_are_available_only_with_a_banner() {
    let mut model = Model::new(100);
    for action in [Action::RestoreSession, Action::DiscardRecovery] {
        assert!(!action_is_available(&model, &action));
        assert_eq!(
            action_prerequisite(&model, &action),
            Some("an unrecovered crash session journal".to_owned())
        );
        assert_eq!(palette_group(&action), "Files/History");
    }

    let journal =
        crate::recovery::RecoveryJournal::from_buffers(&model.buffers, "test-session", false);
    model.recovery_banner = Some(journal);

    for action in [Action::RestoreSession, Action::DiscardRecovery] {
        assert!(action_is_available(&model, &action));
        assert_eq!(action_prerequisite(&model, &action), None);
    }
}

#[test]
fn palette_note_names_prerequisites_without_doing_work() {
    let model = Model::new(100);
    let before = model.clone();
    let note = palette_note(&model);
    assert!(note.contains("Connect before running SQL."), "{note}");
    assert!(note.contains("SQL in the editor"), "{note}");
    assert_eq!(model.focus, before.focus);
    assert_eq!(model.editor.text(), before.editor.text());
}

#[test]
fn undo_and_redo_follow_the_focused_editor_history() {
    let mut model = Model::new(100);
    let available = |model: &Model| {
        let actions = palette_actions(model);
        (
            actions.contains(&Action::Undo),
            actions.contains(&Action::Redo),
        )
    };
    assert_eq!(available(&model), (false, false));
    assert_eq!(palette_group(&Action::Undo), "Editor");
    assert_eq!(palette_group(&Action::Redo), "Editor");

    model.editor.set_text(r"\dt");
    model.editor.set_text("");
    assert_eq!(available(&model), (true, false));
    model.editor.undo();
    assert_eq!(available(&model), (true, true));
    model.focus = Focus::Results;
    assert_eq!(available(&model), (false, false));
    model.focus = Focus::Editor;
    model.editor.undo();
    assert_eq!(available(&model), (false, true));
    model.editor.redo();
    assert_eq!(available(&model), (true, true));
}

#[test]
fn editor_line_ops_and_jump_are_discoverable_when_editor_is_focused() {
    let mut model = Model::new(100);
    let actions = [
        Action::ToggleLineComment,
        Action::DuplicateLine,
        Action::MoveLineUp,
        Action::MoveLineDown,
        Action::JumpToLine,
    ];
    for action in &actions {
        assert!(action_is_available(&model, action));
        assert!(palette_actions(&model).contains(action));
        assert_eq!(palette_group(action), "Editor");
        assert_eq!(action_prerequisite(&model, action), None);
    }

    model.focus = Focus::Results;
    for action in &actions {
        assert!(!action_is_available(&model, action));
        assert!(!palette_actions(&model).contains(action));
        assert_eq!(
            action_prerequisite(&model, action),
            Some("focus the editor".to_owned())
        );
    }
}

#[test]
fn quick_stats_and_sql_copy_actions_are_discoverable_only_with_retained_results_focus() {
    let mut model = Model::new(100);
    connected(&mut model);
    let actions = [
        Action::ToggleColumnStats,
        Action::FilterBySelectedCell,
        Action::InsertCellWhereClause,
        Action::InsertColumnInList,
        Action::CopyRowAsJson,
    ];
    for action in &actions {
        assert!(!action_is_available(&model, action));
        assert_eq!(palette_group(action), "Results");
        assert!(action_prerequisite(&model, action).is_some());
    }

    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    for action in &actions {
        assert!(action_is_available(&model, action), "{action:?}");
        assert!(palette_actions(&model).contains(action), "{action:?}");
        assert_eq!(action_prerequisite(&model, action), None);
    }
}

#[test]
fn set_search_path_is_discoverable_only_when_usable_and_not_failed_tx() {
    let mut disconnected = Model::new(100);
    assert!(!action_is_available(&disconnected, &Action::SetSearchPath));
    assert_eq!(palette_group(&Action::SetSearchPath), "Session");
    assert_eq!(
        action_prerequisite(&disconnected, &Action::SetSearchPath),
        Some("connect first".to_owned())
    );

    connected(&mut disconnected);
    assert!(action_is_available(&disconnected, &Action::SetSearchPath));
    assert!(palette_actions(&disconnected).contains(&Action::SetSearchPath));

    disconnected.transaction = TransactionState::Failed;
    assert!(!action_is_available(&disconnected, &Action::SetSearchPath));
    assert!(
        action_prerequisite(&disconnected, &Action::SetSearchPath)
            .expect("prereq")
            .contains("ROLLBACK")
    );
}

#[test]
fn object_quick_sql_actions_reflect_relation_kind_and_loaded_columns() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Objects;

    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".to_owned(),
        name: "orders".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![table.clone()];
    model.tree.selected = 0;

    // Unexpanded table allows SELECT preview and count(*), not INSERT/column-list.
    assert!(action_is_available(&model, &Action::ObjectSelectPreview));
    assert!(action_is_available(&model, &Action::ObjectCountRows));
    assert!(!action_is_available(&model, &Action::ObjectInsertTemplate));
    assert!(!action_is_available(&model, &Action::ObjectColumnList));
    assert_eq!(palette_group(&Action::ObjectSelectPreview), "Objects");

    // Expanding table columns enables INSERT template and column list.
    table.loaded = true;
    table.expanded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "id".to_owned(),
        data_type: "bigint".to_owned(),
        nullable: false,
        primary_key: true,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    assert!(action_is_available(&model, &Action::ObjectInsertTemplate));
    assert!(action_is_available(&model, &Action::ObjectColumnList));

    // A View with loaded columns supports preview/count/column-list, not INSERT.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "recent_orders".to_owned(),
        readable: true,
        detail: None,
    }));
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "id".to_owned(),
        data_type: "bigint".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    assert!(action_is_available(&model, &Action::ObjectSelectPreview));
    assert!(action_is_available(&model, &Action::ObjectCountRows));
    assert!(!action_is_available(&model, &Action::ObjectInsertTemplate));
    assert!(action_is_available(&model, &Action::ObjectColumnList));
}

#[test]
fn transaction_control_actions_track_connection_and_transaction_state() {
    let mut model = Model::new(100);
    let all = [
        Action::BeginTransaction,
        Action::CommitTransaction,
        Action::RollbackTransaction,
        Action::CreateSavepoint,
        Action::RollbackToSavepoint,
        Action::ReleaseSavepoint,
    ];
    for action in &all {
        assert!(!action_is_available(&model, action));
        assert_eq!(palette_group(action), "Session");
        assert_eq!(
            action_prerequisite(&model, action),
            Some("connect first".to_owned())
        );
    }

    // Connected + Autocommit: only BeginTransaction is available.
    connected(&mut model);
    assert!(action_is_available(&model, &Action::BeginTransaction));
    assert!(palette_actions(&model).contains(&Action::BeginTransaction));
    for action in &all[1..] {
        assert!(!action_is_available(&model, action), "{action:?}");
    }

    // Open transaction: Commit, Rollback, CreateSavepoint, RollbackToSavepoint, ReleaseSavepoint.
    model.transaction = TransactionState::Open;
    assert!(!action_is_available(&model, &Action::BeginTransaction));
    for action in &all[1..] {
        assert!(action_is_available(&model, action), "{action:?}");
        assert!(palette_actions(&model).contains(action), "{action:?}");
    }

    // Failed transaction: Rollback and RollbackToSavepoint stay available for recovery.
    model.transaction = TransactionState::Failed;
    assert!(!action_is_available(&model, &Action::BeginTransaction));
    assert!(!action_is_available(&model, &Action::CommitTransaction));
    assert!(!action_is_available(&model, &Action::CreateSavepoint));
    assert!(!action_is_available(&model, &Action::ReleaseSavepoint));
    assert!(action_is_available(&model, &Action::RollbackTransaction));
    assert!(action_is_available(&model, &Action::RollbackToSavepoint));
}

#[test]
fn statement_outline_requires_editor_text_and_works_offline() {
    let mut model = Model::new(100);
    assert_eq!(palette_group(&Action::StatementOutline), "Editor");
    assert!(!action_is_available(&model, &Action::StatementOutline));
    assert_eq!(
        action_prerequisite(&model, &Action::StatementOutline),
        Some("write SQL in the editor first".to_owned())
    );

    model.editor.set_text("SELECT 1;");
    assert!(action_is_available(&model, &Action::StatementOutline));
    assert!(palette_actions(&model).contains(&Action::StatementOutline));
}

#[test]
fn row_insert_and_retained_copy_actions_track_results_focus() {
    let mut model = Model::new(100);
    let all = [
        Action::InsertRowSql,
        Action::CopyRowAsCsv,
        Action::CopyRowAsMarkdown,
        Action::CopyTableAsMarkdown,
    ];
    for action in &all {
        assert!(!action_is_available(&model, action), "{action:?}");
        assert_eq!(palette_group(action), "Results");
    }

    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    for action in &all {
        assert!(action_is_available(&model, action), "{action:?}");
        assert!(palette_actions(&model).contains(action), "{action:?}");
    }
}

#[test]
fn live_session_timeout_and_readonly_actions_track_connection_and_tx_state() {
    let mut model = Model::new(100);
    let timeouts = [
        Action::SetStatementTimeout,
        Action::SetLockTimeout,
        Action::SetIdleInTxTimeout,
        Action::SetSessionTimezone,
        Action::SetApplicationName,
        Action::SetSessionRole,
        Action::SetWorkMem,
        Action::SetSessionJit,
        Action::SetEnableSeqscan,
        Action::SetEnableIndexscan,
        Action::SetEnableIndexonlyscan,
        Action::SetEnableBitmapscan,
        Action::SetEnableSort,
        Action::SetEnableHashagg,
        Action::SetEnableHashjoin,
        Action::SetEnableNestloop,
        Action::SetEnableMergejoin,
        Action::SetEnableMaterial,
        Action::SetEnableMemoize,
        Action::SetEnableIncrementalSort,
        Action::SetEnableGathermerge,
        Action::SetEnableParallelHash,
        Action::SetEnablePartitionPruning,
        Action::SetParallelWorkers,
        Action::SetJoinCollapseLimit,
        Action::SetFromCollapseLimit,
        Action::SetEnableParallelAppend,
        Action::SetEnablePartitionwiseJoin,
        Action::SetEnablePartitionwiseAggregate,
        Action::SetGeqoThreshold,
        Action::SetEnableTidscan,
        Action::SetEnableAsyncAppend,
        Action::SetGeqo,
        Action::SetDefaultStatisticsTarget,
        Action::SetSeqPageCost,
        Action::SetRandomPageCost,
        Action::SetMaintenanceWorkMem,
        Action::SetEffectiveCacheSize,
        Action::SetPlanCacheMode,
        Action::SetConstraintExclusion,
        Action::SetParallelLeaderParticipation,
        Action::SetHashMemMultiplier,
        Action::SetCpuTupleCost,
        Action::SetParallelSetupCost,
        Action::SetParallelTupleCost,
        Action::SetJitAboveCost,
        Action::SetCpuIndexTupleCost,
        Action::SetCpuOperatorCost,
        Action::SetJitInlineAboveCost,
        Action::SetJitOptimizeAboveCost,
        Action::SetMinParallelTableScanSize,
        Action::SetMinParallelIndexScanSize,
        Action::SetCursorTupleFraction,
        Action::SetGeqoEffort,
        Action::SetJitExpressions,
        Action::SetJitTupleDeforming,
        Action::SetGeqoSelectionBias,
        Action::SetGeqoSeed,
        Action::SetSynchronousCommit,
        Action::SetByteaOutput,
        Action::SetIntervalStyle,
        Action::SetExtraFloatDigits,
        Action::SetClientMinMessages,
        Action::SetQuoteAllIdentifiers,
        Action::SetCheckFunctionBodies,
        Action::SetRowSecurity,
        Action::SetDatestyleOrder,
        Action::SetParallelMaintenanceWorkers,
        Action::SetEffectiveIoConcurrency,
        Action::SetVacuumCostDelay,
    ];
    for action in &timeouts {
        assert!(!action_is_available(&model, action));
        assert_eq!(palette_group(action), "Session");
    }
    assert!(!action_is_available(&model, &Action::ToggleReadOnly));
    assert_eq!(palette_group(&Action::ToggleReadOnly), "Session");

    connected(&mut model);
    for action in &timeouts {
        assert!(action_is_available(&model, action), "{action:?}");
    }
    assert!(action_is_available(&model, &Action::ToggleReadOnly));

    // In Open transaction: a rollback would revert a timeout, so none is offered.
    model.transaction = TransactionState::Open;
    for action in &timeouts {
        assert!(!action_is_available(&model, action), "{action:?}");
    }
    assert!(!action_is_available(&model, &Action::ToggleReadOnly));

    // In Failed transaction: all four require ROLLBACK first.
    model.transaction = TransactionState::Failed;
    for action in &timeouts {
        assert!(!action_is_available(&model, action), "{action:?}");
    }
    assert!(!action_is_available(&model, &Action::ToggleReadOnly));
}

#[test]
fn statement_transforms_are_discoverable_offline_under_editor_group() {
    let mut model = Model::new(100);
    let actions = [
        Action::FormatStatement,
        Action::ToggleStatementComment,
        Action::WrapStatementInCte,
        Action::WrapStatementInCount,
        Action::ToggleStatementLimit,
        Action::ToggleStatementExplain,
        Action::ToggleStatementDistinct,
        Action::ToggleStatementReturning,
        Action::WrapStatementInSubquery,
        Action::WrapStatementInTempTable,
        Action::WrapStatementInJsonAgg,
        Action::WrapStatementInDoBlock,
        Action::WrapStatementInExists,
        Action::WrapStatementInTempView,
        Action::WrapStatementInMaterializedCte,
        Action::ToggleStatementForUpdate,
        Action::WrapStatementInNotMaterializedCte,
        Action::WrapStatementInRowNumber,
        Action::WrapStatementInPrepare,
        Action::ToggleStatementOnConflictDoNothing,
        Action::WrapStatementInNotExists,
        Action::WrapStatementInJsonPretty,
        Action::WrapStatementInExplainJson,
        Action::ToggleStatementFetchFirst,
        Action::WrapStatementInExplainAnalyzeBuffers,
        Action::WrapStatementInRowJson,
        Action::WrapStatementInDistinctCount,
        Action::ToggleStatementOffset,
        Action::WrapStatementInExplainAnalyzeJson,
        Action::WrapStatementInResultChecksum,
        Action::WrapStatementInDeclareCursor,
        Action::ToggleStatementForShare,
        Action::WrapStatementInExplainVerboseSettings,
        Action::WrapStatementInDuplicateRows,
        Action::WrapStatementInTempTableDrop,
        Action::ToggleStatementForNoKeyUpdate,
        Action::WrapStatementInExplainAnalyzeVerbose,
        Action::WrapStatementInSampleRows,
        Action::WrapStatementInDistinctRows,
        Action::ToggleStatementForKeyShare,
        Action::WrapStatementInExplainCostsOff,
        Action::WrapStatementInExplainWal,
        Action::WrapStatementInFirstRow,
        Action::ToggleStatementUnionAll,
        Action::WrapStatementInExplainYaml,
        Action::WrapStatementInExplainNoTiming,
        Action::WrapStatementInExplainXml,
        Action::ToggleStatementNowait,
        Action::WrapStatementInExplainSummary,
        Action::WrapStatementInExplainSettings,
        Action::WrapStatementInExplainVerbose,
        Action::ToggleStatementSkipLocked,
        Action::WrapStatementInExplainBuffers,
        Action::WrapStatementInColumnNulls,
        Action::ToggleStatementIntersectAll,
        Action::ToggleStatementExceptAll,
        Action::ToggleStatementConcurrently,
        Action::ToggleStatementNotValid,
        Action::ToggleStatementIfExists,
        Action::ToggleStatementIfNotExists,
        Action::WrapStatementInTransaction,
        Action::DeleteStatement,
        Action::StripStatementComments,
        Action::MinifyStatement,
        Action::UppercaseStatementKeywords,
        Action::LowercaseStatementKeywords,
        Action::DuplicateStatement,
        Action::CopyStatementSql,
    ];
    for action in &actions {
        assert!(!action_is_available(&model, action), "{action:?}");
        assert_eq!(palette_group(action), "Editor");
    }

    model.editor.set_text("-- comment only");
    assert!(action_is_available(&model, &Action::ToggleStatementComment));
    assert!(!action_is_available(&model, &Action::FormatStatement));
    assert!(!action_is_available(&model, &Action::WrapStatementInCte));
    assert!(!action_is_available(&model, &Action::WrapStatementInCount));
    assert!(!action_is_available(&model, &Action::ToggleStatementLimit));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementExplain
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementDistinct
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementReturning
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInSubquery
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInTempTable
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInJsonAgg
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInDoBlock
    ));
    assert!(!action_is_available(&model, &Action::WrapStatementInExists));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInTempView
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInMaterializedCte
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementForUpdate
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInNotMaterializedCte
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInRowNumber
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInPrepare
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementOnConflictDoNothing
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInNotExists
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInJsonPretty
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainJson
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementFetchFirst
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainAnalyzeBuffers
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInRowJson
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInDistinctCount
    ));
    assert!(!action_is_available(&model, &Action::ToggleStatementOffset));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainAnalyzeJson
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInResultChecksum
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInDeclareCursor
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementForShare
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainVerboseSettings
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInDuplicateRows
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInTempTableDrop
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementForNoKeyUpdate
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainAnalyzeVerbose
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInSampleRows
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInDistinctRows
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementForKeyShare
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainCostsOff
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainWal
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInFirstRow
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementUnionAll
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainYaml
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainNoTiming
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainXml
    ));
    assert!(!action_is_available(&model, &Action::ToggleStatementNowait));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainSummary
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainSettings
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainVerbose
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementSkipLocked
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInExplainBuffers
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInColumnNulls
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementIntersectAll
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementExceptAll
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementConcurrently
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementNotValid
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementIfExists
    ));
    assert!(!action_is_available(
        &model,
        &Action::ToggleStatementIfNotExists
    ));
    assert!(!action_is_available(
        &model,
        &Action::WrapStatementInTransaction
    ));
    assert!(!action_is_available(&model, &Action::DeleteStatement));
    assert!(!action_is_available(
        &model,
        &Action::StripStatementComments
    ));
    assert!(!action_is_available(&model, &Action::MinifyStatement));
    assert!(!action_is_available(
        &model,
        &Action::UppercaseStatementKeywords
    ));
    assert!(!action_is_available(
        &model,
        &Action::LowercaseStatementKeywords
    ));
    assert!(!action_is_available(&model, &Action::DuplicateStatement));
    assert!(!action_is_available(&model, &Action::CopyStatementSql));

    model.editor.set_text("SELECT 1;");
    model.editor.set_cursor(2);
    for action in &actions {
        assert!(action_is_available(&model, action), "{action:?}");
        assert!(palette_actions(&model).contains(action), "{action:?}");
    }
}

#[test]
fn transaction_isolation_actions_require_autocommit_and_discover_cleanly() {
    let mut model = Model::new(100);
    assert!(!action_is_available(&model, &Action::SetSessionIsolation));
    assert!(!action_is_available(
        &model,
        &Action::BeginTransactionWithIsolation
    ));
    assert_eq!(palette_group(&Action::SetSessionIsolation), "Session");
    assert_eq!(
        palette_group(&Action::BeginTransactionWithIsolation),
        "Transaction"
    );

    connected(&mut model);
    assert!(action_is_available(&model, &Action::SetSessionIsolation));
    assert!(action_is_available(
        &model,
        &Action::BeginTransactionWithIsolation
    ));

    model.transaction = TransactionState::Open;
    assert!(!action_is_available(&model, &Action::SetSessionIsolation));
    assert!(!action_is_available(
        &model,
        &Action::BeginTransactionWithIsolation
    ));
    assert!(
        action_prerequisite(&model, &Action::SetSessionIsolation)
            .is_some_and(|msg| msg.contains("COMMIT or ROLLBACK"))
    );
    assert!(
        action_prerequisite(&model, &Action::BeginTransactionWithIsolation)
            .is_some_and(|msg| msg.contains("already inside"))
    );

    model.transaction = TransactionState::Failed;
    assert!(!action_is_available(&model, &Action::SetSessionIsolation));
    assert!(!action_is_available(
        &model,
        &Action::BeginTransactionWithIsolation
    ));
}

#[test]
fn object_quick_update_delete_and_name_actions_discover_safely() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Editor;
    for action in [
        Action::ObjectUpdateTemplate,
        Action::ObjectDeleteTemplate,
        Action::ObjectInsertQualifiedName,
        Action::ObjectCopyQualifiedName,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
        assert_eq!(palette_group(&action), "Objects");
    }

    model.focus = Focus::Objects;
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".to_owned(),
        name: "orders".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![table.clone()];
    model.tree.selected = 0;

    // Unexpanded table allows DELETE, insert-name, copy-name, not UPDATE.
    assert!(!action_is_available(&model, &Action::ObjectUpdateTemplate));
    assert!(action_is_available(&model, &Action::ObjectDeleteTemplate));
    assert!(action_is_available(
        &model,
        &Action::ObjectInsertQualifiedName
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectCopyQualifiedName
    ));

    // PK-only table still has no updatable non-key columns for UPDATE.
    table.loaded = true;
    table.expanded = true;
    let id_col = ColumnInfo {
        name: "id".to_owned(),
        data_type: "bigint".to_owned(),
        nullable: false,
        primary_key: true,
        default: None,
        requires_default_on_insert: true,
    };
    table.children = vec![Node::new(NodeKind::Column(id_col.clone()))];
    model.tree.roots = vec![table.clone()];
    assert!(!action_is_available(&model, &Action::ObjectUpdateTemplate));

    // Adding an updatable non-PK column enables UPDATE template.
    let status_col = ColumnInfo {
        name: "status".to_owned(),
        data_type: "text".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    };
    table.children.push(Node::new(NodeKind::Column(status_col)));
    model.tree.roots = vec![table];
    assert!(action_is_available(&model, &Action::ObjectUpdateTemplate));

    // Views support name insert/copy, not UPDATE or DELETE.
    let view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_orders".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![view];
    assert!(!action_is_available(&model, &Action::ObjectUpdateTemplate));
    assert!(!action_is_available(&model, &Action::ObjectDeleteTemplate));
    assert!(action_is_available(
        &model,
        &Action::ObjectInsertQualifiedName
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectCopyQualifiedName
    ));
}

#[test]
fn result_table_csv_json_column_values_and_values_cte_discover_in_results() {
    let mut model = Model::new(100);
    connected(&mut model);
    let actions = [
        Action::CopyTableAsCsv,
        Action::CopyTableAsJson,
        Action::CopyColumnValues,
        Action::InsertValuesCte,
    ];
    for action in &actions {
        assert!(!action_is_available(&model, action), "{action:?}");
        assert_eq!(palette_group(action), "Results");
        assert!(action_prerequisite(&model, action).is_some());
    }

    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    for action in &actions {
        assert!(action_is_available(&model, action), "{action:?}");
        assert!(palette_actions(&model).contains(action), "{action:?}");
    }

    // Hiding selected column in a 2-column result disables CopyColumnValues while table actions stay ready.
    let mut two_cols = ResultSet::new(vec!["id".into(), "value".into()], 100);
    two_cols.push(vec![Cell::Text("1".into()), Cell::Text("one".into())]);
    let mut exec = rows_execution();
    exec.statements[0].result_set = Some(two_cols);
    model.last_execution = Some(exec);
    model
        .result_grid
        .reset_for_result(&["id".into(), "value".into()]);
    model.selected_column = 0;
    assert!(model.result_grid.toggle_column(0, 2));
    assert!(!action_is_available(&model, &Action::CopyColumnValues));
    assert!(action_is_available(&model, &Action::CopyTableAsCsv));
}

#[test]
fn result_grid_navigation_and_quick_controls_discover_in_results() {
    let mut model = Model::new(100);
    connected(&mut model);
    let col_actions = [
        Action::JumpToResultColumn,
        Action::SortResultColumn,
        Action::ToggleFreezeFirstColumn,
        Action::ResetResultView,
    ];
    let all_actions = [
        Action::JumpToResultColumn,
        Action::JumpToResultRow,
        Action::SortResultColumn,
        Action::ToggleFreezeFirstColumn,
        Action::ResetResultView,
    ];

    for action in &all_actions {
        assert!(!action_is_available(&model, action), "{action:?}");
        assert_eq!(palette_group(action), "Results");
        assert_eq!(
            action_prerequisite(&model, action),
            Some("focus the Results pane".to_owned())
        );
    }

    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    for action in &all_actions {
        assert!(action_is_available(&model, action), "{action:?}");
        assert!(palette_actions(&model).contains(action), "{action:?}");
        assert_eq!(action_prerequisite(&model, action), None);
    }

    // Filtered-empty hides row jump while keeping column actions available.
    model.result_filter = "no-such-row-value".to_owned();
    assert!(!action_is_available(&model, &Action::JumpToResultRow));
    for action in &col_actions {
        assert!(action_is_available(&model, action), "{action:?}");
    }
    model.result_filter.clear();

    // Open plan view disables all Results grid actions with plan guidance.
    model.plan = crate::app::plan::PlanView::loading(JobId(99), false);
    for action in &all_actions {
        assert!(!action_is_available(&model, action), "{action:?}");
        assert_eq!(
            action_prerequisite(&model, action),
            Some("wait for the query plan".to_owned())
        );
    }
}

#[test]
fn buffer_switcher_statement_nav_and_delete_line_discover_in_editor() {
    let mut model = Model::new(100);
    assert_eq!(palette_group(&Action::SwitchEditorBuffer), "Editor");
    assert_eq!(palette_group(&Action::DuplicateEditorBuffer), "Editor");
    assert_eq!(palette_group(&Action::CloseOtherEditorBuffers), "Editor");
    assert_eq!(palette_group(&Action::NextStatement), "Editor");
    assert_eq!(palette_group(&Action::PrevStatement), "Editor");
    assert_eq!(palette_group(&Action::DeleteLine), "Editor");

    assert!(action_is_available(&model, &Action::SwitchEditorBuffer));
    assert!(action_is_available(&model, &Action::DuplicateEditorBuffer));
    assert!(!action_is_available(
        &model,
        &Action::CloseOtherEditorBuffers
    ));
    assert!(!action_is_available(&model, &Action::NextStatement));
    assert!(!action_is_available(&model, &Action::PrevStatement));
    assert!(action_is_available(&model, &Action::DeleteLine));

    model.editor.set_text("SELECT 1;\nSELECT 2;");
    assert!(action_is_available(&model, &Action::NextStatement));
    assert!(action_is_available(&model, &Action::PrevStatement));

    model.focus = Focus::Results;
    assert!(!action_is_available(&model, &Action::NextStatement));
    assert!(!action_is_available(&model, &Action::PrevStatement));
    assert!(!action_is_available(&model, &Action::DeleteLine));
    assert_eq!(
        action_prerequisite(&model, &Action::DeleteLine),
        Some("focus the editor".to_owned())
    );

    // Opening an unpinned second buffer enables CloseOtherEditorBuffers.
    model.buffers.new_buffer(Some("two.sql".into()), None);
    model.buffers.switch_to(0);
    assert!(action_is_available(
        &model,
        &Action::CloseOtherEditorBuffers
    ));

    // Filling to MAX_EDITOR_BUFFERS disables DuplicateEditorBuffer.
    while model.buffers.count() < crate::buffer::MAX_EDITOR_BUFFERS {
        model.buffers.new_buffer(None, None);
    }
    assert!(!action_is_available(&model, &Action::DuplicateEditorBuffer));
    assert!(
        action_prerequisite(&model, &Action::DuplicateEditorBuffer)
            .expect("prereq")
            .contains("16")
    );
}

#[test]
fn exclude_cell_column_null_and_clear_filter_actions_discover_in_results() {
    let mut model = Model::new(100);
    connected(&mut model);
    let actions = [
        Action::ExcludeBySelectedCell,
        Action::FilterColumnNull,
        Action::FilterColumnNotNull,
        Action::ClearResultFilter,
    ];
    for action in &actions {
        assert!(!action_is_available(&model, action), "{action:?}");
        assert_eq!(palette_group(action), "Results");
        assert!(action_prerequisite(&model, action).is_some());
    }

    model.focus = Focus::Results;
    model.last_execution = Some(rows_execution());
    assert!(action_is_available(&model, &Action::ExcludeBySelectedCell));
    assert!(action_is_available(&model, &Action::FilterColumnNull));
    assert!(action_is_available(&model, &Action::FilterColumnNotNull));
    assert!(!action_is_available(&model, &Action::ClearResultFilter));
    assert_eq!(
        action_prerequisite(&model, &Action::ClearResultFilter),
        Some("an active Results filter".to_owned())
    );

    model.result_filter = "id:!=1".to_owned();
    assert!(action_is_available(&model, &Action::ClearResultFilter));
    assert!(palette_actions(&model).contains(&Action::ClearResultFilter));
}

#[test]
fn object_column_analytics_and_size_actions_discover_by_selection_and_kind() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Objects;

    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".to_owned(),
        name: "orders".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![table.clone()];
    model.tree.selected = 0;

    // Unexpanded table allows TableSize/TableStats/IndexUsage/AnalyzeTemplate/Constraints/Triggers/Policies/Vacuum, not column-dependent actions.
    for action in [
        Action::ObjectTableSize,
        Action::ObjectTableStats,
        Action::ObjectIndexUsage,
        Action::ObjectAnalyzeTemplate,
        Action::ObjectTableConstraints,
        Action::ObjectTableTriggers,
        Action::ObjectTablePolicies,
        Action::ObjectTableGrants,
        Action::ObjectTableIoStats,
        Action::ObjectTablePartitions,
        Action::ObjectTableForeignKeys,
        Action::ObjectTableOptions,
        Action::ObjectTableToast,
        Action::ObjectTableIndexes,
        Action::ObjectTableVacuumStatus,
        Action::ObjectTableColumns,
        Action::ObjectTableRules,
        Action::ObjectTableSequences,
        Action::ObjectTableDependencies,
        Action::ObjectTablePublications,
        Action::ObjectTableExtendedStats,
        Action::ObjectTableIndexIo,
        Action::ObjectTableInheritance,
        Action::ObjectTableReplicaIdentity,
        Action::ObjectTableColumnDefaults,
        Action::ObjectTableBloatEstimate,
        Action::ObjectTableAutovacuumThresholds,
        Action::ObjectTableUnusedIndexes,
        Action::ObjectTableColumnGrants,
        Action::ObjectVacuumTemplate,
    ] {
        assert!(action_is_available(&model, &action), "{action:?}");
        assert_eq!(palette_group(&action), "Objects");
    }
    assert!(!action_is_available(&model, &Action::ObjectSelectLatest));
    assert!(!action_is_available(
        &model,
        &Action::ObjectColumnDistribution
    ));
    assert!(!action_is_available(&model, &Action::ObjectColumnDistinct));
    assert!(!action_is_available(&model, &Action::ObjectColumnNullCheck));
    assert_eq!(palette_group(&Action::ObjectSelectLatest), "Objects");
    assert_eq!(palette_group(&Action::ObjectColumnNullCheck), "Objects");

    // Expanded table with column node selected enables all eight.
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "status".to_owned(),
        data_type: "text".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 0;
    assert!(action_is_available(&model, &Action::ObjectSelectLatest));
    assert!(!action_is_available(
        &model,
        &Action::ObjectColumnDistribution
    ));
    assert!(!action_is_available(&model, &Action::ObjectColumnNullCheck));

    model.tree.selected = 1;
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnDistribution
    ));
    assert!(action_is_available(&model, &Action::ObjectColumnDistinct));
    assert!(action_is_available(&model, &Action::ObjectColumnNullCheck));
    assert!(action_is_available(&model, &Action::ObjectColumnDuplicates));
    assert!(action_is_available(&model, &Action::ObjectTableLocks));
    assert!(action_is_available(&model, &Action::ObjectTableConstraints));
    assert!(action_is_available(&model, &Action::ObjectTableTriggers));
    assert!(action_is_available(&model, &Action::ObjectTablePolicies));
    assert!(action_is_available(&model, &Action::ObjectTableGrants));
    assert!(action_is_available(&model, &Action::ObjectTableIoStats));
    assert!(action_is_available(&model, &Action::ObjectTablePartitions));
    assert!(action_is_available(&model, &Action::ObjectColumnStats));
    assert!(action_is_available(&model, &Action::ObjectTableForeignKeys));
    assert!(action_is_available(&model, &Action::ObjectTableOptions));
    assert!(action_is_available(&model, &Action::ObjectTableToast));
    assert!(action_is_available(&model, &Action::ObjectColumnMinMax));
    assert_eq!(palette_group(&Action::ObjectColumnMinMax), "Objects");
    assert!(action_is_available(&model, &Action::ObjectTableIndexes));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableVacuumStatus
    ));
    assert!(action_is_available(&model, &Action::ObjectTableColumns));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnLengthStats
    ));
    assert_eq!(palette_group(&Action::ObjectColumnLengthStats), "Objects");
    assert!(action_is_available(&model, &Action::ObjectTableRules));
    assert!(action_is_available(&model, &Action::ObjectTableSequences));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableDependencies
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnPercentiles
    ));
    assert_eq!(palette_group(&Action::ObjectColumnPercentiles), "Objects");
    assert!(action_is_available(
        &model,
        &Action::ObjectTablePublications
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableExtendedStats
    ));
    assert!(action_is_available(&model, &Action::ObjectTableIndexIo));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnWhitespaceCheck
    ));
    assert_eq!(palette_group(&Action::ObjectTablePublications), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableExtendedStats), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableIndexIo), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectColumnWhitespaceCheck),
        "Objects"
    );
    assert!(action_is_available(&model, &Action::ObjectTableInheritance));
    assert!(action_is_available(&model, &Action::ObjectTableComments));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableReferencingViews
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnCaseConflicts
    ));
    assert_eq!(palette_group(&Action::ObjectTableInheritance), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableComments), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectTableReferencingViews),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectColumnCaseConflicts), "Objects");
    assert!(action_is_available(
        &model,
        &Action::ObjectTableReplicaIdentity
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnDefaults
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableBloatEstimate
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnCardinality
    ));
    assert_eq!(
        palette_group(&Action::ObjectTableReplicaIdentity),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectTableColumnDefaults), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableBloatEstimate), "Objects");
    assert_eq!(palette_group(&Action::ObjectColumnCardinality), "Objects");
    assert!(action_is_available(
        &model,
        &Action::ObjectTableAutovacuumThresholds
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableUnusedIndexes
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnGrants
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnPatternProfile
    ));
    assert!(action_is_available(&model, &Action::ObjectTableFreezeAge));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableDuplicateIndexes
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableUnindexedFks
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnEmptyVsNull
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableInvalidIndexes
    ));
    assert!(action_is_available(&model, &Action::ObjectTableHotUpdates));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnStorage
    ));
    assert!(action_is_available(&model, &Action::ObjectColumnNonAscii));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableNotValidConstraints
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableDisabledTriggers
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableSeqVsIdxScans
    ));
    assert!(action_is_available(&model, &Action::ObjectColumnRareValues));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableCheckConstraints
    ));
    assert!(action_is_available(&model, &Action::ObjectTableDmlActivity));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnCollations
    ));
    assert!(action_is_available(&model, &Action::ObjectColumnTopLengths));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableExclusionConstraints
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableGeneratedColumns
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTablePartialIndexes
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnPrefixDistribution
    ));
    assert_eq!(
        palette_group(&Action::ObjectTableAutovacuumThresholds),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectTableUnusedIndexes), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableColumnGrants), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectColumnPatternProfile),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectTableFreezeAge), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectTableDuplicateIndexes),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectTableUnindexedFks), "Objects");
    assert_eq!(palette_group(&Action::ObjectColumnEmptyVsNull), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableInvalidIndexes), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableHotUpdates), "Objects");
    assert_eq!(palette_group(&Action::ObjectTableColumnStorage), "Objects");
    assert_eq!(palette_group(&Action::ObjectColumnNonAscii), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectTableNotValidConstraints),
        "Objects"
    );
    assert_eq!(
        palette_group(&Action::ObjectTableDisabledTriggers),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectTableSeqVsIdxScans), "Objects");
    assert_eq!(palette_group(&Action::ObjectColumnRareValues), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectTableCheckConstraints),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectTableDmlActivity), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectTableColumnCollations),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectColumnTopLengths), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectTableExclusionConstraints),
        "Objects"
    );
    assert_eq!(
        palette_group(&Action::ObjectTableGeneratedColumns),
        "Objects"
    );
    assert_eq!(palette_group(&Action::ObjectTablePartialIndexes), "Objects");
    assert_eq!(
        palette_group(&Action::ObjectColumnPrefixDistribution),
        "Objects"
    );
    assert!(action_is_available(&model, &Action::ObjectVacuumTemplate));
    assert!(action_is_available(
        &model,
        &Action::ObjectCreateIndexTemplate
    ));
    assert!(action_is_available(&model, &Action::ObjectCollapseAll));
    assert!(!action_is_available(&model, &Action::ClearObjectFilter));
    model.tree.filter = "status".to_owned();
    assert!(action_is_available(&model, &Action::ClearObjectFilter));
    model.tree.filter.clear();

    // Views support Triggers (INSTEAD OF) and Grants, not sized-relation or table-only actions.
    let view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_orders".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![view];
    model.tree.selected = 0;
    assert!(action_is_available(&model, &Action::ObjectTableTriggers));
    assert!(action_is_available(&model, &Action::ObjectTableGrants));
    assert!(action_is_available(&model, &Action::ObjectTableColumns));
    assert!(action_is_available(&model, &Action::ObjectTableRules));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableDependencies
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnDefaults
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnGrants
    ));
    for action in [
        Action::ObjectTableSize,
        Action::ObjectTableStats,
        Action::ObjectIndexUsage,
        Action::ObjectAnalyzeTemplate,
        Action::ObjectTableConstraints,
        Action::ObjectTablePolicies,
        Action::ObjectTableIoStats,
        Action::ObjectTablePartitions,
        Action::ObjectColumnStats,
        Action::ObjectTableForeignKeys,
        Action::ObjectTableOptions,
        Action::ObjectTableToast,
        Action::ObjectTableIndexes,
        Action::ObjectTableVacuumStatus,
        Action::ObjectTableSequences,
        Action::ObjectTablePublications,
        Action::ObjectTableExtendedStats,
        Action::ObjectTableIndexIo,
        Action::ObjectTableInheritance,
        Action::ObjectTableReplicaIdentity,
        Action::ObjectTableBloatEstimate,
        Action::ObjectTableAutovacuumThresholds,
        Action::ObjectTableUnusedIndexes,
        Action::ObjectVacuumTemplate,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
    }

    // Materialized views support VacuumTemplate, Grants, Options, TOAST, and IoStats, not constraints/triggers/policies/partitions/FKs.
    let matview = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::MaterializedView,
        schema: "public".to_owned(),
        name: "mv_orders".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![matview];
    model.tree.selected = 0;
    assert!(action_is_available(&model, &Action::ObjectVacuumTemplate));
    assert!(action_is_available(&model, &Action::ObjectTableGrants));
    assert!(action_is_available(&model, &Action::ObjectTableIoStats));
    assert!(action_is_available(&model, &Action::ObjectTableOptions));
    assert!(action_is_available(&model, &Action::ObjectTableToast));
    assert!(action_is_available(&model, &Action::ObjectTableIndexes));
    assert!(action_is_available(&model, &Action::ObjectTableColumns));
    assert!(action_is_available(&model, &Action::ObjectTableRules));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableDependencies
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableExtendedStats
    ));
    assert!(action_is_available(&model, &Action::ObjectTableIndexIo));
    assert!(action_is_available(&model, &Action::ObjectTableComments));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableReferencingViews
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnDefaults
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableBloatEstimate
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableColumnGrants
    ));
    assert!(action_is_available(
        &model,
        &Action::ObjectTableUnusedIndexes
    ));
    for action in [
        Action::ObjectTableConstraints,
        Action::ObjectTableTriggers,
        Action::ObjectTablePolicies,
        Action::ObjectTablePartitions,
        Action::ObjectTableForeignKeys,
        Action::ObjectTableVacuumStatus,
        Action::ObjectTableSequences,
        Action::ObjectTablePublications,
        Action::ObjectTableInheritance,
        Action::ObjectTableReplicaIdentity,
        Action::ObjectTableAutovacuumThresholds,
        Action::ObjectColumnStats,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
    }

    // Functions support none of these relation/column builders.
    let func = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Function,
        schema: "public".to_owned(),
        name: "calc_total".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![func];
    model.tree.selected = 0;
    for action in [
        Action::ObjectTableConstraints,
        Action::ObjectTableTriggers,
        Action::ObjectTablePolicies,
        Action::ObjectTableGrants,
        Action::ObjectTableIoStats,
        Action::ObjectTablePartitions,
        Action::ObjectColumnStats,
        Action::ObjectTableForeignKeys,
        Action::ObjectTableOptions,
        Action::ObjectTableToast,
        Action::ObjectColumnMinMax,
        Action::ObjectTableIndexes,
        Action::ObjectTableVacuumStatus,
        Action::ObjectTableColumns,
        Action::ObjectColumnLengthStats,
        Action::ObjectTableRules,
        Action::ObjectTableSequences,
        Action::ObjectTableDependencies,
        Action::ObjectColumnPercentiles,
        Action::ObjectTablePublications,
        Action::ObjectTableExtendedStats,
        Action::ObjectTableIndexIo,
        Action::ObjectColumnWhitespaceCheck,
        Action::ObjectTableInheritance,
        Action::ObjectTableComments,
        Action::ObjectTableReferencingViews,
        Action::ObjectColumnCaseConflicts,
        Action::ObjectTableReplicaIdentity,
        Action::ObjectTableColumnDefaults,
        Action::ObjectTableBloatEstimate,
        Action::ObjectColumnCardinality,
        Action::ObjectTableAutovacuumThresholds,
        Action::ObjectTableUnusedIndexes,
        Action::ObjectTableColumnGrants,
        Action::ObjectColumnPatternProfile,
        Action::ObjectTableFreezeAge,
        Action::ObjectTableDuplicateIndexes,
        Action::ObjectTableUnindexedFks,
        Action::ObjectColumnEmptyVsNull,
        Action::ObjectTableInvalidIndexes,
        Action::ObjectTableHotUpdates,
        Action::ObjectTableColumnStorage,
        Action::ObjectColumnNonAscii,
        Action::ObjectTableNotValidConstraints,
        Action::ObjectTableDisabledTriggers,
        Action::ObjectTableSeqVsIdxScans,
        Action::ObjectColumnRareValues,
        Action::ObjectTableCheckConstraints,
        Action::ObjectTableDmlActivity,
        Action::ObjectTableColumnCollations,
        Action::ObjectColumnTopLengths,
        Action::ObjectTableExclusionConstraints,
        Action::ObjectTableGeneratedColumns,
        Action::ObjectTablePartialIndexes,
        Action::ObjectColumnPrefixDistribution,
        Action::ObjectSelectSample,
        Action::ObjectColumnIndexes,
        Action::ObjectTableVisibilityMap,
        Action::ObjectColumnTimeBuckets,
        Action::ObjectVacuumTemplate,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
    }
}

#[test]
fn result_column_visibility_and_projection_actions_discover_by_state() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Results;
    for action in [
        Action::HideResultColumn,
        Action::ShowAllResultColumns,
        Action::InsertResultColumnName,
        Action::InsertVisibleColumnList,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
        assert_eq!(palette_group(&action), "Results");
    }

    // 0-row result with two columns allows HideResultColumn and both paste actions, not ShowAll.
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(11),
        statements: vec![StatementResult {
            result_set: Some(ResultSet::new(vec!["id".into(), "email".into()], 100)),
            rows_affected: Some(0),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    assert!(action_is_available(&model, &Action::HideResultColumn));
    assert!(!action_is_available(&model, &Action::ShowAllResultColumns));
    assert!(action_is_available(&model, &Action::InsertResultColumnName));
    assert!(action_is_available(
        &model,
        &Action::InsertVisibleColumnList
    ));

    // Hiding one of two columns flips availability to ShowAllResultColumns only.
    model.result_grid.toggle_column(1, 2);
    assert!(!action_is_available(&model, &Action::HideResultColumn));
    assert!(action_is_available(&model, &Action::ShowAllResultColumns));

    // Query plan view blocks all four.
    model.plan = crate::app::plan::PlanView::loading(crate::query::result::JobId(12), false);
    for action in [
        Action::HideResultColumn,
        Action::ShowAllResultColumns,
        Action::InsertResultColumnName,
        Action::InsertVisibleColumnList,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
    }
}

#[test]
fn results_filter_sql_order_by_literal_and_stats_copy_discover_by_state() {
    let mut model = Model::new(100);
    connected(&mut model);
    model.focus = Focus::Editor;
    for action in [
        Action::InsertFilterWhereClause,
        Action::InsertResultOrderBy,
        Action::InsertCellSqlLiteral,
        Action::CopyColumnStats,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
        assert_eq!(palette_group(&action), "Results");
    }

    let mut set = ResultSet::new(vec!["id".into(), "status".into()], 100);
    assert!(set.push(vec![Cell::Text("1".into()), Cell::Text("Paid".into())]));
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(21),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(1),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    model.focus = Focus::Results;

    // Filter and sort are not active yet; cell literal and column stats are already available.
    assert!(!action_is_available(
        &model,
        &Action::InsertFilterWhereClause
    ));
    assert!(!action_is_available(&model, &Action::InsertResultOrderBy));
    assert!(action_is_available(&model, &Action::InsertCellSqlLiteral));
    assert!(action_is_available(&model, &Action::CopyColumnStats));

    model.result_filter = "status:=Paid".to_owned();
    model.result_grid.toggle_sort(1);
    assert!(action_is_available(
        &model,
        &Action::InsertFilterWhereClause
    ));
    assert!(action_is_available(&model, &Action::InsertResultOrderBy));

    // Query plan view blocks all four.
    model.plan = crate::app::plan::PlanView::loading(crate::query::result::JobId(22), false);
    for action in [
        Action::InsertFilterWhereClause,
        Action::InsertResultOrderBy,
        Action::InsertCellSqlLiteral,
        Action::CopyColumnStats,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
    }

    // M56 & M61: Results copy and SQL draft actions track Results readiness.
    model.plan.clear();
    model.focus = Focus::Results;
    for action in [
        Action::CopyTableAsTsv,
        Action::InsertRowWhereClause,
        Action::InsertRowJsonbLiteral,
        Action::CopyColumnInList,
        Action::CopyTableAsNdjson,
        Action::CopyTableAsInsertSql,
        Action::InsertColumnArrayLiteral,
        Action::InsertRowUpdateSql,
        Action::InsertRowDeleteSql,
        Action::InsertRowUpsertSql,
        Action::CopyColumnDistinctValues,
        Action::CopyRowAsTsv,
        Action::InsertColumnAnyClause,
        Action::InsertColumnNotAnyClause,
        Action::InsertColumnUnnestCte,
        Action::InsertColumnValuesCte,
        Action::InsertColumnNotInList,
        Action::InsertCellNotEqualClause,
        Action::InsertCellIlikeClause,
        Action::InsertCellNotIlikeClause,
        Action::CopyTableValuesCte,
        Action::CopyTableAsYaml,
        Action::CopyTableColumnarJson,
        Action::CopyTableHtml,
        Action::CopyTableSqlValues,
        Action::CopyTableToml,
        Action::CopyColumnJsonArray,
        Action::CopyColumnSqlLiterals,
        Action::CopyColumnMarkdownList,
        Action::CopyRowAsYaml,
        Action::CopyRowHtml,
        Action::CopyRowToml,
        Action::InsertCellIsNotDistinctClause,
        Action::InsertCellIsDistinctClause,
        Action::InsertCellGteClause,
        Action::InsertCellLteClause,
        Action::InsertCellGtClause,
        Action::InsertCellLtClause,
        Action::InsertCellLikeClause,
        Action::InsertCellNotLikeClause,
        Action::InsertCellPrefixClause,
        Action::InsertCellSuffixClause,
        Action::InsertCellIprefixClause,
        Action::InsertCellIsuffixClause,
        Action::CopyRowXml,
        Action::CopyRowSqlValues,
        Action::CopyRowAscii,
        Action::CopyRowPsqlExpanded,
        Action::CopyRowCopyStdin,
        Action::CopyTableXml,
        Action::CopyTableAscii,
        Action::CopyTablePsql,
        Action::CopyTablePsqlExpanded,
        Action::CopyTableCopyStdin,
        Action::CopyTableUpsertSql,
        Action::CopyTableTypedValuesCte,
        Action::CopyTableCreateTableSql,
        Action::InsertColumnBetweenClause,
        Action::InsertColumnNotBetweenClause,
    ] {
        assert!(action_is_available(&model, &action), "{action:?}");
        assert_eq!(palette_group(&action), "Results");
    }
    model.focus = Focus::Editor;
    for action in [
        Action::CopyTableAsTsv,
        Action::InsertRowWhereClause,
        Action::InsertRowJsonbLiteral,
        Action::CopyColumnInList,
        Action::CopyTableAsNdjson,
        Action::CopyTableAsInsertSql,
        Action::InsertColumnArrayLiteral,
        Action::InsertRowUpdateSql,
        Action::InsertRowDeleteSql,
        Action::InsertRowUpsertSql,
        Action::CopyColumnDistinctValues,
        Action::CopyRowAsTsv,
        Action::InsertColumnAnyClause,
        Action::InsertColumnNotAnyClause,
        Action::InsertColumnUnnestCte,
        Action::InsertColumnValuesCte,
        Action::InsertColumnNotInList,
        Action::InsertCellNotEqualClause,
        Action::InsertCellIlikeClause,
        Action::InsertCellNotIlikeClause,
        Action::CopyTableValuesCte,
        Action::CopyTableAsYaml,
        Action::CopyTableColumnarJson,
        Action::CopyTableHtml,
        Action::CopyTableSqlValues,
        Action::CopyTableToml,
        Action::CopyColumnJsonArray,
        Action::CopyColumnSqlLiterals,
        Action::CopyColumnMarkdownList,
        Action::CopyRowAsYaml,
        Action::CopyRowHtml,
        Action::CopyRowToml,
        Action::InsertCellIsNotDistinctClause,
        Action::InsertCellIsDistinctClause,
        Action::InsertCellGteClause,
        Action::InsertCellLteClause,
        Action::InsertCellGtClause,
        Action::InsertCellLtClause,
        Action::InsertCellLikeClause,
        Action::InsertCellNotLikeClause,
        Action::InsertCellPrefixClause,
        Action::InsertCellSuffixClause,
        Action::InsertCellIprefixClause,
        Action::InsertCellIsuffixClause,
        Action::CopyRowXml,
        Action::CopyRowSqlValues,
        Action::CopyRowAscii,
        Action::CopyRowPsqlExpanded,
        Action::CopyRowCopyStdin,
        Action::CopyTableXml,
        Action::CopyTableAscii,
        Action::CopyTablePsql,
        Action::CopyTablePsqlExpanded,
        Action::CopyTableCopyStdin,
        Action::CopyTableUpsertSql,
        Action::CopyTableTypedValuesCte,
        Action::CopyTableCreateTableSql,
        Action::InsertColumnBetweenClause,
        Action::InsertColumnNotBetweenClause,
    ] {
        assert!(!action_is_available(&model, &action), "{action:?}");
    }
}

#[test]
fn session_controls_need_a_confirmed_autocommit_state() {
    let mut model = Model::new(100);
    connected(&mut model);
    let actions = [
        Action::SetRowSecurity,
        Action::SetWorkMem,
        Action::SetSearchPath,
        Action::SetSessionRole,
    ];
    for (state, reason) in [
        (
            TransactionState::Open,
            "end the active transaction (COMMIT or ROLLBACK) first",
        ),
        (
            TransactionState::Failed,
            "transaction failed; run ROLLBACK first",
        ),
        (
            TransactionState::Unknown,
            "transaction state not confirmed; run any statement first",
        ),
    ] {
        model.transaction = state;
        for action in &actions {
            assert!(!action_is_available(&model, action), "{state:?} {action:?}");
            assert_eq!(
                action_prerequisite(&model, action).as_deref(),
                Some(reason),
                "{state:?} {action:?}"
            );
        }
    }
    model.transaction = TransactionState::Autocommit;
    for action in &actions {
        assert!(action_is_available(&model, action), "{action:?}");
    }
}

#[test]
fn plan_diagnostic_jumps_are_offered_only_when_the_plan_reports_the_fact() {
    let cases = [
        (
            Action::PlanJumpHeapFetches,
            include_str!("../../query/plan/testdata/heap_fetches.json"),
            "an Index Only Scan node with heap fetches (EXPLAIN ANALYZE)",
        ),
        (
            Action::PlanJumpLossyBitmap,
            include_str!("../../query/plan/testdata/lossy_bitmap.json"),
            "a Bitmap Heap Scan node with lossy heap blocks (EXPLAIN ANALYZE)",
        ),
        (
            Action::PlanJumpWorkerShortfall,
            include_str!("../../query/plan/testdata/worker_shortfall.json"),
            "a Gather node that launched fewer workers than planned (EXPLAIN ANALYZE)",
        ),
        (
            Action::PlanJumpNeverExecuted,
            include_str!("../../query/plan/testdata/never_executed.json"),
            "a never-executed query plan node (EXPLAIN ANALYZE)",
        ),
    ];
    let plain = r#"[{"Plan":{"Node Type":"Seq Scan","Total Cost":1.0,"Plan Rows":1}}]"#;
    for (action, json, requirement) in cases {
        let mut model = Model::new(100);
        connected(&mut model);
        assert!(!action_is_available(&model, &action));
        assert_eq!(
            action_prerequisite(&model, &action).as_deref(),
            Some("a ready query plan")
        );
        model
            .plan
            .ready(crate::query::plan::PlanDocument::parse(plain, false).expect("plain"));
        assert!(!action_is_available(&model, &action));
        assert_eq!(
            action_prerequisite(&model, &action).as_deref(),
            Some(requirement)
        );
        model
            .plan
            .ready(crate::query::plan::PlanDocument::parse(json, true).expect("real plan"));
        assert!(action_is_available(&model, &action));
    }
}

#[test]
fn object_sample_index_visibility_and_bucket_actions_discover_by_kind_and_type() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let relation = |kind, data_type: &str| {
        let mut node = Node::new(NodeKind::Object(ObjectSummary {
            kind,
            schema: "public".to_owned(),
            name: "orders".to_owned(),
            readable: true,
            detail: None,
        }));
        node.expanded = true;
        node.loaded = true;
        node.children = vec![Node::new(NodeKind::Column(ColumnInfo {
            name: "created_at".to_owned(),
            data_type: data_type.to_owned(),
            nullable: false,
            primary_key: false,
            default: None,
            requires_default_on_insert: false,
        }))];
        node
    };
    let all = [
        Action::ObjectSelectSample,
        Action::ObjectColumnIndexes,
        Action::ObjectTableVisibilityMap,
        Action::ObjectColumnTimeBuckets,
    ];

    let mut model = Model::new(100);
    connected(&mut model);
    model.tree.roots = vec![relation(ObjectKind::Table, "timestamp with time zone")];
    model.tree.selected = 1;
    model.focus = Focus::Editor;
    for action in &all {
        assert!(!action_is_available(&model, action), "{action:?}");
        assert_eq!(palette_group(action), "Objects");
    }
    assert_eq!(
        action_prerequisite(&model, &Action::ObjectColumnTimeBuckets).as_deref(),
        Some("focus Objects on a relation column")
    );

    model.focus = Focus::Objects;
    for action in &all {
        assert!(action_is_available(&model, action), "{action:?}");
    }

    model.tree.roots = vec![relation(ObjectKind::Table, "text")];
    assert!(!action_is_available(
        &model,
        &Action::ObjectColumnTimeBuckets
    ));
    assert_eq!(
        action_prerequisite(&model, &Action::ObjectColumnTimeBuckets).as_deref(),
        Some("select a date or timestamp column inside an expanded table or view")
    );

    // A partitioned table has no pages of its own, so no visibility map query.
    model.tree.roots = vec![relation(ObjectKind::PartitionedTable, "date")];
    assert!(action_is_available(&model, &Action::ObjectSelectSample));
    assert!(!action_is_available(
        &model,
        &Action::ObjectTableVisibilityMap
    ));
    assert_eq!(
        action_prerequisite(&model, &Action::ObjectTableVisibilityMap).as_deref(),
        Some("select a table, partition or materialized view in Objects")
    );

    model.tree.roots = vec![relation(ObjectKind::View, "date")];
    assert!(!action_is_available(&model, &Action::ObjectSelectSample));
    assert!(!action_is_available(
        &model,
        &Action::ObjectTableVisibilityMap
    ));
    assert!(action_is_available(&model, &Action::ObjectColumnIndexes));
    assert!(action_is_available(
        &model,
        &Action::ObjectColumnTimeBuckets
    ));
}
