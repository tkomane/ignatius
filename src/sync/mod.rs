//! Pure domain models and topological dependency ordering for cross-database data sync pipelines.

use crate::query::identifiers::quote_identifier;
use crate::query::value::ReportText;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};

pub mod preflight;

/// A unique identifier for a database relation (schema + table).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TableKey {
    /// Schema name.
    pub schema: String,
    /// Table or relation name.
    pub table: String,
}

impl TableKey {
    /// Creates a new table identifier.
    #[must_use]
    pub fn new(schema: impl Into<String>, table: impl Into<String>) -> Self {
        Self {
            schema: schema.into(),
            table: table.into(),
        }
    }

    /// Formats as schema-qualified identifier: `"schema"."table"`.
    #[must_use]
    pub fn qualified_sql(&self) -> String {
        format!(
            "{}.{}",
            quote_identifier(&self.schema),
            quote_identifier(&self.table)
        )
    }

    /// Formats as human-readable string: `schema.table`.
    #[must_use]
    pub fn display(&self) -> String {
        format!("{}.{}", self.schema, self.table)
    }
}

/// A directed foreign key relationship between tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKeyEdge {
    /// Child table containing the foreign key column(s).
    pub from: TableKey,
    /// Parent table referenced by the foreign key.
    pub to: TableKey,
    /// Foreign key constraint name.
    pub constraint_name: String,
}

/// A node in the table dependency graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyNode {
    /// Table identifier.
    pub key: TableKey,
    /// Parent tables that this table directly references.
    pub parents: Vec<TableKey>,
}

/// Graph of tables and their foreign key dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DependencyGraph {
    /// All nodes in the graph.
    pub nodes: Vec<DependencyNode>,
}

/// Execution plan for synchronizing tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPlan {
    /// Order in which tables must be populated (parents first).
    pub insert_order: Vec<TableKey>,
    /// Order in which tables must be truncated (children first).
    pub truncate_order: Vec<TableKey>,
    /// Whether any cyclic foreign key dependencies were detected.
    pub has_cycles: bool,
    /// Tables involved in cyclic dependency loops, if any.
    pub cyclic_tables: Vec<TableKey>,
}

impl DependencyGraph {
    /// Creates a new dependency graph from a list of tables and foreign key edges.
    #[must_use]
    pub fn build(tables: &[TableKey], edges: &[ForeignKeyEdge]) -> Self {
        let mut parent_map: HashMap<TableKey, Vec<TableKey>> = HashMap::new();
        for t in tables {
            parent_map.entry(t.clone()).or_default();
        }
        for edge in edges {
            // Ignore self-referential foreign keys in DAG topological ordering
            // An edge never adds a table: only the listed ones are copied.
            if edge.from != edge.to
                && let Some(parents) = parent_map.get_mut(&edge.from)
            {
                parents.push(edge.to.clone());
            }
        }

        let mut nodes = Vec::with_capacity(tables.len());
        for (key, mut parents) in parent_map {
            parents.sort_by(|a, b| (&a.schema, &a.table).cmp(&(&b.schema, &b.table)));
            parents.dedup();
            nodes.push(DependencyNode { key, parents });
        }
        nodes.sort_by(|a, b| (&a.key.schema, &a.key.table).cmp(&(&b.key.schema, &b.key.table)));

        Self { nodes }
    }

    /// Keeps only these tables. A foreign key to any other table is kept as a
    /// parent, which has no place in the plan.
    #[must_use]
    pub fn restricted_to(mut self, tables: &[TableKey]) -> Self {
        self.nodes.retain(|node| tables.contains(&node.key));
        self
    }

