//! Finding out what went wrong: a measured plan, a server error and a
//! cancelled statement.
//!
//! The server answers here are the ones PostgreSQL 18 gives for the SQL on
//! screen. Clocks advance in the runtime's own 90 ms busy ticks, so a second
//! on the status line is a second of the recording.

use super::MotionSequence;
use super::tour::Tour;
use crate::app::model::{Focus, Model};
use crate::app::{Effect, Message};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::plan::PlanDocument;
use crate::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use crate::query::value::Cell;
use std::time::Duration;

/// One busy tick of the runtime.
const TICK_MS: u32 = 90;

pub(super) fn sequences() -> Vec<MotionSequence> {
    vec![query_plan(), error_to_fix(), cancel_query()]
}

/// A workbench with `sql` typed and nothing run yet.
fn workbench_with(production: bool, sql: &str, cursor: usize) -> Model {
    let mut model = Tour::workbench(production);
    model.last_execution = None;
    model.last_elapsed = None;
    model.result_grid.reset_view();
    model.selected_column = 0;
    model.focus = Focus::Editor;
    model.editor.set_text(sql);
    model.editor.set_cursor(cursor);
    model
}

/// The clock of a running job, stepped in busy ticks.
struct Clock {
    ticks: u32,
}

impl Clock {
    const fn new() -> Self {
        Self { ticks: 0 }
    }

    fn elapsed(&self) -> Duration {
        Duration::from_millis(u64::from(TICK_MS * self.ticks))
    }

    /// Records `ticks` busy ticks, each showing `words` and, where the
    /// surface has one, the clock.
    fn run(&mut self, tour: &mut Tour, ticks: u32, words: &str, clock: bool) {
        for _ in 0..ticks {
            tour.expect(words);
            if clock {
                tour.expect(&crate::ui::widgets::live_seconds(self.elapsed()));
            }
            tour.hold(TICK_MS);
            self.ticks += 1;
            let effects = tour.send(Message::Tick {
                running_for: Some(self.elapsed()),
            });
            assert!(effects.is_empty(), "{effects:?}");
        }
    }
}

fn executed(effects: &[Effect], sql: &str) -> JobId {
    let [Effect::Execute { job, sql: sent }] = effects else {
        panic!("expected one statement to run, got {effects:?}");
    };
    assert_eq!(sent.trim(), sql.trim(), "the buffer is what runs");
    *job
}

// ---------------------------------------------------------------------------
// Where the time went
// ---------------------------------------------------------------------------

/// Overdue invoices with a payment that never settled. Four lines, because
/// the confirmation previews four.
const PLAN_SQL: &str = "SELECT i.id, i.customer, p.method, p.amount_cents\n\
     FROM public.invoices i JOIN public.payments p ON p.invoice_id = i.id\n\
     WHERE i.status = 'overdue' AND p.settled_at IS NULL\n\
     ORDER BY p.amount_cents DESC;";

