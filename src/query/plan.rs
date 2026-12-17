//! Structured PostgreSQL query plans.
//!
//! This module owns the meaning of a plan, not its presentation or transport.
//! PostgreSQL's JSON EXPLAIN response is parsed into a bounded tree so the
//! interactive client can render it without treating the server's text as
//! terminal control input or allowing an unexpectedly large plan to consume
//! unbounded memory.

use serde::Deserialize;
use serde_json::{Map, Value};
use std::fmt;

/// Maximum JSON response accepted for one plan.
pub const MAX_PLAN_JSON_BYTES: usize = 1024 * 1024;
/// Maximum number of nodes retained in one plan document.
pub const MAX_PLAN_NODES: usize = 500;
/// Maximum number of node levels retained in one plan document.
pub const MAX_PLAN_DEPTH: usize = 64;

// One plan level is represented by a node object, a Plans array, and a child
// node object in JSON. The small allowance covers the top-level envelope and
// harmless nested values while keeping the explicitly unbounded JSON parser
// below a safe structural depth.
const MAX_JSON_NESTING: usize = MAX_PLAN_DEPTH * 3 + 16;

const DISPLAY_FACTS: &[&str] = &[
    "Alias",
    "Buffers",
    "CTE Name",
    "Cache Evictions",
    "Cache Hits",
    "Cache Key",
    "Cache Misses",
    "Cache Mode",
    "Cache Overflows",
    "Command",
    "Conflict Resolution",
    "Exact Heap Blocks",
    "Filter",
    "Function Call",
    "Function Name",
    "Group Key",
    "Hash Batches",
    "Hash Cond",
    "HashAgg Batches",
    "Heap Fetches",
    "Index Cond",
    "Join Filter",
    "Join Type",
    "Local Read Blocks",
    "Lossy Heap Blocks",
    "Merge Cond",
    "One-Time Filter",
    "Operation",
    "Output",
    "Parallel Aware",
    "Presorted Key",
    "Recheck Cond",
    "Relation Name",
    "Rows Removed by Filter",
    "Rows Removed by Index Recheck",
    "Run Condition",
    "Sampling Method",
    "Schema",
    "Shared Read Blocks",
    "Single Copy",
    "Sort Key",
    "Sort Method",
    "Sort Space Type",
    "Sort Space Used",
    "Strategy",
    "Subplan Name",
    "Subplans Removed",
    "TID Cond",
    "Table Function Name",
    "Temp Read Blocks",
    "Temp Written Blocks",
    "Workers Launched",
    "Workers Planned",
];

/// Why a structured plan response could not become a truthful document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanParseError {
    /// The response exceeds the client-side memory boundary.
    ResponseTooLarge,
    /// The response is not valid JSON.
    MalformedJson,
    /// The JSON does not have PostgreSQL's plan envelope.
    MissingRoot,
    /// A node is missing a required operation name or has the wrong shape.
    InvalidNode,
}

impl fmt::Display for PlanParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ResponseTooLarge => "the plan response exceeded the display bound",
            Self::MalformedJson => "the plan response was not valid JSON",
            Self::MissingRoot => "the plan response did not contain a Plan root",
            Self::InvalidNode => "the plan response contained an invalid plan node",
        })
    }
}

impl std::error::Error for PlanParseError {}

/// The metric used to mark the node needing attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttentionBasis {
    /// Planner cost units from a non-executing EXPLAIN.
    EstimatedCost,
    /// Observed total time multiplied by loops from EXPLAIN ANALYZE.
    MeasuredTime,
}

impl AttentionBasis {
    /// The words shown beside the attention marker.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::EstimatedCost => "estimated cost",
            Self::MeasuredTime => "measured time",
        }
    }
}

/// One bounded JSON EXPLAIN response.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanDocument {
    /// Whether PostgreSQL executed the target while collecting metrics.
    pub analyzed: bool,
    /// The top-level plan node.
    pub root: PlanNode,
    /// Server-reported planning time, in milliseconds.
    pub planning_time_ms: Option<f64>,
    /// Server-reported total execution time, in milliseconds.
    pub execution_time_ms: Option<f64>,
    /// Number of nodes retained in the bounded tree.
    pub node_count: usize,
    /// Whether the valid response exceeded a display bound.
    pub truncated: bool,
    /// Path to the node with the largest relevant attention score.
    pub attention_path: Vec<usize>,
}

impl PlanDocument {
    /// Parses PostgreSQL's JSON EXPLAIN envelope.
    pub fn parse(json: &str, analyzed: bool) -> Result<Self, PlanParseError> {
        if json.len() > MAX_PLAN_JSON_BYTES {
            return Err(PlanParseError::ResponseTooLarge);
        }
        if !json_nesting_within_bound(json) {
            return Err(PlanParseError::MalformedJson);
        }
        let mut deserializer = serde_json::Deserializer::from_str(json);
        deserializer.disable_recursion_limit();
        let value = Value::deserialize(&mut deserializer)
            .and_then(|value| deserializer.end().map(|()| value))
            .map_err(|_| PlanParseError::MalformedJson)?;
        let Some(entries) = value.as_array() else {
            return Err(PlanParseError::MissingRoot);
        };
        let Some(envelope) = entries.first().and_then(Value::as_object) else {
            return Err(PlanParseError::MissingRoot);
        };
        let Some(root_value) = envelope.get("Plan") else {
            return Err(PlanParseError::MissingRoot);
        };

        let mut budget = ParseBudget::default();
        let (root, truncated) = parse_node(root_value, 0, &mut budget)?;
        let attention_path = root.attention_path(analyzed).unwrap_or_default();

        Ok(Self {
            analyzed,
            root,
            planning_time_ms: finite_number(envelope.get("Planning Time")),
            execution_time_ms: finite_number(envelope.get("Execution Time")),
            node_count: budget.nodes,
            truncated,
            attention_path,
        })
    }

    /// The metric used by the attention marker for this document.
    #[must_use]
    pub const fn attention_basis(&self) -> AttentionBasis {
        if self.analyzed {
            AttentionBasis::MeasuredTime
        } else {
            AttentionBasis::EstimatedCost
        }
    }

    /// Whether a path points at the node marked for attention.
    #[must_use]
    pub fn is_attention_path(&self, path: &[usize]) -> bool {
        self.has_attention() && self.attention_path == path
    }

    /// Whether any node has the metric needed for an attention marker.
    #[must_use]
    pub fn has_attention(&self) -> bool {
        self.root.attention_path(self.analyzed).is_some()
    }

    fn matching_paths(&self, predicate: impl Fn(&PlanNode) -> bool) -> Vec<Vec<usize>> {
        fn visit(
            node: &PlanNode,
            predicate: &impl Fn(&PlanNode) -> bool,
            path: &mut Vec<usize>,
            out: &mut Vec<Vec<usize>>,
        ) {
            if predicate(node) {
                out.push(path.clone());
            }
            for (index, child) in node.children.iter().enumerate() {
                path.push(index);
                visit(child, predicate, path, out);
                path.pop();
            }
        }
        let mut out = Vec::new();
        visit(&self.root, &predicate, &mut Vec::new(), &mut out);
        out
    }

