//! Local state for the plan view.
//!
//! A plan is fetched once and then explored locally. Selection and collapsed
//! branches are view state, so movement and expansion never produce an effect
//! and cannot re-run the statement.

use crate::query::plan::{PlanDocument, PlanNode};
use crate::query::result::JobId;
use std::collections::BTreeSet;

/// The visible plan surface and its local navigation state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanView {
    /// Whether a request is loading, ready, failed, or absent.
    pub status: PlanStatus,
    /// Child-index path of the selected node.
    pub selected_path: Vec<usize>,
    /// Child-index paths whose descendants are hidden.
    pub collapsed: BTreeSet<Vec<usize>>,
}

impl PlanView {
    /// Starts a new plain or analyzed plan request.
    #[must_use]
    pub fn loading(job: JobId, analyzed: bool) -> Self {
        Self {
            status: PlanStatus::Loading { job, analyzed },
            selected_path: Vec::new(),
            collapsed: BTreeSet::new(),
        }
    }

    /// Whether any plan surface is currently taking the Results pane.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        !matches!(self.status, PlanStatus::Hidden)
    }

    /// Whether a plan request is in flight.
    #[must_use]
    pub const fn is_loading(&self) -> bool {
        matches!(self.status, PlanStatus::Loading { .. })
    }

    /// The active plan job, if any.
    #[must_use]
    pub const fn job(&self) -> Option<JobId> {
        match self.status {
            PlanStatus::Loading { job, .. } => Some(job),
            PlanStatus::Hidden | PlanStatus::Ready(_) | PlanStatus::Failed { .. } => None,
        }
    }

    /// Whether the current request measured execution.
    #[must_use]
    pub const fn analyzed(&self) -> bool {
        match self.status {
            PlanStatus::Loading { analyzed, .. } | PlanStatus::Failed { analyzed, .. } => analyzed,
            PlanStatus::Ready(ref document) => document.analyzed,
            PlanStatus::Hidden => false,
        }
    }

    /// Stores a successful document and resets local selection state.
    pub fn ready(&mut self, document: PlanDocument) {
        self.status = PlanStatus::Ready(Box::new(document));
        self.selected_path.clear();
        self.collapsed.clear();
    }

    /// Stores a failure without turning it into a generic ordinary query error.
    pub fn failed(
        &mut self,
        analyzed: bool,
        headline: impl Into<String>,
        next_action: impl Into<String>,
    ) {
        self.status = PlanStatus::Failed {
            analyzed,
            headline: headline.into(),
            next_action: next_action.into(),
        };
        self.selected_path.clear();
        self.collapsed.clear();
    }

    /// Dismisses the plan and its local view state.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Returns the ready document, if one is on screen.
    #[must_use]
    pub fn document(&self) -> Option<&PlanDocument> {
        match &self.status {
            PlanStatus::Ready(document) => Some(document),
            PlanStatus::Hidden | PlanStatus::Loading { .. } | PlanStatus::Failed { .. } => None,
        }
    }

    /// Returns the selected node when a plan is ready.
    #[must_use]
    pub fn selected_node(&self) -> Option<&PlanNode> {
        self.document()?.root.at_path(&self.selected_path)
    }

    /// Returns every visible node path in depth-first order.
    #[must_use]
    pub fn visible_paths(&self) -> Vec<Vec<usize>> {
        let Some(document) = self.document() else {
            return Vec::new();
        };
        let mut paths = Vec::new();
        collect_visible_paths(&document.root, &mut Vec::new(), &self.collapsed, &mut paths);
        paths
    }

    /// Moves the selection through visible nodes only.
    pub fn move_selection(&mut self, delta: isize) {
        let paths = self.visible_paths();
        if paths.is_empty() {
            self.selected_path.clear();
            return;
        }
        let current = paths
            .iter()
            .position(|path| path == &self.selected_path)
            .unwrap_or(0);
        let last = isize::try_from(paths.len().saturating_sub(1)).unwrap_or(0);
        let next = (isize::try_from(current).unwrap_or(0) + delta).clamp(0, last);
        self.selected_path = paths[usize::try_from(next).unwrap_or(0)].clone();
    }

    /// Expands or collapses the selected node locally.
    pub fn toggle_selected(&mut self) {
        let Some(node) = self.selected_node() else {
            return;
        };
        if node.children.is_empty() {
            return;
        }
        if !self.collapsed.insert(self.selected_path.clone()) {
            self.collapsed.remove(&self.selected_path);
        }
        self.ensure_selection_visible();
    }

    /// Ensures selection remains visible after a branch is collapsed.
    pub fn ensure_selection_visible(&mut self) {
        let paths = self.visible_paths();
        if paths.is_empty() {
            self.selected_path.clear();
        } else if !paths.iter().any(|path| path == &self.selected_path) {
            self.selected_path = paths[0].clone();
        }
    }

    fn expand_ancestors(&mut self, path: &[usize]) {
        for len in 0..path.len() {
            self.collapsed.remove(&path[..len]);
        }
    }

    /// Jumps directly to the document's attention hotspot node, expanding collapsed ancestors.
    pub fn jump_to_hotspot(&mut self) -> Option<&PlanNode> {
        let path = self.document()?.attention_path.clone();
        self.expand_ancestors(&path);
        self.selected_path = path;
        self.selected_node()
    }

    fn jump_to_next_in(&mut self, targets: Vec<Vec<usize>>) -> Option<(usize, usize)> {
        let document = self.document()?;
        if targets.is_empty() {
            return None;
        }
        let mut preorder = Vec::new();
        collect_all_paths(&document.root, &mut Vec::new(), &mut preorder);
        let current_pos = preorder
            .iter()
            .position(|path| path == &self.selected_path)
            .unwrap_or(0);
        let next_idx = targets
            .iter()
            .position(|candidate| {
                preorder
                    .iter()
                    .position(|path| path == candidate)
                    .is_some_and(|pos| pos > current_pos)
            })
            .unwrap_or(0);
        let target = targets[next_idx].clone();
        self.expand_ancestors(&target);
        self.selected_path = target;
        Some((next_idx + 1, targets.len()))
    }

    /// Cycles depth-first (with wrap-around) to the next node whose row estimate diverges by `>= 10x`.
    ///
    /// Returns the 1-based `(index, total)` mismatch position, or `None` when none exist.
    pub fn jump_to_next_mismatch(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.estimate_mismatch_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Seq Scan` node.
    pub fn jump_to_next_seq_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.seq_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next disk-spilling node.
    pub fn jump_to_next_disk_spill(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.disk_spill_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next filter-discarding node.
    pub fn jump_to_next_filter_discard(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.filter_discard_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Nested Loop` node.
    pub fn jump_to_next_nested_loop(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.nested_loop_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next index scan node.
    pub fn jump_to_next_index_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.index_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next parallel execution node.
    pub fn jump_to_next_parallel(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.parallel_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Sort` or `Incremental Sort` node.
    pub fn jump_to_next_sort(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.sort_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next hash operation node.
    pub fn jump_to_next_hash(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.hash_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next node reporting buffer reads.
    pub fn jump_to_next_buffer_read(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.buffer_read_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next CTE, worktable, or subquery scan node.
    pub fn jump_to_next_cte(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.cte_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next bitmap scan node.
    pub fn jump_to_next_bitmap_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.bitmap_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next aggregate, group, window, or set-op node.
    pub fn jump_to_next_aggregate(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.aggregate_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Merge Join` node.
    pub fn jump_to_next_merge_join(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.merge_join_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Materialize` or `Memoize` node.
    pub fn jump_to_next_materialize(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.materialize_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Append`, `Merge Append`, or `Recursive Union` node.
    pub fn jump_to_next_append(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.append_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Limit` node.
    pub fn jump_to_next_limit(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.limit_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `ModifyTable` or `LockRows` node.
    pub fn jump_to_next_modify_table(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.modify_table_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Function Scan`, `Values Scan`,
    /// `Table Function Scan`, or `ProjectSet` node.
    pub fn jump_to_next_function_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.function_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Tid Scan` or `Tid Range Scan` node.
    pub fn jump_to_next_tid_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.tid_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `WindowAgg` node.
    pub fn jump_to_next_window(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.window_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next multi-loop node (`Actual Loops > 1`).
    pub fn jump_to_next_multi_loop(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.multi_loop_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Subquery Scan` node.
    pub fn jump_to_next_subquery_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.subquery_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `SetOp` node.
    pub fn jump_to_next_setop(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.setop_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `LockRows` node.
    pub fn jump_to_next_lock_rows(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.lock_rows_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Values Scan` node.
    pub fn jump_to_next_values_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.values_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Unique` node.
    pub fn jump_to_next_unique(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.unique_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Result` node.
    pub fn jump_to_next_result(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.result_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `ProjectSet` node.
    pub fn jump_to_next_project_set(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.project_set_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Recursive Union` node.
    pub fn jump_to_next_recursive_union(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.recursive_union_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `WorkTable Scan` node.
    pub fn jump_to_next_worktable_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.worktable_scan_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Sample Scan` node.
    pub fn jump_to_next_sample_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.sample_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Table Function Scan` node.
    pub fn jump_to_next_table_function(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.table_function_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Group` node.
    pub fn jump_to_next_group(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.group_node_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Memoize` node.
    pub fn jump_to_next_memoize(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.memoize_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Incremental Sort` node.
    pub fn jump_to_next_incremental_sort(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.incremental_sort_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `SubPlan` / `InitPlan` node.
    pub fn jump_to_next_subplan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.subplan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Index Only Scan` node.
    pub fn jump_to_next_index_only_scan(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.index_only_scan_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Gather` or `Gather Merge` node.
    pub fn jump_to_next_gather(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.gather_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next `Merge Append` node.
    pub fn jump_to_next_merge_append(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.merge_append_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next Anti Join node.
    pub fn jump_to_next_anti_join(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.anti_join_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next Semi Join node.
    pub fn jump_to_next_semi_join(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.semi_join_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next Outer Join node.
    pub fn jump_to_next_outer_join(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.outer_join_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next node with heap fetches.
    pub fn jump_to_next_heap_fetches(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.heap_fetch_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next node with lossy heap blocks.
    pub fn jump_to_next_lossy_bitmap(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.lossy_bitmap_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next node with a worker shortfall.
    pub fn jump_to_next_worker_shortfall(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.worker_shortfall_paths();
        self.jump_to_next_in(targets)
    }

    /// Cycles depth-first (with wrap-around) to the next never-executed node.
    pub fn jump_to_next_never_executed(&mut self) -> Option<(usize, usize)> {
        let targets = self.document()?.never_executed_paths();
        self.jump_to_next_in(targets)
    }

    /// Returns the 0-based preorder index of the selected node within the active plan, if valid.
    #[must_use]
    pub fn selected_preorder_index(&self) -> Option<usize> {
        let document = self.document()?;
        let mut preorder = Vec::new();
        collect_all_paths(&document.root, &mut Vec::new(), &mut preorder);
        preorder.iter().position(|path| path == &self.selected_path)
    }

    /// Expands every collapsed branch in the active plan, returning how many were expanded.
    pub fn expand_all(&mut self) -> usize {
        let expanded = self.collapsed.len();
        self.collapsed.clear();
        expanded
    }

    /// Collapses nested parent branches (`depth >= 1`, or root if only root has children).
    pub fn collapse_all(&mut self) -> usize {
        let Some(document) = self.document() else {
            return 0;
        };
        let mut nested = Vec::new();
        collect_parent_paths(&document.root, &mut Vec::new(), 1, &mut nested);
        if nested.is_empty() && !document.root.children.is_empty() {
            nested.push(Vec::new());
        }
        let mut collapsed_now = 0usize;
        for path in nested {
            if self.collapsed.insert(path) {
                collapsed_now += 1;
            }
        }
        self.ensure_selection_visible();
        collapsed_now
    }
}

fn collect_all_paths(node: &PlanNode, path: &mut Vec<usize>, output: &mut Vec<Vec<usize>>) {
    output.push(path.clone());
    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        collect_all_paths(child, path, output);
        path.pop();
    }
}

fn collect_parent_paths(
    node: &PlanNode,
    path: &mut Vec<usize>,
    min_depth: usize,
    output: &mut Vec<Vec<usize>>,
) {
    if path.len() >= min_depth && !node.children.is_empty() {
        output.push(path.clone());
    }
    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        collect_parent_paths(child, path, min_depth, output);
        path.pop();
    }
}

/// The lifecycle of one plan request.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum PlanStatus {
    /// No plan is taking the Results pane.
    #[default]
    Hidden,
    /// A plan-specific effect is in flight.
    Loading {
        /// Job identity used to reject stale completion.
        job: JobId,
        /// Whether the request is EXPLAIN ANALYZE.
        analyzed: bool,
    },
    /// A valid bounded plan is ready for local navigation.
    Ready(Box<PlanDocument>),
    /// The request did not produce a successful plan.
    Failed {
        /// Whether the failed request would have analyzed the statement.
        analyzed: bool,
        /// Safe headline for the plan pane.
        headline: String,
        /// Safe recovery action for the plan pane.
        next_action: String,
    },
}

fn collect_visible_paths(
    node: &PlanNode,
    path: &mut Vec<usize>,
    collapsed: &BTreeSet<Vec<usize>>,
    output: &mut Vec<Vec<usize>>,
) {
    output.push(path.clone());
    if collapsed.contains(path) {
        return;
    }
    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        collect_visible_paths(child, path, collapsed, output);
        path.pop();
    }
}

#[cfg(test)]
mod tests;