/// What `EXPLAIN (ANALYZE, TIMING, FORMAT JSON)` returns for [`PLAN_SQL`].
///
/// The statistics predate the month end that marked 4,000 invoices overdue,
/// so the planner expects 5 rows from `invoices` and picks a nested loop. The
/// loop then compares 4,000 invoices with 520 payments each.
///
/// Costs follow PostgreSQL's formulas at the default settings:
/// - `invoices`: 1,000 pages + 80,000 rows * (0.01 + 0.0025) = 2000.00
/// - `payments`: 800 pages + 90,000 rows * 0.01 = 1700.00 (`IS NULL` is free)
/// - materialize: 1700 + 480 * 2 * 0.0025 = 1702.40
/// - the loop: 2000 + 1702.40 + 4 rescans * 1.20 + 5 * 480 * 0.0125 = 3737.20
///
/// A hash join would cost 3701.87. That is within the planner's 1% fuzz, so
/// the loop wins on its startup cost.
///
/// Times: 7.30 ms and 4,000 * 0.03 ms = 120 ms for the children, and 232 ms
/// in the loop itself, comparing 2,080,000 pairs of which 8 match.
const PLAN_JSON: &str = r#"[
  {
    "Plan": {
      "Node Type": "Sort",
      "Parallel Aware": false,
      "Async Capable": false,
      "Startup Cost": 3737.21,
      "Total Cost": 3737.22,
      "Plan Rows": 1,
      "Plan Width": 27,
      "Actual Startup Time": 359.316,
      "Actual Total Time": 359.32,
      "Actual Rows": 8.00,
      "Actual Loops": 1,
      "Disabled": false,
      "Sort Key": ["p.amount_cents DESC"],
      "Sort Method": "quicksort",
      "Sort Space Used": 25,
      "Sort Space Type": "Memory",
      "Plans": [
        {
          "Node Type": "Nested Loop",
          "Parent Relationship": "Outer",
          "Parallel Aware": false,
          "Async Capable": false,
          "Join Type": "Inner",
          "Startup Cost": 0.00,
          "Total Cost": 3737.20,
          "Plan Rows": 1,
          "Plan Width": 27,
          "Actual Startup Time": 21.846,
          "Actual Total Time": 359.3,
          "Actual Rows": 8.00,
          "Actual Loops": 1,
          "Disabled": false,
          "Inner Unique": false,
          "Join Filter": "(i.id = p.invoice_id)",
          "Rows Removed by Join Filter": 2079992,
          "Plans": [
            {
              "Node Type": "Seq Scan",
              "Parent Relationship": "Outer",
              "Parallel Aware": false,
              "Async Capable": false,
              "Relation Name": "invoices",
              "Alias": "i",
              "Startup Cost": 0.00,
              "Total Cost": 2000.00,
              "Plan Rows": 5,
              "Plan Width": 18,
              "Actual Startup Time": 0.012,
              "Actual Total Time": 7.3,
              "Actual Rows": 4000.00,
              "Actual Loops": 1,
              "Disabled": false,
              "Filter": "(status = 'overdue'::text)",
              "Rows Removed by Filter": 76000
            },
            {
              "Node Type": "Materialize",
              "Parent Relationship": "Inner",
              "Parallel Aware": false,
              "Async Capable": false,
              "Startup Cost": 0.00,
              "Total Cost": 1702.40,
              "Plan Rows": 480,
              "Plan Width": 13,
              "Actual Startup Time": 0.0,
              "Actual Total Time": 0.03,
              "Actual Rows": 520.00,
              "Actual Loops": 4000,
              "Disabled": false,
              "Storage": "Memory",
              "Maximum Storage": 46,
              "Plans": [
                {
                  "Node Type": "Seq Scan",
                  "Parent Relationship": "Outer",
                  "Parallel Aware": false,
                  "Async Capable": false,
                  "Relation Name": "payments",
                  "Alias": "p",
                  "Startup Cost": 0.00,
                  "Total Cost": 1700.00,
                  "Plan Rows": 480,
                  "Plan Width": 13,
                  "Actual Startup Time": 0.009,
                  "Actual Total Time": 5.4,
                  "Actual Rows": 520.00,
                  "Actual Loops": 1,
                  "Disabled": false,
                  "Filter": "(settled_at IS NULL)",
                  "Rows Removed by Filter": 89480
                }
              ]
            }
          ]
        }
      ]
    },
    "Planning Time": 0.21,
    "Triggers": [],
    "Execution Time": 359.41
  }
]"#;