    /// Depth-first paths of every retained node whose row estimate diverges by `>= 10x`.
    #[must_use]
    pub fn estimate_mismatch_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::estimate_mismatch)
    }

    /// Depth-first paths of every retained `Seq Scan` node.
    #[must_use]
    pub fn seq_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_seq_scan)
    }

    /// Depth-first paths of every retained node spilling to disk (sort, hash batch, or temp blocks).
    #[must_use]
    pub fn disk_spill_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::has_disk_spill)
    }

    /// Depth-first paths of every retained node discarding rows via Filter or Index Recheck.
    #[must_use]
    pub fn filter_discard_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::has_filter_discards)
    }

    /// Depth-first paths of every retained `Nested Loop` join node.
    #[must_use]
    pub fn nested_loop_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_nested_loop)
    }

    /// Depth-first paths of every retained index scan node.
    #[must_use]
    pub fn index_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_index_scan)
    }

    /// Depth-first paths of every retained parallel execution node.
    #[must_use]
    pub fn parallel_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_parallel_node)
    }

    /// Depth-first paths of every retained `Sort` or `Incremental Sort` node.
    #[must_use]
    pub fn sort_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_sort_node)
    }

    /// Depth-first paths of every retained hash operation (`Hash`, `Hash Join`, `HashAggregate`).
    #[must_use]
    pub fn hash_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_hash_node)
    }

    /// Depth-first paths of every retained node reporting physical, local, or temp buffer reads.
    #[must_use]
    pub fn buffer_read_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::has_buffer_reads)
    }

    /// Depth-first paths of every retained CTE, worktable, or subquery scan node.
    #[must_use]
    pub fn cte_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_cte_node)
    }

    /// Depth-first paths of every retained bitmap scan or bitmap set-op node.
    #[must_use]
    pub fn bitmap_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_bitmap_scan)
    }

    /// Depth-first paths of every retained aggregate, group, window, unique, or set-op node.
    #[must_use]
    pub fn aggregate_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_aggregate_node)
    }

    /// Depth-first paths of every retained `Merge Join` node or node with a `Merge Cond`.
    #[must_use]
    pub fn merge_join_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_merge_join)
    }

    /// Depth-first paths of every retained `Materialize` or `Memoize` cache node.
    #[must_use]
    pub fn materialize_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_materialize_node)
    }

    /// Depth-first paths of every retained `Append`, `Merge Append`, or `Recursive Union` node.
    #[must_use]
    pub fn append_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_append_node)
    }

    /// Depth-first paths of every retained `Limit` node.
    #[must_use]
    pub fn limit_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_limit_node)
    }

    /// Depth-first paths of every retained `ModifyTable` or `LockRows` node.
    #[must_use]
    pub fn modify_table_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_modify_table)
    }

    /// Depth-first paths of every retained `Function Scan`, `Values Scan`,
    /// `Table Function Scan`, or `ProjectSet` node.
    #[must_use]
    pub fn function_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_function_scan)
    }

    /// Depth-first paths of every retained `Tid Scan` or `Tid Range Scan` node.
    #[must_use]
    pub fn tid_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_tid_scan)
    }

    /// Depth-first paths of every retained `WindowAgg` node.
    #[must_use]
    pub fn window_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_window_node)
    }

    /// Depth-first paths of every retained node executed across multiple loops (`Actual Loops > 1`).
    #[must_use]
    pub fn multi_loop_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::has_multi_loop)
    }

    /// Depth-first paths of every retained `Subquery Scan` node.
    #[must_use]
    pub fn subquery_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_subquery_scan)
    }

    /// Depth-first paths of every retained `SetOp` node.
    #[must_use]
    pub fn setop_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_setop_node)
    }

    /// Depth-first paths of every retained `LockRows` node.
    #[must_use]
    pub fn lock_rows_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_lock_rows_node)
    }

    /// Depth-first paths of every retained `Values Scan` node.
    #[must_use]
    pub fn values_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_values_scan)
    }

    /// Depth-first paths of every retained `Unique` node.
    #[must_use]
    pub fn unique_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_unique_node)
    }

    /// Depth-first paths of every retained `Result` node.
    #[must_use]
    pub fn result_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_result_node)
    }

    /// Depth-first paths of every retained `ProjectSet` node.
    #[must_use]
    pub fn project_set_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_project_set_node)
    }

    /// Depth-first paths of every retained `Recursive Union` node.
    #[must_use]
    pub fn recursive_union_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_recursive_union_node)
    }

    /// Depth-first paths of every retained `WorkTable Scan` node.
    #[must_use]
    pub fn worktable_scan_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_worktable_scan_node)
    }

    /// Depth-first paths of every retained `Sample Scan` node.
    #[must_use]
    pub fn sample_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_sample_scan_node)
    }

    /// Depth-first paths of every retained `Table Function Scan` node.
    #[must_use]
    pub fn table_function_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_table_function_scan)
    }

    /// Depth-first paths of every retained `Group` node.
    #[must_use]
    pub fn group_node_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_group_node)
    }

    /// Depth-first paths of every retained `Memoize` node.
    #[must_use]
    pub fn memoize_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_memoize_node)
    }

    /// Depth-first paths of every retained `Incremental Sort` node.
    #[must_use]
    pub fn incremental_sort_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_incremental_sort_node)
    }

    /// Depth-first paths of every retained correlated `SubPlan` or uncorrelated `InitPlan` node.
    #[must_use]
    pub fn subplan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_subplan_node)
    }

    /// Depth-first paths of every retained `Index Only Scan` node.
    #[must_use]
    pub fn index_only_scan_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_index_only_scan)
    }

    /// Depth-first paths of every retained `Gather` or `Gather Merge` node.
    #[must_use]
    pub fn gather_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_gather_node)
    }

    /// Depth-first paths of every retained `Merge Append` node.
    #[must_use]
    pub fn merge_append_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_merge_append_node)
    }

    /// Depth-first paths of every retained Anti Join (`Anti` or `Right Anti`) node.
    #[must_use]
    pub fn anti_join_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_anti_join)
    }

    /// Depth-first paths of every retained Semi Join (`Semi` or `Right Semi`) node.
    #[must_use]
    pub fn semi_join_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_semi_join)
    }

    /// Depth-first paths of every retained Outer Join (`Left`, `Right`, or `Full`) node.
    #[must_use]
    pub fn outer_join_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_outer_join)
    }

    /// Depth-first paths of every retained node that fetched from the heap during an index-only scan.
    #[must_use]
    pub fn heap_fetch_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::has_heap_fetches)
    }

    /// Depth-first paths of every retained node that reports lossy bitmap heap blocks.
    #[must_use]
    pub fn lossy_bitmap_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::has_lossy_bitmap)
    }

    /// Depth-first paths of every retained executed node that launched fewer workers than planned.
    #[must_use]
    pub fn worker_shortfall_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::has_worker_shortfall)
    }

    /// Depth-first paths of every retained node that was never executed (`Actual Loops` 0).
    #[must_use]
    pub fn never_executed_paths(&self) -> Vec<Vec<usize>> {
        self.matching_paths(PlanNode::is_never_executed)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) plain-text
    /// detail block for the node at `path`.
    pub fn render_node_detail(&self, path: &[usize]) -> Result<String, &'static str> {
        let node = self
            .root
            .at_path(path)
            .ok_or("selected query plan node is unavailable")?;
        let mut out = crate::query::value::sanitize_for_display(&node.node_type);
        if let Some(relation) = &node.relation {
            out.push_str(" on ");
            out.push_str(&crate::query::value::sanitize_for_display(relation));
        }
        if let Some(index) = &node.index {
            out.push_str(" using ");
            out.push_str(&crate::query::value::sanitize_for_display(index));
        }
        out.push_str(&format!(
            "\nMode: {} | Depth: {}",
            if self.analyzed {
                "EXPLAIN ANALYZE"
            } else {
                "EXPLAIN"
            },
            path.len()
        ));

        let mut markers = Vec::new();
        if self.is_attention_path(path) {
            markers.push("[hotspot]");
        }
        if node.estimate_mismatch() {
            markers.push("[estimate mismatch]");
        }
        if node.has_disk_spill() {
            markers.push("[disk spill]");
        }
        if node.has_filter_discards() {
            markers.push("[filter discards]");
        }
        if !markers.is_empty() {
            out.push_str("\nMarkers: ");
            out.push_str(&markers.join(", "));
        }

        let mut costs = Vec::new();
        if let Some(startup) = node.startup_cost.filter(|c| c.is_finite()) {
            costs.push(format!("startup={startup:.2}"));
        }
        if let Some(total) = node.total_cost.filter(|c| c.is_finite()) {
            costs.push(format!("total={total:.2}"));
        }
        if let Some(self_cost) = node.exclusive_cost() {
            costs.push(format!("self={self_cost:.2}"));
        }
        if !costs.is_empty() {
            out.push_str("\nCost: ");
            out.push_str(&costs.join(" | "));
        }

        let mut rows = Vec::new();
        if let Some(plan_rows) = node.plan_rows.filter(|r| r.is_finite()) {
            rows.push(format!("estimated={plan_rows:.0}"));
        }
        if let Some(actual_rows) = node.actual_rows.filter(|r| r.is_finite()) {
            rows.push(format!("actual={actual_rows:.0}"));
        }
        if let Some(loops) = node.actual_loops.filter(|l| l.is_finite()) {
            rows.push(format!("loops={loops:.0}"));
        }
        if let Some(ratio) = node.estimate_ratio() {
            rows.push(format!("ratio={ratio:.2}x"));
        }
        if !rows.is_empty() {
            out.push_str("\nRows: ");
            out.push_str(&rows.join(" | "));
        }

        if self.analyzed {
            let mut times = Vec::new();
            if let Some(startup_ms) = node.actual_startup_time.filter(|t| t.is_finite()) {
                times.push(format!("startup={startup_ms:.3}ms"));
            }
            if let Some(total_ms) = node.actual_total_time.filter(|t| t.is_finite()) {
                times.push(format!("total={total_ms:.3}ms"));
            }
            if let Some(self_ms) = node.exclusive_time_ms() {
                times.push(format!("self={self_ms:.3}ms"));
            }
            if let Some(share) = node.share_of_root(&self.root, true) {
                times.push(format!("share={:.1}%", share * 100.0));
            }
            if !times.is_empty() {
                out.push_str("\nTime: ");
                out.push_str(&times.join(" | "));
            }
        }

        for fact in &node.facts {
            out.push('\n');
            out.push_str(&crate::query::value::sanitize_for_display(&fact.label));
            out.push_str(": ");
            out.push_str(&crate::query::value::sanitize_for_display(&fact.value));
        }

        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan node detail exceeds the 1 MiB limit");
        }
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) plain-text outline.
    pub fn render_summary(&self) -> Result<String, &'static str> {
        let mut out = String::from(if self.analyzed {
            "EXPLAIN ANALYZE"
        } else {
            "EXPLAIN"
        });
        if let Some(planning) = self.planning_time_ms {
            out.push_str(&format!(" | planning={planning:.2}ms"));
        }
        if let Some(execution) = self.execution_time_ms {
            out.push_str(&format!(" | execution={execution:.2}ms"));
        }
        out.push_str(&format!(
            " | {} node{}",
            self.node_count,
            if self.node_count == 1 { "" } else { "s" }
        ));
        if self.truncated {
            out.push_str(" [truncated]");
        }
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan summary exceeds the 1 MiB limit");
        }

        append_node_summary(self, &self.root, &mut Vec::new(), &mut out)?;
        Ok(out)
    }

    fn count_metrics(&self) -> [(&'static str, usize); 47] {
        [
            ("seq_scans", self.seq_scan_paths().len()),
            ("index_scans", self.index_scan_paths().len()),
            ("nested_loops", self.nested_loop_paths().len()),
            ("parallel", self.parallel_node_paths().len()),
            ("disk_spills", self.disk_spill_paths().len()),
            ("filter_discards", self.filter_discard_paths().len()),
            ("estimate_mismatches", self.estimate_mismatch_paths().len()),
            ("sorts", self.sort_node_paths().len()),
            ("hashes", self.hash_node_paths().len()),
            ("buffer_reads", self.buffer_read_paths().len()),
            ("ctes", self.cte_node_paths().len()),
            ("bitmap_scans", self.bitmap_scan_paths().len()),
            ("aggregates", self.aggregate_node_paths().len()),
            ("merge_joins", self.merge_join_paths().len()),
            ("materializations", self.materialize_node_paths().len()),
            ("appends", self.append_node_paths().len()),
            ("limits", self.limit_node_paths().len()),
            ("modify_tables", self.modify_table_paths().len()),
            ("function_scans", self.function_scan_paths().len()),
            ("tid_scans", self.tid_scan_paths().len()),
            ("windows", self.window_node_paths().len()),
            ("multi_loops", self.multi_loop_paths().len()),
            ("subquery_scans", self.subquery_scan_paths().len()),
            ("setops", self.setop_node_paths().len()),
            ("lock_rows", self.lock_rows_paths().len()),
            ("values_scans", self.values_scan_paths().len()),
            ("unique_nodes", self.unique_node_paths().len()),
            ("result_nodes", self.result_node_paths().len()),
            ("project_sets", self.project_set_node_paths().len()),
            ("recursive_unions", self.recursive_union_node_paths().len()),
            ("worktable_scans", self.worktable_scan_node_paths().len()),
            ("sample_scans", self.sample_scan_paths().len()),
            ("table_functions", self.table_function_scan_paths().len()),
            ("group_nodes", self.group_node_paths().len()),
            ("memoize_nodes", self.memoize_paths().len()),
            ("incremental_sorts", self.incremental_sort_paths().len()),
            ("subplans", self.subplan_paths().len()),
            ("index_only_scans", self.index_only_scan_paths().len()),
            ("gathers", self.gather_paths().len()),
            ("merge_appends", self.merge_append_paths().len()),
            ("anti_joins", self.anti_join_paths().len()),
            ("semi_joins", self.semi_join_paths().len()),
            ("outer_joins", self.outer_join_paths().len()),
            ("heap_fetch_nodes", self.heap_fetch_paths().len()),
            ("lossy_bitmaps", self.lossy_bitmap_paths().len()),
            ("worker_shortfalls", self.worker_shortfall_paths().len()),
            ("never_executed", self.never_executed_paths().len()),
        ]
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) Markdown report
    /// with summary diagnostics and a preorder plan table.
    pub fn render_markdown(&self) -> Result<String, &'static str> {
        let mut out = String::from(if self.analyzed {
            "## PostgreSQL Query Plan (EXPLAIN ANALYZE)\n"
        } else {
            "## PostgreSQL Query Plan (EXPLAIN)\n"
        });

        let mut summary_parts = vec![format!(
            "nodes={}{}",
            self.node_count,
            if self.truncated { " [truncated]" } else { "" }
        )];
        if let Some(planning) = self.planning_time_ms {
            summary_parts.push(format!("planning={planning:.2}ms"));
        }
        if let Some(execution) = self.execution_time_ms {
            summary_parts.push(format!("execution={execution:.2}ms"));
        }
        for (label, count) in self.count_metrics() {
            if count > 0 {
                summary_parts.push(format!("{label}={count}"));
            }
        }
        out.push_str("- Summary: ");
        out.push_str(&summary_parts.join(", "));
        out.push_str(
            "\n\n| # | Operation | Target | Cost | Est Rows | Act Rows | Self | Share | Flags |\n\
             | ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |",
        );
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan markdown exceeds the 1 MiB limit");
        }

        let mut row_num = 0usize;
        append_node_markdown(self, &self.root, &mut Vec::new(), &mut row_num, &mut out)?;
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) structured JSON
    /// report for automation and incident triage.
    pub fn render_json(&self) -> Result<String, &'static str> {
        let mut nodes = Vec::new();
        append_node_json(self, &self.root, &mut Vec::new(), &mut nodes);
        let mut counts = serde_json::Map::new();
        for (label, count) in self.count_metrics() {
            counts.insert(label.to_owned(), Value::from(count));
        }
        let payload = serde_json::json!({
            "mode": if self.analyzed {
                "EXPLAIN ANALYZE"
            } else {
                "EXPLAIN"
            },
            "analyzed": self.analyzed,
            "truncated": self.truncated,
            "node_count": self.node_count,
            "planning_time_ms": self.planning_time_ms.filter(|ms| ms.is_finite()),
            "execution_time_ms": self.execution_time_ms.filter(|ms| ms.is_finite()),
            "counts": Value::Object(counts),
            "nodes": nodes,
        });
        let out =
            serde_json::to_string_pretty(&payload).map_err(|_| "failed to serialize plan JSON")?;
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan JSON exceeds the 1 MiB limit");
        }
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) RFC 4180 CSV
    /// table of all retained nodes in depth-first preorder.
    pub fn render_csv(&self) -> Result<String, &'static str> {
        let mut out = String::from(
            "index,depth,node_type,relation,index_name,total_cost,self_cost,plan_rows,actual_rows,actual_loops,actual_total_time_ms,self_time_ms,share_pct,flags",
        );
        let mut row_num = 0usize;
        append_node_delimited(
            self,
            &self.root,
            &mut Vec::new(),
            &mut row_num,
            &mut out,
            ',',
            escape_csv_cell,
            "plan CSV exceeds the 1 MiB limit",
        )?;
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) tab-separated
    /// table of all retained nodes in depth-first preorder.
    pub fn render_tsv(&self) -> Result<String, &'static str> {
        let mut out = String::from(
            "index\tdepth\tnode_type\trelation\tindex_name\ttotal_cost\tself_cost\tplan_rows\tactual_rows\tactual_loops\tactual_total_time_ms\tself_time_ms\tshare_pct\tflags",
        );
        let mut row_num = 0usize;
        append_node_delimited(
            self,
            &self.root,
            &mut Vec::new(),
            &mut row_num,
            &mut out,
            '\t',
            escape_tsv_cell,
            "plan TSV exceeds the 1 MiB limit",
        )?;
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) YAML 1.2
    /// document of all retained nodes in depth-first preorder.
    pub fn render_yaml(&self) -> Result<String, &'static str> {
        let mode = if self.analyzed {
            "EXPLAIN ANALYZE"
        } else {
            "EXPLAIN"
        };
        let planning = format_optional_yaml_float(self.planning_time_ms, 2);
        let execution = format_optional_yaml_float(self.execution_time_ms, 2);
        let mut out = format!(
            "mode: {}\nanalyzed: {}\ntruncated: {}\nnode_count: {}\nplanning_time_ms: {planning}\nexecution_time_ms: {execution}\nnodes:",
            format_plan_yaml_str(mode)?,
            self.analyzed,
            self.truncated,
            self.node_count,
        );
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan YAML exceeds the 1 MiB limit");
        }
        let mut row_num = 0usize;
        append_node_yaml(self, &self.root, &mut Vec::new(), &mut row_num, &mut out)?;
        Ok(out)
    }

    /// Renders deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) newline-delimited JSON
    /// objects across all retained nodes in depth-first preorder.
    pub fn render_ndjson(&self) -> Result<String, &'static str> {
        let mut nodes = Vec::new();
        append_node_json(self, &self.root, &mut Vec::new(), &mut nodes);
        let mut out = String::new();
        for node in nodes {
            let line =
                serde_json::to_string(&node).map_err(|_| "failed to serialize plan NDJSON")?;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&line);
            if out.len() > MAX_PLAN_JSON_BYTES {
                return Err("plan NDJSON exceeds the 1 MiB limit");
            }
        }
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) Mermaid
    /// `flowchart TD` diagram of all retained nodes and parent-child edges.
    pub fn render_mermaid(&self) -> Result<String, &'static str> {
        let mut out = String::from("flowchart TD");
        let mut next_id = 0usize;
        append_node_mermaid(self, &self.root, None, &mut next_id, &mut out)?;
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) Graphviz DOT
    /// `digraph plan` graph of all retained nodes and parent-child edges.
    pub fn render_dot(&self) -> Result<String, &'static str> {
        let mut out = String::from("digraph plan {\n    rankdir=TB;");
        let mut next_id = 0usize;
        append_node_dot(self, &self.root, None, &mut next_id, &mut out)?;
        out.push_str("\n}");
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan DOT exceeds the 1 MiB limit");
        }
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) TOML 1.0
    /// document of all retained nodes in depth-first preorder.
    pub fn render_toml(&self) -> Result<String, &'static str> {
        let mode = if self.analyzed {
            "EXPLAIN ANALYZE"
        } else {
            "EXPLAIN"
        };
        let mut out = format!(
            "mode = {}\nanalyzed = {}\ntruncated = {}\nnode_count = {}",
            format_plan_toml_str(mode),
            self.analyzed,
            self.truncated,
            self.node_count,
        );
        append_optional_toml_float(&mut out, "planning_time_ms", self.planning_time_ms, 2);
        append_optional_toml_float(&mut out, "execution_time_ms", self.execution_time_ms, 2);
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan TOML exceeds the 1 MiB limit");
        }
        let mut row_num = 0usize;
        append_node_toml(self, &self.root, &mut Vec::new(), &mut row_num, &mut out)?;
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) XML
    /// document of all retained nodes in depth-first preorder.
    pub fn render_xml(&self) -> Result<String, &'static str> {
        let mode = if self.analyzed {
            "EXPLAIN ANALYZE"
        } else {
            "EXPLAIN"
        };
        let mut out = format!(
            "<plan mode=\"{}\" analyzed=\"{}\" truncated=\"{}\" node_count=\"{}\"",
            escape_plan_xml_attr(mode),
            self.analyzed,
            self.truncated,
            self.node_count,
        );
        append_optional_xml_float(&mut out, "planning_time_ms", self.planning_time_ms, 2);
        append_optional_xml_float(&mut out, "execution_time_ms", self.execution_time_ms, 2);
        out.push_str(">\n  <nodes>");
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan XML exceeds the 1 MiB limit");
        }
        let mut row_num = 0usize;
        append_node_xml(self, &self.root, &mut Vec::new(), &mut row_num, &mut out)?;
        out.push_str("\n  </nodes>\n</plan>");
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan XML exceeds the 1 MiB limit");
        }
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) HTML
    /// `<table>` document of all retained nodes in depth-first preorder.
    pub fn render_html(&self) -> Result<String, &'static str> {
        let mode = if self.analyzed {
            "EXPLAIN ANALYZE"
        } else {
            "EXPLAIN"
        };
        let mut caption_parts = vec![
            mode.to_owned(),
            format!(
                "{} node{}",
                self.node_count,
                if self.node_count == 1 { "" } else { "s" }
            ),
        ];
        if self.truncated {
            caption_parts.push("truncated".to_owned());
        }
        if let Some(planning) = self.planning_time_ms.filter(|ms| ms.is_finite()) {
            caption_parts.push(format!("planning={planning:.2}ms"));
        }
        if let Some(execution) = self.execution_time_ms.filter(|ms| ms.is_finite()) {
            caption_parts.push(format!("execution={execution:.2}ms"));
        }
        let mut out = format!(
            "<table>\n  <caption>{}</caption>\n  \
             <thead><tr><th>#</th><th>Depth</th><th>Operation</th><th>Relation</th><th>Index</th>\
             <th>Total Cost</th><th>Self Cost</th><th>Est Rows</th><th>Act Rows</th><th>Loops</th>\
             <th>Time ms</th><th>Self ms</th><th>Share %</th><th>Flags</th></tr></thead>\n  <tbody>",
            escape_plan_html(&caption_parts.join(" | "))
        );
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan HTML exceeds the 1 MiB limit");
        }
        let mut row_num = 0usize;
        append_node_html(self, &self.root, &mut Vec::new(), &mut row_num, &mut out)?;
        out.push_str("\n  </tbody>\n</table>");
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan HTML exceeds the 1 MiB limit");
        }
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) fixed-width
    /// ASCII box table of all retained nodes in depth-first preorder.
    pub fn render_ascii(&self) -> Result<String, &'static str> {
        let mode = if self.analyzed {
            "EXPLAIN ANALYZE"
        } else {
            "EXPLAIN"
        };
        let mut summary_parts = vec![
            mode.to_owned(),
            format!(
                "{} node{}",
                self.node_count,
                if self.node_count == 1 { "" } else { "s" }
            ),
        ];
        if self.truncated {
            summary_parts.push("truncated".to_owned());
        }
        if let Some(planning) = self.planning_time_ms.filter(|ms| ms.is_finite()) {
            summary_parts.push(format!("planning={planning:.2}ms"));
        }
        if let Some(execution) = self.execution_time_ms.filter(|ms| ms.is_finite()) {
            summary_parts.push(format!("execution={execution:.2}ms"));
        }

        let headers = [
            "#",
            "Operation",
            "Target",
            "Cost",
            "Est Rows",
            "Act Rows",
            "Self",
            "Share",
            "Flags",
        ];
        let mut widths = headers.map(|h| h.chars().count());
        let mut rows = Vec::new();
        let mut row_num = 0usize;
        collect_ascii_plan_rows(self, &self.root, &mut Vec::new(), &mut row_num, &mut rows);
        for row in &rows {
            for (idx, cell) in row.iter().enumerate() {
                widths[idx] = widths[idx].max(cell.chars().count());
            }
        }

        let border = format_ascii_plan_border(&widths);
        let right_align = [true, false, false, true, true, true, true, true, false];
        let mut out = summary_parts.join(" | ");
        out.push('\n');
        out.push_str(&border);
        out.push('\n');
        out.push_str(&format_ascii_plan_row(&headers, &widths, &[false; 9]));
        out.push('\n');
        out.push_str(&border);
        for row in &rows {
            let refs = [
                row[0].as_str(),
                row[1].as_str(),
                row[2].as_str(),
                row[3].as_str(),
                row[4].as_str(),
                row[5].as_str(),
                row[6].as_str(),
                row[7].as_str(),
                row[8].as_str(),
            ];
            out.push('\n');
            out.push_str(&format_ascii_plan_row(&refs, &widths, &right_align));
            if out.len() > MAX_PLAN_JSON_BYTES {
                return Err("plan ASCII exceeds the 1 MiB limit");
            }
        }
        out.push('\n');
        out.push_str(&border);
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("plan ASCII exceeds the 1 MiB limit");
        }
        Ok(out)
    }

    /// Renders a deterministic, sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`) indented
    /// ASCII tree (`|-- ` / `` `-- ``) of all retained nodes in depth-first preorder.
    pub fn render_tree(&self) -> Result<String, &'static str> {
        let mode = if self.analyzed {
            "EXPLAIN ANALYZE"
        } else {
            "EXPLAIN"
        };
        let mut summary_parts = vec![
            mode.to_owned(),
            format!(
                "{} node{}",
                self.node_count,
                if self.node_count == 1 { "" } else { "s" }
            ),
        ];
        if let Some(planning) = self.planning_time_ms.filter(|ms| ms.is_finite()) {
            summary_parts.push(format!("plan {planning:.3}ms"));
        }
        if let Some(execution) = self.execution_time_ms.filter(|ms| ms.is_finite()) {
            summary_parts.push(format!("exec {execution:.3}ms"));
        }
        if self.truncated {
            summary_parts.push("truncated".to_owned());
        }
        let mut out = summary_parts.join(" | ");
        if out.len() > MAX_PLAN_JSON_BYTES {
            return Err("Query plan tree export exceeds the clipboard size limit.");
        }
        append_tree_plan_lines(self, &self.root, &mut Vec::new(), "", true, true, &mut out)?;
        Ok(out)
    }
}