    /// Computes topological dependency order for insertion and truncation.
    ///
    /// Tables in a cycle have no such order among themselves. Every other table
    /// still comes after its parents, also one that references a cycle.
    #[must_use]
    pub fn compute_sync_plan(&self) -> SyncPlan {
        let mut nodes: Vec<&DependencyNode> = self.nodes.iter().collect();
        nodes.sort_by_key(|node| (&node.key.schema, &node.key.table));
        let positions: HashMap<&TableKey, usize> = nodes
            .iter()
            .enumerate()
            .map(|(position, node)| (&node.key, position))
            .collect();

        // Only parents inside this synchronization set count.
        let mut parents: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for (child, node) in nodes.iter().enumerate() {
            for parent in node.parents.iter().filter_map(|key| positions.get(key)) {
                if *parent != child {
                    parents[child].push(*parent);
                    children[*parent].push(child);
                }
            }
        }

        // Kahn's algorithm, starting with the tables that reference no other.
        let mut missing: Vec<usize> = parents.iter().map(Vec::len).collect();
        let mut queue: VecDeque<usize> = (0..nodes.len()).filter(|n| missing[*n] == 0).collect();
        let mut placed = vec![false; nodes.len()];
        let mut order = Vec::with_capacity(nodes.len());
        let mut cyclic = BTreeSet::new();
        loop {
            while let Some(current) = queue.pop_front() {
                placed[current] = true;
                order.push(current);
                for child in &children[current] {
                    missing[*child] = missing[*child].saturating_sub(1);
                    if missing[*child] == 0 && !placed[*child] {
                        queue.push_back(*child);
                    }
                }
            }
            // Each table left waits for another, so there is a cycle. Its first
            // table goes next, and the ones below it still wait for their parents.
            let Some(waiting) = placed.iter().position(|placed| !placed) else {
                break;
            };
            let cycle = topmost_cycle(waiting, &parents, &children, &placed);
            queue.extend(cycle.first());
            cyclic.extend(cycle);
        }

        let keys = |positions: &mut dyn Iterator<Item = usize>| -> Vec<TableKey> {
            positions.map(|n| nodes[n].key.clone()).collect()
        };
        let has_cycles = !cyclic.is_empty();
        let cyclic_tables = keys(&mut cyclic.into_iter());
        let insert_order = keys(&mut order.into_iter());

        let mut truncate_order = insert_order.clone();
        truncate_order.reverse();

        SyncPlan {
            insert_order,
            truncate_order,
            has_cycles,
            cyclic_tables,
        }
    }
}

/// The tables of a cycle that references no other table which is not placed yet.
/// It is reached from `start` by going up, where every table has such a parent.
fn topmost_cycle(
    mut start: usize,
    parents: &[Vec<usize>],
    children: &[Vec<usize>],
    placed: &[bool],
) -> BTreeSet<usize> {
    let reach = |start: usize, next: &[Vec<usize>]| {
        let mut seen = BTreeSet::new();
        let mut open = vec![start];
        while let Some(current) = open.pop() {
            open.extend(
                next[current]
                    .iter()
                    .filter(|table| !placed[**table])
                    .filter(|table| seen.insert(**table)),
            );
        }
        seen
    };
    loop {
        let above = reach(start, parents);
        let below = reach(start, children);
        // A table above that is not also below lies outside this cycle.
        match above.difference(&below).next() {
            Some(higher) => start = *higher,
            None => return above,
        }
    }
}

/// Operational status of an individual table synchronization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncTableStatus {
    /// Scheduled for transfer.
    Pending,
    /// Currently streaming rows across databases.
    Streaming,
    /// Completed successfully.
    Completed,
    /// Failed with an error.
    Failed,
    /// Checked and counted in a dry run. Nothing was written.
    DryRun,
}

impl SyncTableStatus {
    /// Human-readable status label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Streaming => "STREAMING",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::DryRun => "DRY RUN",
        }
    }
}

/// Which tables a sync covers, and what it may do to the destination.
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncOptions<'a> {
    /// Only tables of this schema.
    pub schema: Option<&'a str>,
    /// Only these tables, each `name` or `schema.name`. Empty means every table.
    pub tables: &'a [String],
    /// Truncate the selected destination tables before copying.
    pub truncate: bool,
    /// Let the truncation reach foreign-key dependents outside the selection.
    pub cascade: bool,
    /// Copy although triggers on the destination will run.
    pub allow_triggers: bool,
    /// Count the source rows and write nothing.
    pub dry_run: bool,
}

/// Live progress telemetry for a single table copy pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncTableProgress {
    /// Table identifier.
    pub key: TableKey,
    /// Current transfer state.
    pub status: SyncTableStatus,
    /// Number of rows transferred.
    pub rows_copied: u64,
    /// Total bytes transferred.
    pub bytes_transferred: u64,
    /// Elapsed duration in milliseconds.
    pub duration_ms: u64,
    /// Diagnostic message or error explanation, if any.
    pub message: Option<String>,
}