fn query_plan() -> MotionSequence {
    let mut model = workbench_with(false, PLAN_SQL, PLAN_SQL.len());
    model.sidebar_visible = false;
    let mut tour = Tour::new(
        "query-plan",
        "atelier",
        "Where the time went",
        "EXPLAIN ANALYZE names the slow step, and the row estimate that caused it",
        model,
    );
    tour.hold(1_300);

    // Measuring runs the statement, so it asks first. A read needs only Enter.
    tour.chord('a', 0);
    tour.expect("EXPLAIN ANALYZE will execute the statement to measure it.");
    assert!(tour.model.pending_plan.is_some());
    tour.hold(2_000);
    let effects = tour.press("enter");
    let [Effect::Explain { job, sql, analyze }] = effects.as_slice() else {
        panic!("expected the measured plan to be requested, got {effects:?}");
    };
    assert!(
        *analyze && PLAN_SQL.contains(sql.trim_end_matches(';')),
        "{sql}"
    );
    let job = *job;
    let mut clock = Clock::new();
    clock.run(&mut tour, 4, "Measuring the statement once", false);

    tour.send(Message::PlanFinished(Box::new(crate::app::PlanExecution {
        job,
        analyzed: true,
        elapsed: Duration::from_millis(362),
        transaction: TransactionState::Autocommit,
        result: Ok(PlanDocument::parse(PLAN_JSON, true).expect("a valid plan")),
        connection_lost: false,
        notice_report: NoticeReport::default(),
    })));
    tour.clear_keys();
    assert!(tour.model.motion().plan_sweep().is_some());
    assert!(tour.animate() >= 8, "the plan sweeps in");
    tour.expect("Hotspot Nested Loop");
    tour.expect("est 1 -> actual 8 rows \u{b7} 359.30 ms [attention: measured time]");
    tour.hold(2_600);

    // The loop is slow because the scan that feeds it returned 4,000 rows
    // where the planner expected 5.
    tour.press("down");
    tour.expect("Selected: Nested Loop");
    tour.expect("self time 232.00 ms");
    tour.hold(700);
    tour.press("down");
    tour.expect("Selected: Seq Scan");
    tour.expect("est 5 -> actual 4000 rows");
    tour.expect("[estimate mismatch]");
    tour.expect("Estimate mismatch: observed rows differ by at least 10x.");
    tour.hold(3_600);
    tour.poster();
    tour.finish()
}

// ---------------------------------------------------------------------------
// From error to fix
// ---------------------------------------------------------------------------

/// How long a small local statement takes, start to answer.
const QUICK_MS: u32 = 40;

const TYPO_SQL: &str = "SELECT id, custmer, amount_cents\n\
     FROM public.orders\n\
     WHERE status = 'pending'\n\
     ORDER BY id;";

fn error_to_fix() -> MotionSequence {
    // The server's hint needs the width the object tree would take.
    let mut model = workbench_with(false, TYPO_SQL, TYPO_SQL.len());
    model.sidebar_visible = false;
    let mut tour = Tour::new(
        "error-to-fix",
        "atelier",
        "From error to fix",
        "A misspelled column is marked in the statement, corrected and run again",
        model,
    );
    tour.hold(900);

    let effects = tour.press("ctrl+r");
    let job = executed(&effects, TYPO_SQL);
    tour.expect("Running 0.0 s");
    tour.hold(QUICK_MS);
    // What `postgres::error::from_query_error` builds from the server's
    // answer: its message, position, hint and routine, and the product's own
    // advice for 42703.
    let position = TYPO_SQL.find("custmer").expect("the typo") + 1;
    let error = Diagnostic::new(
        DiagnosticKind::Query,
        "column \"custmer\" does not exist",
        "running statement 1",
    )
    .in_statement(1)
    .technical("SQLSTATE", "42703")
    .technical("Severity", "ERROR")
    .technical(
        "Hint",
        "Perhaps you meant to reference the column \"orders.customer\".",
    )
    .technical("Routine", "errorMissingColumn")
    .likely_cause("the column does not exist on that relation")
    .next_action("check the spelling, or inspect the table's columns")
    .at_position(u32::try_from(position).expect("a short statement"));
    tour.send(Message::ExecutionFinished(Box::new(Execution {
        notice_report: NoticeReport::default(),
        job,
        statements: Vec::new(),
        status: ExecutionStatus::Failed,
        elapsed: Duration::from_millis(u64::from(QUICK_MS)),
        error: Some(error),
        transaction: TransactionState::Autocommit,
    })));
    tour.clear_keys();
    for words in [
        "column \"custmer\" does not exist",
        "statement 1, line 1, column 12",
        "Likely cause: the column does not exist on that relation",
        "Next: check the spelling",
    ] {
        tour.expect(words);
    }
    tour.hold(2_200);

    // The server's own fields, with the hint that names the column.
    tour.press("ctrl+d");
    tour.expect("42703");
    tour.expect("Perhaps you meant to reference the column \"orders.customer\".");
    tour.hold(2_600);
    tour.poster();

    // The cursor is already on the word: four steps right and one letter.
    assert_eq!(tour.model.editor.cursor(), position - 1);
    for _ in 0..4 {
        tour.press("right");
        tour.hold(90);
    }
    tour.type_text("o", 700);
    tour.expect("SELECT id, customer, amount_cents");

    let fixed = TYPO_SQL.replace("custmer", "customer");
    let effects = tour.press("ctrl+r");
    let job = executed(&effects, &fixed);
    tour.expect("Running 0.0 s");
    tour.hold(QUICK_MS);
    tour.send(Message::ExecutionFinished(Box::new(pending_orders(
        job,
        Duration::from_millis(u64::from(QUICK_MS)),
    ))));
    tour.animate();
    tour.expect("rows 1-5 of 5 retained");
    tour.expect("Edsger Dijkstra");
    tour.hold(2_200);
    tour.finish()
}