fn append_tree_plan_lines(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    prefix: &str,
    is_last: bool,
    is_root: bool,
    out: &mut String,
) -> Result<(), &'static str> {
    let op = sanitize_ascii_cell(&node.node_type);
    let target = format_ascii_target(node);
    let target_suffix = if target == "-" {
        String::new()
    } else {
        format!(" on {target}")
    };
    let cost = node
        .total_cost
        .filter(|c| c.is_finite())
        .map_or_else(|| "-".to_owned(), |c| format!("{c:.2}"));
    let est_rows = node
        .plan_rows
        .filter(|r| r.is_finite())
        .map_or_else(|| "-".to_owned(), |r| format!("{r:.0}"));
    let act_suffix = if doc.analyzed {
        match node.actual_rows.filter(|r| r.is_finite()) {
            Some(r) => match node.actual_loops.filter(|l| l.is_finite() && *l > 1.0) {
                Some(loops) => format!(", act={r:.0} x{loops:.0}"),
                None => format!(", act={r:.0}"),
            },
            None => String::new(),
        }
    } else {
        String::new()
    };
    let self_metric = if doc.analyzed {
        node.exclusive_time_ms()
            .map_or_else(|| "-".to_owned(), |ms| format!("{ms:.3}ms"))
    } else {
        node.exclusive_cost()
            .map_or_else(|| "-".to_owned(), |c| format!("{c:.2}"))
    };
    let share = node
        .share_of_root(&doc.root, doc.analyzed)
        .map_or_else(|| "-".to_owned(), |s| format!("{:.1}%", s * 100.0));
    let flags_list = node_flags(doc, node, path);
    let flags_suffix = if flags_list.is_empty() {
        String::new()
    } else {
        format!(" [{}]", flags_list.join(", "))
    };
    let connector = if is_root {
        ""
    } else if is_last {
        "`-- "
    } else {
        "|-- "
    };

    out.push('\n');
    out.push_str(prefix);
    out.push_str(connector);
    out.push_str(&format!(
        "{op}{target_suffix} (cost={cost}, est={est_rows}{act_suffix}, self={self_metric}, {share}){flags_suffix}"
    ));
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("Query plan tree export exceeds the clipboard size limit.");
    }

    let child_prefix = if is_root {
        String::new()
    } else if is_last {
        format!("{prefix}    ")
    } else {
        format!("{prefix}|   ")
    };
    let child_count = node.children.len();
    for (idx, child) in node.children.iter().enumerate() {
        path.push(idx);
        append_tree_plan_lines(
            doc,
            child,
            path,
            &child_prefix,
            idx + 1 == child_count,
            false,
            out,
        )?;
        path.pop();
    }
    Ok(())
}