/// Comprehensive report of cross-database synchronization.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncReport {
    /// Source database endpoint description.
    pub source_endpoint: String,
    /// Target database endpoint description.
    pub target_endpoint: String,
    /// Total rows copied across all tables.
    pub total_rows: u64,
    /// Total bytes transferred.
    pub total_bytes: u64,
    /// Total elapsed time in milliseconds.
    pub total_duration_ms: u64,
    /// Whether the selected source tables have a foreign-key dependency cycle.
    pub has_cycles: bool,
    /// Whether this was a dry run, so that nothing was written.
    #[serde(default)]
    pub dry_run: bool,
    /// Destination triggers that were allowed to run on the copied rows.
    #[serde(default)]
    pub triggers: Vec<String>,
    /// Destination sequences owned by the tables, which a sync never advances.
    #[serde(default)]
    pub sequences: Vec<String>,
    /// Per-table transfer records.
    pub table_progress: Vec<SyncTableProgress>,
}

impl SyncReport {
    /// Renders an aligned tabular report of synchronization telemetry.
    #[must_use]
    pub fn render_table(&self) -> String {
        let mut out = ReportText::default();
        let _ = writeln!(out, "=== Ignatius Cross-Database Sync Pipeline ===");
        let _ = writeln!(out, "Source: {}", self.source_endpoint);
        let _ = writeln!(out, "Target: {}", self.target_endpoint);
        let duration_sec = self.total_duration_ms as f64 / 1000.0;
        let tables = self.table_progress.len();
        if self.dry_run {
            let _ = writeln!(out, "Dry run: nothing was written.");
            let _ = writeln!(
                out,
                "Tables to copy: {tables} | Source rows: {} | Duration: {duration_sec:.2}s",
                self.total_rows
            );
        } else {
            let rate_rows = if duration_sec > 0.0 {
                self.total_rows as f64 / duration_sec
            } else {
                0.0
            };
            let _ = writeln!(
                out,
                "Total Tables: {tables} | Total Rows: {} | Bytes: {} | Duration: {duration_sec:.2}s ({rate_rows:.1} rows/s)",
                self.total_rows,
                format_bytes(self.total_bytes),
            );
        }
        if self.has_cycles {
            let _ = writeln!(
                out,
                "Notice: Cyclic foreign keys detected. A transfer uses the destination's configured constraints."
            );
        }
        let _ = writeln!(out);

        let _ = writeln!(
            out,
            "{:<16} {:<24} {:<12} {:>12} {:>14} {:>10}",
            "SCHEMA", "TABLE", "STATUS", "ROWS", "BYTES", "TIME(MS)"
        );
        let _ = writeln!(out, "{}", "-".repeat(92));

        for t in &self.table_progress {
            let _ = writeln!(
                out,
                "{:<16} {:<24} {:<12} {:>12} {:>14} {:>10}",
                truncate_str(&t.key.schema, 16),
                truncate_str(&t.key.table, 24),
                t.status.label(),
                t.rows_copied,
                format_bytes(t.bytes_transferred),
                t.duration_ms
            );
        }
        let _ = writeln!(out);
        if !self.triggers.is_empty() {
            let _ = writeln!(
                out,
                "Notice: destination triggers ran, so rows can differ from the source: {}",
                self.triggers.join(", ")
            );
        }
        if !self.sequences.is_empty() {
            let _ = writeln!(
                out,
                "Notice: sync does not advance sequences. Set these with setval() before new rows are inserted: {}",
                self.sequences.join(", ")
            );
        }

        out.into_string()
    }

    /// Renders structured JSON format.
    #[must_use]
    pub fn render_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Renders plain text format.
    #[must_use]
    pub fn render_plain(&self) -> String {
        self.render_table()
    }
}

/// The refusal to write into a destination that opens its sessions read-only.
pub(crate) fn read_only_destination(cause: &str) -> crate::diagnostics::Diagnostic {
    crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Usage,
        "refusing to synchronize into a read-only destination",
        "checking whether sync can write to the destination",
    )
    .likely_cause(cause)
    .next_action("use a connection that may write, or --dry-run to verify")
}

/// Truncates string with ellipsis if exceeding max length.
#[must_use]
pub fn truncate_str(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max_len.saturating_sub(3)).collect();
        format!("{truncated}...")
    }
}

/// Formats byte quantities into human-readable strings (B, KiB, MiB, GiB).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    const GIB: u64 = MIB * 1024;

    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.2} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.2} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests;