/// The pending rows of the showcase `orders` table, in `id` order.
fn pending_orders(job: JobId, elapsed: Duration) -> Execution {
    let mut set = ResultSet::new(
        ["id", "customer", "amount_cents"]
            .map(str::to_owned)
            .to_vec(),
        100,
    );
    assert!(
        set.set_column_types(
            ["int4", "text", "int4"]
                .map(|name| Some(name.to_owned()))
                .to_vec()
        )
    );
    let mut rows = 0;
    for (id, customer, _, amount, _) in super::SHOWCASE_ORDER_ROWS
        .into_iter()
        .filter(|row| row.2 == "pending")
    {
        assert!(set.push(vec![
            Cell::Text(id.into()),
            Cell::Text(customer.into()),
            Cell::Text(amount.into()),
        ]));
        rows += 1;
    }
    Execution {
        notice_report: NoticeReport::default(),
        job,
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(rows),
            elapsed,
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed,
        error: None,
        transaction: TransactionState::Autocommit,
    }
}

// ---------------------------------------------------------------------------
// Cancelling a query
// ---------------------------------------------------------------------------

const SLOW_SQL: &str = "-- No join condition: every event against every session\n\
     SELECT count(*)\n\
     FROM public.audit_log\n\
     CROSS JOIN public.sessions;";

fn cancel_query() -> MotionSequence {
    let mut tour = Tour::new(
        "cancel-query",
        "atelier",
        "Cancelling a query",
        "Asking the server to cancel, and the server confirming it, are two different states",
        workbench_with(true, SLOW_SQL, SLOW_SQL.len()),
    );
    tour.expect("[PROD]");
    tour.hold(900);

    let effects = tour.press("ctrl+r");
    let job = executed(&effects, SLOW_SQL);
    let mut clock = Clock::new();
    clock.run(&mut tour, 6, "Running", true);
    tour.clear_keys();
    clock.run(&mut tour, 11, "asks the server to cancel.", true);

    // Cancelling only asks. The clock runs on until the server answers.
    let effects = tour.press("ctrl+c");
    assert!(
        matches!(effects.as_slice(), [Effect::Cancel { job: asked }] if *asked == job),
        "{effects:?}"
    );
    clock.run(&mut tour, 16, "Cancellation requested", true);
    tour.expect("The server has been asked to stop. It may still be running.");
    tour.poster();
    clock.run(&mut tour, 18, "It may still be running.", true);

    tour.send(Message::CancellationDelivered(job));
    tour.expect("Cancellation requested");
    // What `postgres::error::from_query_error` builds for 57014.
    let error = Diagnostic::new(
        DiagnosticKind::Cancelled,
        "canceling statement due to user request",
        "running statement 1",
    )
    .in_statement(1)
    .technical("SQLSTATE", "57014")
    .technical("Severity", "ERROR")
    .technical("Routine", "ProcessInterrupts")
    .likely_cause("the statement was cancelled")
    .next_action("nothing was retried; run it again when ready");
    tour.send(Message::ExecutionFinished(Box::new(Execution {
        notice_report: NoticeReport::default(),
        job,
        statements: Vec::new(),
        status: ExecutionStatus::Cancelled,
        elapsed: clock.elapsed(),
        error: Some(error),
        transaction: TransactionState::Autocommit,
    })));
    assert!(!tour.model.phase.is_busy());
    tour.clear_keys();
    tour.expect("Query cancelled by server");
    tour.expect("canceling statement due to user request");
    tour.hold(1_300);

    // The server's own code is the confirmation.
    tour.press("ctrl+d");
    tour.expect("57014");
    tour.hold(2_000);
    tour.finish()
}