fn sanitize_ascii_cell(raw: &str) -> String {
    crate::query::value::sanitize_for_display(raw).replace(['\r', '\n'], " ")
}

fn format_ascii_target(node: &PlanNode) -> String {
    let rel = node
        .relation
        .as_deref()
        .map(sanitize_ascii_cell)
        .filter(|s| !s.is_empty());
    let idx = node
        .index
        .as_deref()
        .map(sanitize_ascii_cell)
        .filter(|s| !s.is_empty());
    match (rel, idx) {
        (Some(r), Some(i)) => format!("{r} ({i})"),
        (Some(r), None) => r,
        (None, Some(i)) => i,
        (None, None) => "-".to_owned(),
    }
}

fn collect_ascii_plan_rows(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    row_num: &mut usize,
    rows: &mut Vec<[String; 9]>,
) {
    *row_num += 1;
    let op_raw = sanitize_ascii_cell(&node.node_type);
    let op = if path.is_empty() {
        op_raw
    } else {
        format!("{}> {}", "-".repeat(path.len()), op_raw)
    };
    let target = format_ascii_target(node);
    let cost = node
        .total_cost
        .filter(|c| c.is_finite())
        .map_or_else(|| "-".to_owned(), |c| format!("{c:.2}"));
    let est_rows = node
        .plan_rows
        .filter(|r| r.is_finite())
        .map_or_else(|| "-".to_owned(), |r| format!("{r:.0}"));
    let act_rows = node.actual_rows.filter(|r| r.is_finite()).map_or_else(
        || "-".to_owned(),
        |r| match node.actual_loops.filter(|l| l.is_finite() && *l > 1.0) {
            Some(loops) => format!("{r:.0} x{loops:.0}"),
            None => format!("{r:.0}"),
        },
    );
    let self_metric = if doc.analyzed {
        node.exclusive_time_ms()
            .map_or_else(|| "-".to_owned(), |ms| format!("{ms:.3}ms"))
    } else {
        node.exclusive_cost()
            .map_or_else(|| "-".to_owned(), |c| format!("{c:.2}"))
    };
    let share = node
        .share_of_root(&doc.root, doc.analyzed)
        .map_or_else(|| "-".to_owned(), |s| format!("{:.1}%", s * 100.0));
    let flags_list = node_flags(doc, node, path);
    let flags = if flags_list.is_empty() {
        "-".to_owned()
    } else {
        flags_list.join(", ")
    };

    rows.push([
        row_num.to_string(),
        op,
        target,
        cost,
        est_rows,
        act_rows,
        self_metric,
        share,
        flags,
    ]);
    for (idx, child) in node.children.iter().enumerate() {
        path.push(idx);
        collect_ascii_plan_rows(doc, child, path, row_num, rows);
        path.pop();
    }
}

fn format_ascii_plan_border(widths: &[usize; 9]) -> String {
    let mut out = String::from("+");
    for width in widths {
        out.push_str(&"-".repeat(width + 2));
        out.push('+');
    }
    out
}

fn format_ascii_plan_row(
    cells: &[&str; 9],
    widths: &[usize; 9],
    right_align: &[bool; 9],
) -> String {
    let mut out = String::from("|");
    for idx in 0..9 {
        let cell = cells[idx];
        let pad = widths[idx].saturating_sub(cell.chars().count());
        out.push(' ');
        if right_align[idx] {
            for _ in 0..pad {
                out.push(' ');
            }
            out.push_str(cell);
        } else {
            out.push_str(cell);
            for _ in 0..pad {
                out.push(' ');
            }
        }
        out.push_str(" |");
    }
    out
}

fn escape_plan_html(raw: &str) -> String {
    let cleaned = crate::query::value::sanitize_for_display(raw);
    let mut out = String::with_capacity(cleaned.len());
    for ch in cleaned.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn format_optional_html_float(value: Option<f64>, decimals: usize) -> String {
    value
        .filter(|v| v.is_finite())
        .map(|v| format!("{v:.decimals$}"))
        .unwrap_or_default()
}

fn append_node_html(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    row_num: &mut usize,
    out: &mut String,
) -> Result<(), &'static str> {
    *row_num += 1;
    let flags = node_flags(doc, node, path).join(",");
    out.push_str(&format!(
        "\n    <tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
        *row_num,
        path.len(),
        escape_plan_html(&node.node_type),
        escape_plan_html(node.relation.as_deref().unwrap_or("")),
        escape_plan_html(node.index.as_deref().unwrap_or("")),
        format_optional_html_float(node.total_cost, 2),
        format_optional_html_float(node.exclusive_cost(), 2),
        format_optional_html_float(node.plan_rows, 0),
        format_optional_html_float(node.actual_rows, 0),
        format_optional_html_float(node.actual_loops, 0),
        format_optional_html_float(node.actual_total_time, 3),
        format_optional_html_float(node.exclusive_time_ms(), 3),
        format_optional_html_float(
            node.share_of_root(&doc.root, doc.analyzed).map(|s| s * 100.0),
            1
        ),
        escape_plan_html(&flags),
    ));
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan HTML exceeds the 1 MiB limit");
    }
    for (idx, child) in node.children.iter().enumerate() {
        path.push(idx);
        append_node_html(doc, child, path, row_num, out)?;
        path.pop();
    }
    Ok(())
}

fn escape_plan_xml_attr(raw: &str) -> String {
    let cleaned = crate::query::value::sanitize_for_display(raw);
    let mut out = String::with_capacity(cleaned.len());
    for ch in cleaned.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn append_optional_xml_float(out: &mut String, key: &str, value: Option<f64>, decimals: usize) {
    if let Some(v) = value.filter(|v| v.is_finite()) {
        out.push_str(&format!(" {key}=\"{v:.decimals$}\""));
    }
}

fn append_node_xml(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    row_num: &mut usize,
    out: &mut String,
) -> Result<(), &'static str> {
    *row_num += 1;
    out.push_str(&format!(
        "\n    <node index=\"{}\" depth=\"{}\" node_type=\"{}\"",
        *row_num,
        path.len(),
        escape_plan_xml_attr(&node.node_type),
    ));
    if let Some(relation) = node.relation.as_deref() {
        out.push_str(&format!(" relation=\"{}\"", escape_plan_xml_attr(relation)));
    }
    if let Some(index_name) = node.index.as_deref() {
        out.push_str(&format!(
            " index_name=\"{}\"",
            escape_plan_xml_attr(index_name)
        ));
    }
    append_optional_xml_float(out, "total_cost", node.total_cost, 2);
    append_optional_xml_float(out, "self_cost", node.exclusive_cost(), 2);
    append_optional_xml_float(out, "plan_rows", node.plan_rows, 0);
    append_optional_xml_float(out, "actual_rows", node.actual_rows, 0);
    append_optional_xml_float(out, "actual_loops", node.actual_loops, 0);
    append_optional_xml_float(out, "actual_total_time_ms", node.actual_total_time, 3);
    append_optional_xml_float(out, "self_time_ms", node.exclusive_time_ms(), 3);
    append_optional_xml_float(
        out,
        "share_pct",
        node.share_of_root(&doc.root, doc.analyzed)
            .map(|s| s * 100.0),
        1,
    );
    let flags = node_flags(doc, node, path);
    if !flags.is_empty() {
        out.push_str(&format!(
            " flags=\"{}\"",
            escape_plan_xml_attr(&flags.join(","))
        ));
    }
    out.push_str("/>");
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan XML exceeds the 1 MiB limit");
    }
    for (idx, child) in node.children.iter().enumerate() {
        path.push(idx);
        append_node_xml(doc, child, path, row_num, out)?;
        path.pop();
    }
    Ok(())
}

fn format_plan_toml_str(raw: &str) -> String {
    let cleaned = crate::query::value::sanitize_for_display(raw);
    let mut out = String::with_capacity(cleaned.len() + 2);
    out.push('"');
    for ch in cleaned.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn append_optional_toml_float(out: &mut String, key: &str, value: Option<f64>, decimals: usize) {
    if let Some(v) = value.filter(|v| v.is_finite()) {
        out.push_str(&format!("\n{key} = {v:.decimals$}"));
    }
}

fn append_node_toml(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    row_num: &mut usize,
    out: &mut String,
) -> Result<(), &'static str> {
    *row_num += 1;
    out.push_str(&format!(
        "\n\n[[nodes]]\nindex = {}\ndepth = {}\nnode_type = {}",
        *row_num,
        path.len(),
        format_plan_toml_str(&node.node_type),
    ));
    if let Some(relation) = node.relation.as_deref() {
        out.push_str(&format!("\nrelation = {}", format_plan_toml_str(relation)));
    }
    if let Some(index_name) = node.index.as_deref() {
        out.push_str(&format!(
            "\nindex_name = {}",
            format_plan_toml_str(index_name)
        ));
    }
    append_optional_toml_float(out, "total_cost", node.total_cost, 2);
    append_optional_toml_float(out, "self_cost", node.exclusive_cost(), 2);
    append_optional_toml_float(out, "plan_rows", node.plan_rows, 0);
    append_optional_toml_float(out, "actual_rows", node.actual_rows, 0);
    append_optional_toml_float(out, "actual_loops", node.actual_loops, 0);
    append_optional_toml_float(out, "actual_total_time_ms", node.actual_total_time, 3);
    append_optional_toml_float(out, "self_time_ms", node.exclusive_time_ms(), 3);
    append_optional_toml_float(
        out,
        "share_pct",
        node.share_of_root(&doc.root, doc.analyzed)
            .map(|s| s * 100.0),
        1,
    );
    let flags = node_flags(doc, node, path);
    let flags_toml = flags
        .iter()
        .map(|flag| format_plan_toml_str(flag))
        .collect::<Vec<_>>()
        .join(", ");
    out.push_str(&format!("\nflags = [{flags_toml}]"));
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan TOML exceeds the 1 MiB limit");
    }
    for (idx, child) in node.children.iter().enumerate() {
        path.push(idx);
        append_node_toml(doc, child, path, row_num, out)?;
        path.pop();
    }
    Ok(())
}

fn sanitize_mermaid_label(raw: &str) -> String {
    crate::query::value::sanitize_for_display(raw)
        .replace(['\r', '\n'], " ")
        .replace('"', "'")
}

fn sanitize_dot_label(raw: &str) -> String {
    crate::query::value::sanitize_for_display(raw)
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

fn format_node_graph_label(
    doc: &PlanDocument,
    node: &PlanNode,
    sanitize: fn(&str) -> String,
) -> String {
    let mut label = sanitize(&node.node_type);
    if let Some(relation) = &node.relation {
        label.push_str(" on ");
        label.push_str(&sanitize(relation));
    }
    if let Some(index) = &node.index {
        label.push_str(" using ");
        label.push_str(&sanitize(index));
    }
    if let Some(cost) = node.total_cost.filter(|c| c.is_finite()) {
        label.push_str(&format!(" | cost={cost:.2}"));
    }
    if let Some(rows) = node.plan_rows.filter(|r| r.is_finite()) {
        label.push_str(&format!(" | rows={rows:.0}"));
    }
    if doc.analyzed
        && let Some(actual_ms) = node.actual_total_time.filter(|t| t.is_finite())
    {
        label.push_str(&format!(" | actual={actual_ms:.3}ms"));
    }
    if node.has_multi_loop()
        && let Some(loops) = node.actual_loops.filter(|l| l.is_finite())
    {
        label.push_str(&format!(" | loops={loops:.0}"));
    }
    label
}

fn append_node_mermaid(
    doc: &PlanDocument,
    node: &PlanNode,
    parent_id: Option<usize>,
    next_id: &mut usize,
    out: &mut String,
) -> Result<(), &'static str> {
    *next_id += 1;
    let id = *next_id;
    let label = format_node_graph_label(doc, node, sanitize_mermaid_label);
    out.push_str(&format!("\n    n{id}[\"{label}\"]"));
    if let Some(parent) = parent_id {
        out.push_str(&format!("\n    n{parent} --> n{id}"));
    }
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan Mermaid exceeds the 1 MiB limit");
    }
    for child in &node.children {
        append_node_mermaid(doc, child, Some(id), next_id, out)?;
    }
    Ok(())
}

fn append_node_dot(
    doc: &PlanDocument,
    node: &PlanNode,
    parent_id: Option<usize>,
    next_id: &mut usize,
    out: &mut String,
) -> Result<(), &'static str> {
    *next_id += 1;
    let id = *next_id;
    let label = format_node_graph_label(doc, node, sanitize_dot_label);
    out.push_str(&format!("\n    n{id} [label=\"{label}\"];"));
    if let Some(parent) = parent_id {
        out.push_str(&format!("\n    n{parent} -> n{id};"));
    }
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan DOT exceeds the 1 MiB limit");
    }
    for child in &node.children {
        append_node_dot(doc, child, Some(id), next_id, out)?;
    }
    Ok(())
}

fn format_plan_yaml_str(raw: &str) -> Result<String, &'static str> {
    let cleaned = crate::query::value::sanitize_for_display(raw);
    let trimmed = cleaned.trim();
    let is_keyword = matches!(
        cleaned.to_ascii_lowercase().as_str(),
        "null" | "~" | "true" | "false" | "yes" | "no" | "on" | "off"
    );
    let needs_quotes = cleaned.is_empty()
        || trimmed.len() != cleaned.len()
        || is_keyword
        || cleaned.parse::<i64>().is_ok()
        || cleaned.parse::<f64>().is_ok()
        || cleaned.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    ':' | '#'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | ','
                        | '&'
                        | '*'
                        | '!'
                        | '|'
                        | '>'
                        | '\''
                        | '"'
                        | '%'
                        | '@'
                        | '`'
                        | '?'
                        | '-'
                        | '\\'
                )
        });
    if needs_quotes {
        serde_json::to_string(&cleaned).map_err(|_| "failed to format plan YAML string")
    } else {
        Ok(cleaned)
    }
}

fn format_optional_yaml_str(raw: Option<&str>) -> Result<String, &'static str> {
    match raw {
        Some(value) => format_plan_yaml_str(value),
        None => Ok("null".to_owned()),
    }
}

fn format_optional_yaml_float(value: Option<f64>, decimals: usize) -> String {
    match value.filter(|v| v.is_finite()) {
        Some(v) => format!("{v:.decimals$}"),
        None => "null".to_owned(),
    }
}

fn append_node_yaml(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    row_num: &mut usize,
    out: &mut String,
) -> Result<(), &'static str> {
    *row_num += 1;
    let node_type = format_plan_yaml_str(&node.node_type)?;
    let relation = format_optional_yaml_str(node.relation.as_deref())?;
    let index_name = format_optional_yaml_str(node.index.as_deref())?;
    let total_cost = format_optional_yaml_float(node.total_cost, 2);
    let self_cost = format_optional_yaml_float(node.exclusive_cost(), 2);
    let plan_rows = format_optional_yaml_float(node.plan_rows, 0);
    let actual_rows = format_optional_yaml_float(node.actual_rows, 0);
    let actual_loops = format_optional_yaml_float(node.actual_loops, 0);
    let actual_total_time_ms = format_optional_yaml_float(node.actual_total_time, 3);
    let self_time_ms = format_optional_yaml_float(node.exclusive_time_ms(), 3);
    let share_pct = format_optional_yaml_float(
        node.share_of_root(&doc.root, doc.analyzed)
            .map(|s| s * 100.0),
        1,
    );
    let flags = node_flags(doc, node, path);
    let flags_yaml = if flags.is_empty() {
        "[]".to_owned()
    } else {
        format!("[{}]", flags.join(", "))
    };
    out.push_str(&format!(
        "\n  - index: {}\n    depth: {}\n    node_type: {node_type}\n    relation: {relation}\n    index_name: {index_name}\n    total_cost: {total_cost}\n    self_cost: {self_cost}\n    plan_rows: {plan_rows}\n    actual_rows: {actual_rows}\n    actual_loops: {actual_loops}\n    actual_total_time_ms: {actual_total_time_ms}\n    self_time_ms: {self_time_ms}\n    share_pct: {share_pct}\n    flags: {flags_yaml}",
        *row_num,
        path.len(),
    ));
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan YAML exceeds the 1 MiB limit");
    }
    for (idx, child) in node.children.iter().enumerate() {
        path.push(idx);
        append_node_yaml(doc, child, path, row_num, out)?;
        path.pop();
    }
    Ok(())
}

fn escape_csv_cell(raw: &str) -> String {
    let cleaned = crate::query::value::sanitize_for_display(raw).replace(['\r', '\n'], " ");
    let needs_quotes = cleaned.contains(',')
        || cleaned.contains('"')
        || cleaned.starts_with(char::is_whitespace)
        || cleaned.ends_with(char::is_whitespace);
    if needs_quotes {
        format!("\"{}\"", cleaned.replace('"', "\"\""))
    } else {
        cleaned
    }
}

fn escape_tsv_cell(raw: &str) -> String {
    crate::query::value::sanitize_for_display(raw).replace(['\t', '\r', '\n'], " ")
}

fn node_flags(doc: &PlanDocument, node: &PlanNode, path: &[usize]) -> Vec<&'static str> {
    let mut flags = Vec::new();
    if doc.is_attention_path(path) {
        flags.push("hotspot");
    }
    if node.estimate_mismatch() {
        flags.push("mismatch");
    }
    if node.is_seq_scan() {
        flags.push("seq-scan");
    }
    if node.is_index_scan() {
        flags.push("index-scan");
    }
    if node.is_bitmap_scan() {
        flags.push("bitmap-scan");
    }
    if node.is_nested_loop() {
        flags.push("nested-loop");
    }
    if node.is_merge_join() {
        flags.push("merge-join");
    }
    if node.is_materialize_node() {
        flags.push("materialize");
    }
    if node.is_append_node() {
        flags.push("append");
    }
    if node.is_limit_node() {
        flags.push("limit");
    }
    if node.is_modify_table() {
        flags.push("modify-table");
    }
    if node.is_function_scan() {
        flags.push("function-scan");
    }
    if node.is_tid_scan() {
        flags.push("tid-scan");
    }
    if node.is_window_node() {
        flags.push("window");
    }
    if node.has_multi_loop() {
        flags.push("multi-loop");
    }
    if node.is_subquery_scan() {
        flags.push("subquery-scan");
    }
    if node.is_setop_node() {
        flags.push("setop");
    }
    if node.is_lock_rows_node() {
        flags.push("lock-rows");
    }
    if node.is_values_scan() {
        flags.push("values-scan");
    }
    if node.is_unique_node() {
        flags.push("unique");
    }
    if node.is_result_node() {
        flags.push("result");
    }
    if node.is_project_set_node() {
        flags.push("project-set");
    }
    if node.is_recursive_union_node() {
        flags.push("recursive-union");
    }
    if node.is_worktable_scan_node() {
        flags.push("worktable-scan");
    }
    if node.is_sample_scan_node() {
        flags.push("sample-scan");
    }
    if node.is_table_function_scan() {
        flags.push("table-function");
    }
    if node.is_group_node() {
        flags.push("group");
    }
    if node.is_memoize_node() {
        flags.push("memoize");
    }
    if node.is_incremental_sort_node() {
        flags.push("incremental-sort");
    }
    if node.is_subplan_node() {
        flags.push("subplan");
    }
    if node.is_index_only_scan() {
        flags.push("index-only-scan");
    }
    if node.is_gather_node() {
        flags.push("gather");
    }
    if node.is_merge_append_node() {
        flags.push("merge-append");
    }
    if node.is_anti_join() {
        flags.push("anti-join");
    }
    if node.is_semi_join() {
        flags.push("semi-join");
    }
    if node.is_outer_join() {
        flags.push("outer-join");
    }
    if node.has_heap_fetches() {
        flags.push("heap-fetches");
    }
    if node.has_lossy_bitmap() {
        flags.push("lossy-bitmap");
    }
    if node.has_worker_shortfall() {
        flags.push("worker-shortfall");
    }
    if node.is_never_executed() {
        flags.push("never-executed");
    }
    if node.is_parallel_node() {
        flags.push("parallel");
    }
    if node.is_cte_node() {
        flags.push("cte");
    }
    if node.is_aggregate_node() {
        flags.push("aggregate");
    }
    if node.has_disk_spill() {
        flags.push("disk-spill");
    }
    if node.has_filter_discards() {
        flags.push("filter-discard");
    }
    if node.has_buffer_reads() {
        flags.push("buffer-read");
    }
    flags
}

#[allow(clippy::too_many_arguments)]
fn append_node_delimited(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    row_num: &mut usize,
    out: &mut String,
    delimiter: char,
    escape: fn(&str) -> String,
    limit_error: &'static str,
) -> Result<(), &'static str> {
    *row_num += 1;
    let node_type = escape(&node.node_type);
    let relation = node.relation.as_deref().map(escape).unwrap_or_default();
    let index_name = node.index.as_deref().map(escape).unwrap_or_default();
    let total_cost = node
        .total_cost
        .filter(|c| c.is_finite())
        .map_or_else(String::new, |c| format!("{c:.2}"));
    let self_cost = node
        .exclusive_cost()
        .map_or_else(String::new, |c| format!("{c:.2}"));
    let plan_rows = node
        .plan_rows
        .filter(|r| r.is_finite())
        .map_or_else(String::new, |r| format!("{r:.0}"));
    let actual_rows = node
        .actual_rows
        .filter(|r| r.is_finite())
        .map_or_else(String::new, |r| format!("{r:.0}"));
    let actual_loops = node
        .actual_loops
        .filter(|l| l.is_finite())
        .map_or_else(String::new, |l| format!("{l:.0}"));
    let actual_total_time_ms = node
        .actual_total_time
        .filter(|t| t.is_finite())
        .map_or_else(String::new, |t| format!("{t:.3}"));
    let self_time_ms = node
        .exclusive_time_ms()
        .map_or_else(String::new, |ms| format!("{ms:.3}"));
    let share_pct = node
        .share_of_root(&doc.root, doc.analyzed)
        .map_or_else(String::new, |s| format!("{:.1}", s * 100.0));
    let flags_cell = escape(&node_flags(doc, node, path).join(";"));

    out.push('\n');
    out.push_str(&format!(
        "{}{delimiter}{}{delimiter}{node_type}{delimiter}{relation}{delimiter}{index_name}{delimiter}{total_cost}{delimiter}{self_cost}{delimiter}{plan_rows}{delimiter}{actual_rows}{delimiter}{actual_loops}{delimiter}{actual_total_time_ms}{delimiter}{self_time_ms}{delimiter}{share_pct}{delimiter}{flags_cell}",
        *row_num,
        path.len(),
    ));
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err(limit_error);
    }
    for (idx, child) in node.children.iter().enumerate() {
        path.push(idx);
        append_node_delimited(
            doc,
            child,
            path,
            row_num,
            out,
            delimiter,
            escape,
            limit_error,
        )?;
        path.pop();
    }
    Ok(())
}

fn append_node_json(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    nodes: &mut Vec<Value>,
) {
    let index = nodes.len() + 1;
    let mut markers = Vec::new();
    if doc.is_attention_path(path) {
        markers.push("hotspot");
    }
    if node.estimate_mismatch() {
        markers.push("estimate_mismatch");
    }
    if node.has_disk_spill() {
        markers.push("disk_spill");
    }
    if node.has_filter_discards() {
        markers.push("filter_discards");
    }
    if node.has_buffer_reads() {
        markers.push("buffer_reads");
    }
    if node.has_multi_loop() {
        markers.push("multi_loop");
    }
    let facts: Vec<Value> = node
        .facts
        .iter()
        .map(|fact| {
            serde_json::json!({
                "label": crate::query::value::sanitize_for_display(&fact.label),
                "value": crate::query::value::sanitize_for_display(&fact.value),
            })
        })
        .collect();
    let share_pct = node
        .share_of_root(&doc.root, doc.analyzed)
        .map(|share| (share * 1000.0).round() / 10.0);
    nodes.push(serde_json::json!({
        "index": index,
        "path": path.clone(),
        "depth": path.len(),
        "node_type": crate::query::value::sanitize_for_display(&node.node_type),
        "relation": node.relation.as_deref().map(crate::query::value::sanitize_for_display),
        "index_name": node.index.as_deref().map(crate::query::value::sanitize_for_display),
        "startup_cost": node.startup_cost.filter(|c| c.is_finite()),
        "total_cost": node.total_cost.filter(|c| c.is_finite()),
        "self_cost": node.exclusive_cost(),
        "plan_rows": node.plan_rows.filter(|r| r.is_finite()),
        "actual_rows": node.actual_rows.filter(|r| r.is_finite()),
        "actual_loops": node.actual_loops.filter(|l| l.is_finite()),
        "estimate_ratio": node.estimate_ratio(),
        "actual_total_time_ms": node.actual_total_time.filter(|t| t.is_finite()),
        "self_time_ms": node.exclusive_time_ms(),
        "share_pct": share_pct,
        "markers": markers,
        "facts": facts,
    }));
    for (child_idx, child) in node.children.iter().enumerate() {
        path.push(child_idx);
        append_node_json(doc, child, path, nodes);
        path.pop();
    }
}

fn sanitize_markdown_cell(raw: &str) -> String {
    crate::query::value::sanitize_for_display(raw)
        .replace('|', "\\|")
        .replace(['\r', '\n'], " ")
}

fn format_markdown_target(node: &PlanNode) -> String {
    let rel = node
        .relation
        .as_deref()
        .map(sanitize_markdown_cell)
        .filter(|s| !s.is_empty());
    let idx = node
        .index
        .as_deref()
        .map(sanitize_markdown_cell)
        .filter(|s| !s.is_empty());
    match (rel, idx) {
        (Some(r), Some(i)) => format!("{r} ({i})"),
        (Some(r), None) => r,
        (None, Some(i)) => i,
        (None, None) => "-".to_owned(),
    }
}

fn append_node_markdown(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    row_num: &mut usize,
    out: &mut String,
) -> Result<(), &'static str> {
    *row_num += 1;
    let op_raw = sanitize_markdown_cell(&node.node_type);
    let op = if path.is_empty() {
        op_raw
    } else {
        format!("{}> {}", "-".repeat(path.len()), op_raw)
    };
    let target = format_markdown_target(node);
    let cost = node
        .total_cost
        .filter(|c| c.is_finite())
        .map_or_else(|| "-".to_owned(), |c| format!("{c:.2}"));
    let est_rows = node
        .plan_rows
        .filter(|r| r.is_finite())
        .map_or_else(|| "-".to_owned(), |r| format!("{r:.0}"));
    let act_rows = node.actual_rows.filter(|r| r.is_finite()).map_or_else(
        || "-".to_owned(),
        |r| match node.actual_loops.filter(|l| l.is_finite() && *l > 1.0) {
            Some(loops) => format!("{r:.0} x{loops:.0}"),
            None => format!("{r:.0}"),
        },
    );
    let self_metric = if doc.analyzed {
        node.exclusive_time_ms()
            .map_or_else(|| "-".to_owned(), |ms| format!("{ms:.3}ms"))
    } else {
        node.exclusive_cost()
            .map_or_else(|| "-".to_owned(), |c| format!("{c:.2}"))
    };
    let share = node
        .share_of_root(&doc.root, doc.analyzed)
        .map_or_else(|| "-".to_owned(), |s| format!("{:.1}%", s * 100.0));

    let mut flags = Vec::new();
    if doc.is_attention_path(path) {
        flags.push("hotspot");
    }
    if node.estimate_mismatch() {
        flags.push("mismatch");
    }
    if node.is_seq_scan() {
        flags.push("seq-scan");
    }
    if node.is_index_scan() {
        flags.push("index-scan");
    }
    if node.is_nested_loop() {
        flags.push("nested-loop");
    }
    if node.is_parallel_node() {
        flags.push("parallel");
    }
    if node.has_disk_spill() {
        flags.push("disk-spill");
    }
    if node.has_filter_discards() {
        flags.push("filter-discard");
    }
    let flags_cell = if flags.is_empty() {
        "-".to_owned()
    } else {
        flags.join(", ")
    };

    out.push_str(&format!(
        "\n| {} | {op} | {target} | {cost} | {est_rows} | {act_rows} | {self_metric} | {share} | {flags_cell} |",
        *row_num
    ));
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan markdown exceeds the 1 MiB limit");
    }

    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        append_node_markdown(doc, child, path, row_num, out)?;
        path.pop();
    }
    Ok(())
}

fn append_node_summary(
    doc: &PlanDocument,
    node: &PlanNode,
    path: &mut Vec<usize>,
    out: &mut String,
) -> Result<(), &'static str> {
    out.push('\n');
    for _ in 0..path.len() {
        out.push_str("  ");
    }
    out.push_str("-> ");
    out.push_str(&crate::query::value::sanitize_for_display(&node.node_type));
    if let Some(relation) = &node.relation {
        out.push_str(" on ");
        out.push_str(&crate::query::value::sanitize_for_display(relation));
    }
    if let Some(index) = &node.index {
        out.push_str(" using ");
        out.push_str(&crate::query::value::sanitize_for_display(index));
    }

    let mut metrics = Vec::new();
    if let Some(cost) = node.total_cost.filter(|c| c.is_finite()) {
        metrics.push(format!("cost={cost:.2}"));
    }
    if let Some(plan_rows) = node.plan_rows.filter(|r| r.is_finite()) {
        metrics.push(format!("rows={plan_rows:.0}"));
    }
    if doc.analyzed {
        if let Some(actual_ms) = node.actual_total_time.filter(|t| t.is_finite()) {
            metrics.push(format!("actual={actual_ms:.3}ms"));
        }
        if let Some(actual_rows) = node.actual_rows.filter(|r| r.is_finite()) {
            metrics.push(format!("actual_rows={actual_rows:.0}"));
        }
        if let Some(loops) = node.actual_loops.filter(|l| l.is_finite()) {
            metrics.push(format!("loops={loops:.0}"));
        }
        if let Some(self_ms) = node.exclusive_time_ms() {
            metrics.push(format!("self={self_ms:.3}ms"));
        }
    }
    if !metrics.is_empty() {
        out.push_str(" (");
        out.push_str(&metrics.join(", "));
        out.push(')');
    }
    if doc.is_attention_path(path) {
        out.push_str(" [hotspot]");
    }
    if node.estimate_mismatch() {
        out.push_str(" [estimate mismatch]");
    }
    if out.len() > MAX_PLAN_JSON_BYTES {
        return Err("plan summary exceeds the 1 MiB limit");
    }

    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        append_node_summary(doc, child, path, out)?;
        path.pop();
    }
    Ok(())
}

/// One operation in a PostgreSQL plan tree.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanNode {
    /// PostgreSQL's operation name, for example `Seq Scan`.
    pub node_type: String,
    /// Relation name when the server supplied one.
    pub relation: Option<String>,
    /// Index name when the server supplied one.
    pub index: Option<String>,
    /// Estimated startup cost in planner cost units.
    pub startup_cost: Option<f64>,
    /// Estimated total cost in planner cost units.
    pub total_cost: Option<f64>,
    /// Estimated rows per node execution.
    pub plan_rows: Option<f64>,
    /// Estimated row width.
    pub plan_width: Option<f64>,
    /// Observed startup time per loop, in milliseconds.
    pub actual_startup_time: Option<f64>,
    /// Observed total time per loop, in milliseconds.
    pub actual_total_time: Option<f64>,
    /// Observed rows per loop.
    pub actual_rows: Option<f64>,
    /// Number of times this node ran.
    pub actual_loops: Option<f64>,
    /// Bounded supplementary server facts retained for the UI.
    pub facts: Vec<PlanFact>,
    /// Child operations in PostgreSQL's order.
    pub children: Vec<PlanNode>,
}

impl PlanNode {
    /// Whether this node is a PostgreSQL `Seq Scan` operation.
    #[must_use]
    pub fn is_seq_scan(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Seq Scan")
    }

    /// Whether PostgreSQL reported disk spilling on this node (temp blocks, disk sort, or multi-batch hash).
    #[must_use]
    pub fn has_disk_spill(&self) -> bool {
        self.facts.iter().any(|fact| match fact.label.as_str() {
            "Temp Written Blocks" | "Temp Read Blocks" => fact
                .value
                .trim()
                .parse::<f64>()
                .is_ok_and(|blocks| blocks.is_finite() && blocks > 0.0),
            "Sort Space Type" => fact.value.trim().eq_ignore_ascii_case("Disk"),
            "Hash Batches" => fact
                .value
                .trim()
                .parse::<u64>()
                .is_ok_and(|batches| batches > 1),
            _ => false,
        })
    }

    /// The first fact with exactly this label, trimmed.
    fn fact_value(&self, label: &str) -> Option<&str> {
        self.facts
            .iter()
            .find(|fact| fact.label == label)
            .map(|fact| fact.value.trim())
    }

    fn positive_fact(&self, label: &str) -> Option<f64> {
        self.fact_value(label)?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0)
    }

    /// `Heap Fetches` reported by an Index Only Scan, when positive (`EXPLAIN ANALYZE` only).
    #[must_use]
    pub fn heap_fetches(&self) -> Option<f64> {
        self.positive_fact("Heap Fetches")
    }

    /// Whether this node reports positive `Heap Fetches`.
    #[must_use]
    pub fn has_heap_fetches(&self) -> bool {
        self.heap_fetches().is_some()
    }

    /// Lossy heap blocks reported for this node, when positive (`EXPLAIN ANALYZE` only).
    ///
    /// Adds the node's own `Lossy Heap Blocks` to the counts reported per worker
    /// under `Workers`. A server that reports no worker counts leaves only the
    /// node's own figure.
    #[must_use]
    pub fn lossy_heap_blocks(&self) -> Option<f64> {
        let total = self.positive_fact("Lossy Heap Blocks").unwrap_or(0.0)
            + self.positive_fact(WORKER_LOSSY_FACT).unwrap_or(0.0);
        (total.is_finite() && total > 0.0).then_some(total)
    }

    /// Whether this node reports positive `Lossy Heap Blocks`.
    #[must_use]
    pub fn has_lossy_bitmap(&self) -> bool {
        self.lossy_heap_blocks().is_some()
    }

    /// `(planned, launched)` when an executed node launched fewer workers than planned.
    ///
    /// A node that never ran also reports `Workers Launched` 0, so it does not count.
    #[must_use]
    pub fn worker_shortfall(&self) -> Option<(u64, u64)> {
        if !self.actual_loops.is_some_and(|loops| loops > 0.0) {
            return None;
        }
        let planned = self.fact_value("Workers Planned")?.parse::<u64>().ok()?;
        let launched = self.fact_value("Workers Launched")?.parse::<u64>().ok()?;
        (launched < planned).then_some((planned, launched))
    }

    /// Whether this node launched fewer workers than planned.
    #[must_use]
    pub fn has_worker_shortfall(&self) -> bool {
        self.worker_shortfall().is_some()
    }

    /// Whether PostgreSQL reported that this node never ran (`Actual Loops` 0).
    #[must_use]
    pub fn is_never_executed(&self) -> bool {
        self.actual_loops.is_some_and(|loops| loops == 0.0)
    }

    /// Total rows discarded by filter or index recheck predicates on this node, when positive.
    #[must_use]
    pub fn filter_removed_rows(&self) -> Option<f64> {
        let mut total = 0.0_f64;
        for fact in &self.facts {
            if matches!(
                fact.label.as_str(),
                "Rows Removed by Filter" | "Rows Removed by Index Recheck"
            ) && let Ok(removed) = fact.value.trim().parse::<f64>()
                && removed.is_finite()
                && removed > 0.0
            {
                total += removed;
            }
        }
        (total.is_finite() && total > 0.0).then_some(total)
    }

    /// Whether this node discarded any rows via `Filter` or `Index Recheck`.
    #[must_use]
    pub fn has_filter_discards(&self) -> bool {
        self.filter_removed_rows().is_some()
    }

    /// Whether this node is a PostgreSQL `Nested Loop` join operation.
    #[must_use]
    pub fn is_nested_loop(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Nested Loop")
    }

    /// Whether this node performs an index or bitmap scan operation.
    #[must_use]
    pub fn is_index_scan(&self) -> bool {
        self.index.is_some()
            || matches!(
                self.node_type.to_ascii_lowercase().as_str(),
                "index scan" | "index only scan" | "bitmap index scan" | "bitmap heap scan"
            )
    }

    /// Whether this node coordinates or executes work with parallel workers.
    #[must_use]
    pub fn is_parallel_node(&self) -> bool {
        if self.node_type.eq_ignore_ascii_case("Gather")
            || self.node_type.eq_ignore_ascii_case("Gather Merge")
            || self
                .node_type
                .get(..9)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Parallel "))
        {
            return true;
        }
        self.facts.iter().any(|fact| match fact.label.as_str() {
            "Parallel Aware" => fact.value.trim().eq_ignore_ascii_case("true"),
            "Workers Planned" | "Workers Launched" => fact
                .value
                .trim()
                .parse::<u64>()
                .is_ok_and(|workers| workers > 0),
            _ => false,
        })
    }

    /// Whether this node is a PostgreSQL `Sort` or `Incremental Sort` operation.
    #[must_use]
    pub fn is_sort_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Sort")
            || self.node_type.eq_ignore_ascii_case("Incremental Sort")
    }

    /// Whether this node is a PostgreSQL hash operation (`Hash`, `Hash Join`, `HashAggregate`,
    /// `Aggregate` with `Strategy = Hashed`, or batching hash node).
    #[must_use]
    pub fn is_hash_node(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "hash" | "hash join" | "hashaggregate" | "parallel hash" | "parallel hash join"
        ) || self.facts.iter().any(|fact| {
            matches!(
                fact.label.as_str(),
                "Hash Batches" | "Original Hash Batches" | "HashAgg Batches"
            ) || (fact.label == "Strategy" && fact.value.trim().eq_ignore_ascii_case("Hashed"))
        })
    }

    /// Whether this node reports positive physical, local, or temp buffer reads.
    #[must_use]
    pub fn has_buffer_reads(&self) -> bool {
        self.facts.iter().any(|fact| {
            matches!(
                fact.label.as_str(),
                "Shared Read Blocks" | "Local Read Blocks" | "Temp Read Blocks"
            ) && fact
                .value
                .trim()
                .parse::<f64>()
                .is_ok_and(|blocks| blocks.is_finite() && blocks > 0.0)
        })
    }

    /// Whether this node scans a CTE, recursive worktable, subquery, or subplan.
    #[must_use]
    pub fn is_cte_node(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "cte scan" | "worktable scan" | "subquery scan"
        ) || self
            .facts
            .iter()
            .any(|fact| matches!(fact.label.as_str(), "CTE Name" | "Subplan Name"))
    }

    /// Whether this node is a PostgreSQL bitmap scan or bitmap combination node.
    #[must_use]
    pub fn is_bitmap_scan(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "bitmap heap scan" | "bitmap index scan" | "bitmapand" | "bitmapor"
        )
    }

    /// Whether this node performs aggregation, grouping, windowing, deduplication, or set ops.
    #[must_use]
    pub fn is_aggregate_node(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "aggregate"
                | "groupaggregate"
                | "hashaggregate"
                | "mixedaggregate"
                | "group"
                | "windowagg"
                | "unique"
                | "setop"
        )
    }

    /// Whether this node is a PostgreSQL `Merge Join` or reports a `Merge Cond`.
    #[must_use]
    pub fn is_merge_join(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Merge Join")
            || self.facts.iter().any(|fact| fact.label == "Merge Cond")
    }

    /// Whether this node materializes or memoizes intermediate child tuples.
    #[must_use]
    pub fn is_materialize_node(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "materialize" | "memoize"
        ) || self.facts.iter().any(|fact| {
            matches!(
                fact.label.as_str(),
                "Cache Key" | "Cache Mode" | "Cache Hits" | "Cache Misses" | "Cache Evictions"
            )
        })
    }

    /// Whether this node is a PostgreSQL `Append`, `Merge Append`, or `Recursive Union` node.
    #[must_use]
    pub fn is_append_node(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "append" | "merge append" | "recursive union"
        ) || self
            .facts
            .iter()
            .any(|fact| fact.label == "Subplans Removed")
    }

    /// Whether this node is a PostgreSQL `Limit` node.
    #[must_use]
    pub fn is_limit_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Limit")
    }

    /// Whether this node is a PostgreSQL `ModifyTable` or `LockRows` node (or reports `Operation`).
    #[must_use]
    pub fn is_modify_table(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "modifytable" | "lockrows"
        ) || self.facts.iter().any(|fact| fact.label == "Operation")
    }

    /// Whether this node is a PostgreSQL `Function Scan`, `Values Scan`, `Table Function Scan`,
    /// or `ProjectSet` node (or reports `Function Name` / `Function Call`).
    #[must_use]
    pub fn is_function_scan(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "function scan" | "values scan" | "table function scan" | "projectset"
        ) || self
            .facts
            .iter()
            .any(|fact| matches!(fact.label.as_str(), "Function Name" | "Function Call"))
    }

    /// Whether this node is a PostgreSQL `Tid Scan` or `Tid Range Scan` node (or reports `TID Cond`).
    #[must_use]
    pub fn is_tid_scan(&self) -> bool {
        matches!(
            self.node_type.to_ascii_lowercase().as_str(),
            "tid scan" | "tid range scan"
        ) || self.facts.iter().any(|fact| fact.label == "TID Cond")
    }

    /// Whether this node is a PostgreSQL `WindowAgg` node (or reports `Run Condition`).
    #[must_use]
    pub fn is_window_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("WindowAgg")
            || self.facts.iter().any(|fact| fact.label == "Run Condition")
    }

    /// Whether PostgreSQL executed this node across multiple iterations (`Actual Loops > 1`).
    #[must_use]
    pub fn has_multi_loop(&self) -> bool {
        self.actual_loops
            .is_some_and(|loops| loops.is_finite() && loops > 1.0)
    }

    /// Whether this node is a PostgreSQL `Subquery Scan` node.
    #[must_use]
    pub fn is_subquery_scan(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Subquery Scan")
    }

    /// Whether this node is a PostgreSQL `SetOp` node.
    #[must_use]
    pub fn is_setop_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("SetOp")
    }

    /// Whether this node is a PostgreSQL `LockRows` node.
    #[must_use]
    pub fn is_lock_rows_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("LockRows")
    }

    /// Whether this node is a PostgreSQL `Values Scan` node.
    #[must_use]
    pub fn is_values_scan(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Values Scan")
    }

    /// Whether this node is a PostgreSQL `Unique` node.
    #[must_use]
    pub fn is_unique_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Unique")
    }

    /// Whether this node is a PostgreSQL `Result` node.
    #[must_use]
    pub fn is_result_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Result")
    }

    /// Whether this node is a PostgreSQL `ProjectSet` node.
    #[must_use]
    pub fn is_project_set_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("ProjectSet")
    }

    /// Whether this node is a PostgreSQL `Recursive Union` node.
    #[must_use]
    pub fn is_recursive_union_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Recursive Union")
    }

    /// Whether this node is a PostgreSQL `WorkTable Scan` node.
    #[must_use]
    pub fn is_worktable_scan_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("WorkTable Scan")
    }

    /// Whether this node is a PostgreSQL `Sample Scan` node.
    #[must_use]
    pub fn is_sample_scan_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Sample Scan")
    }

    /// Whether this node is a PostgreSQL `Table Function Scan` node.
    #[must_use]
    pub fn is_table_function_scan(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Table Function Scan")
    }

    /// Whether this node is a PostgreSQL `Group` node.
    #[must_use]
    pub fn is_group_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Group")
    }

    /// Whether this node is a PostgreSQL `Memoize` node.
    #[must_use]
    pub fn is_memoize_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Memoize")
    }

    /// Whether this node is a PostgreSQL `Incremental Sort` node.
    #[must_use]
    pub fn is_incremental_sort_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Incremental Sort")
    }

    /// Whether this node executes as a correlated `SubPlan` or uncorrelated `InitPlan`
    /// (excluding `CTE` subplan definitions).
    #[must_use]
    pub fn is_subplan_node(&self) -> bool {
        self.facts.iter().any(|fact| {
            if fact.label != "Subplan Name" {
                return false;
            }
            let lower = fact.value.trim().to_ascii_lowercase();
            lower.starts_with("subplan") || lower.starts_with("initplan")
        })
    }

    /// Whether this node is a PostgreSQL `Index Only Scan` operation.
    #[must_use]
    pub fn is_index_only_scan(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Index Only Scan")
    }

    /// Whether this node is a PostgreSQL `Gather` or `Gather Merge` coordinator.
    #[must_use]
    pub fn is_gather_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Gather")
            || self.node_type.eq_ignore_ascii_case("Gather Merge")
    }

    /// Whether this node is a PostgreSQL `Merge Append` operation.
    #[must_use]
    pub fn is_merge_append_node(&self) -> bool {
        self.node_type.eq_ignore_ascii_case("Merge Append")
    }

    fn join_type(&self) -> Option<&str> {
        self.facts
            .iter()
            .find(|fact| fact.label.eq_ignore_ascii_case("Join Type"))
            .map(|fact| fact.value.as_str())
    }

    /// Whether this node represents an Anti Join (`Anti` or `Right Anti`).
    #[must_use]
    pub fn is_anti_join(&self) -> bool {
        self.join_type().is_some_and(|kind| {
            kind.eq_ignore_ascii_case("Anti") || kind.eq_ignore_ascii_case("Right Anti")
        })
    }

    /// Whether this node represents a Semi Join (`Semi` or `Right Semi`).
    #[must_use]
    pub fn is_semi_join(&self) -> bool {
        self.join_type().is_some_and(|kind| {
            kind.eq_ignore_ascii_case("Semi") || kind.eq_ignore_ascii_case("Right Semi")
        })
    }

    /// Whether this node represents an Outer Join (`Left`, `Right`, or `Full`).
    #[must_use]
    pub fn is_outer_join(&self) -> bool {
        self.join_type().is_some_and(|kind| {
            kind.eq_ignore_ascii_case("Left")
                || kind.eq_ignore_ascii_case("Right")
                || kind.eq_ignore_ascii_case("Full")
        })
    }

    /// The actual-to-estimated row ratio when the comparison is meaningful.
    #[must_use]
    pub fn estimate_ratio(&self) -> Option<f64> {
        let actual = self.actual_rows?;
        let estimated = self.plan_rows?;
        if !actual.is_finite() || !estimated.is_finite() || estimated <= 0.0 {
            return None;
        }
        Some(actual / estimated)
    }

    /// Whether the observed row count differs by at least one order of
    /// magnitude from the estimate.
    #[must_use]
    pub fn estimate_mismatch(&self) -> bool {
        self.estimate_ratio()
            .is_some_and(|ratio| ratio >= 10.0 || ratio <= 0.1)
    }

    /// Observed inclusive time across all executions of this node, in milliseconds.
    fn inclusive_time_ms(&self) -> Option<f64> {
        let time = self.actual_total_time?;
        let loops = self.actual_loops?;
        if time.is_finite() && loops.is_finite() && time >= 0.0 && loops > 0.0 {
            let total = time * loops;
            total.is_finite().then_some(total)
        } else {
            None
        }
    }

    /// Estimated inclusive total cost in planner cost units.
    fn inclusive_cost(&self) -> Option<f64> {
        self.total_cost
            .filter(|cost| cost.is_finite() && *cost >= 0.0)
    }

    /// Observed self time in milliseconds: inclusive time minus direct children's inclusive time,
    /// clamped to at least zero.
    #[must_use]
    pub fn exclusive_time_ms(&self) -> Option<f64> {
        let inclusive = self.inclusive_time_ms()?;
        let children: f64 = self
            .children
            .iter()
            .filter_map(Self::inclusive_time_ms)
            .sum();
        let self_time = (inclusive - children).max(0.0);
        self_time.is_finite().then_some(self_time)
    }

    /// Estimated self cost in planner cost units: total cost minus direct children's total cost,
    /// clamped to at least zero.
    #[must_use]
    pub fn exclusive_cost(&self) -> Option<f64> {
        let inclusive = self.inclusive_cost()?;
        let children: f64 = self.children.iter().filter_map(Self::inclusive_cost).sum();
        let self_cost = (inclusive - children).max(0.0);
        self_cost.is_finite().then_some(self_cost)
    }

    /// This node's proportional share (`0.0..=1.0`) of `root`'s inclusive metric,
    /// using self time when `analyzed` is true and self cost otherwise.
    #[must_use]
    pub fn share_of_root(&self, root: &Self, analyzed: bool) -> Option<f64> {
        let self_score = self.attention_score(analyzed)?;
        let root_total = if analyzed {
            root.inclusive_time_ms()
        } else {
            root.inclusive_cost()
        }?;
        if !root_total.is_finite() || root_total <= 0.0 {
            return None;
        }
        let share = (self_score / root_total).clamp(0.0, 1.0);
        share.is_finite().then_some(share)
    }

    /// The score used for the document's attention marker.
    #[must_use]
    pub fn attention_score(&self, analyzed: bool) -> Option<f64> {
        if analyzed {
            self.exclusive_time_ms()
        } else {
            self.exclusive_cost()
        }
    }

    /// Finds the path to the highest-scoring node, preserving first-seen order
    /// when scores tie.
    #[must_use]
    pub fn attention_path(&self, analyzed: bool) -> Option<Vec<usize>> {
        fn visit(
            node: &PlanNode,
            analyzed: bool,
            path: &mut Vec<usize>,
            best: &mut Option<(f64, Vec<usize>)>,
        ) {
            if let Some(score) = node.attention_score(analyzed)
                && best
                    .as_ref()
                    .is_none_or(|(best_score, _)| score > *best_score)
            {
                *best = Some((score, path.clone()));
            }
            for (index, child) in node.children.iter().enumerate() {
                path.push(index);
                visit(child, analyzed, path, best);
                path.pop();
            }
        }

        let mut best = None;
        visit(self, analyzed, &mut Vec::new(), &mut best);
        best.map(|(_, path)| path)
    }

    /// Finds a node by its child-index path.
    #[must_use]
    pub fn at_path(&self, path: &[usize]) -> Option<&Self> {
        let mut node = self;
        for index in path {
            node = node.children.get(*index)?;
        }
        Some(node)
    }
}

/// A supplementary field retained for a plan node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFact {
    /// PostgreSQL's field label.
    pub label: String,
    /// JSON value rendered compactly for the UI to sanitise and truncate.
    pub value: String,
}

#[derive(Default)]
struct ParseBudget {
    nodes: usize,
}

fn parse_node(
    value: &Value,
    depth: usize,
    budget: &mut ParseBudget,
) -> Result<(PlanNode, bool), PlanParseError> {
    let Some(object) = value.as_object() else {
        return Err(PlanParseError::InvalidNode);
    };
    let Some(node_type) = object.get("Node Type").and_then(Value::as_str) else {
        return Err(PlanParseError::InvalidNode);
    };
    if node_type.trim().is_empty() {
        return Err(PlanParseError::InvalidNode);
    }
    if budget.nodes >= MAX_PLAN_NODES {
        return Err(PlanParseError::InvalidNode);
    }
    budget.nodes += 1;

    let mut truncated = false;
    let mut children = Vec::new();
    if let Some(plans) = object.get("Plans") {
        let Some(plans) = plans.as_array() else {
            return Err(PlanParseError::InvalidNode);
        };
        if depth + 1 >= MAX_PLAN_DEPTH {
            truncated = !plans.is_empty();
        } else {
            for child in plans {
                if budget.nodes >= MAX_PLAN_NODES {
                    truncated = true;
                    break;
                }
                let (child, child_truncated) = parse_node(child, depth + 1, budget)?;
                truncated |= child_truncated;
                children.push(child);
            }
            if children.len() < plans.len() {
                truncated = true;
            }
        }
    }

    Ok((
        PlanNode {
            node_type: node_type.to_owned(),
            relation: string_field(object, "Relation Name"),
            index: string_field(object, "Index Name"),
            startup_cost: finite_number(object.get("Startup Cost")),
            total_cost: finite_number(object.get("Total Cost")),
            plan_rows: finite_number(object.get("Plan Rows")),
            plan_width: finite_number(object.get("Plan Width")),
            actual_startup_time: finite_number(object.get("Actual Startup Time")),
            actual_total_time: finite_number(object.get("Actual Total Time")),
            actual_rows: finite_number(object.get("Actual Rows")),
            actual_loops: finite_number(object.get("Actual Loops")),
            facts: facts(object),
            children,
        },
        truncated,
    ))
}

fn string_field(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn finite_number(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
}

fn json_nesting_within_bound(json: &str) -> bool {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for ch in json.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quoted = false;
            }
            continue;
        }
        match ch {
            '"' => quoted = true,
            '{' | '[' => {
                depth += 1;
                if depth > MAX_JSON_NESTING {
                    return false;
                }
            }
            '}' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    !quoted
}

/// Label of the one derived fact: the sum of the per-worker lossy block counts.
const WORKER_LOSSY_FACT: &str = "Lossy Heap Blocks (workers)";

fn worker_lossy_fact(object: &Map<String, Value>) -> Option<PlanFact> {
    let total: f64 = object
        .get("Workers")?
        .as_array()?
        .iter()
        .filter_map(|worker| worker.get("Lossy Heap Blocks")?.as_f64())
        .filter(|blocks| blocks.is_finite() && *blocks > 0.0)
        .sum();
    (total.is_finite() && total > 0.0).then(|| PlanFact {
        label: WORKER_LOSSY_FACT.to_owned(),
        value: total.to_string(),
    })
}

fn facts(object: &Map<String, Value>) -> Vec<PlanFact> {
    DISPLAY_FACTS
        .iter()
        .filter_map(|label| {
            let value = object.get(*label)?;
            let value = match value {
                Value::String(text) => text.clone(),
                Value::Null => return None,
                other => other.to_string(),
            };
            Some(PlanFact {
                label: (*label).to_owned(),
                value,
            })
        })
        .chain(worker_lossy_fact(object))
        .collect()
}

#[cfg(test)]
mod tests;
