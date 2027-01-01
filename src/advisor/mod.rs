//! Pure index advisor, bloat forensics, and hypothetical indexing domain model.
//!
//! This module implements the domain logic for Feature
//! `035-index-advisor-and-bloat-forensics` (`Milestone 7: Enterprise Observability & Query Performance Forensics`).
//! It contains zero terminal, filesystem, or network dependencies: [`AdvisorReport`]
//! is populated from catalog extractors in [`crate::postgres::metadata`], bounded and
//! rendered deterministically into an aligned tabular overview, structured JSON, or plain text.

use crate::query::identifiers::quote_identifier;
use crate::query::value::ReportText;
use crate::telemetry::missing::{self, MissingPart};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

/// One key column of an index, with everything that decides which searches and
/// sort orders it serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexKey {
    /// Column or expression, as PostgreSQL writes it.
    pub definition: String,
    /// Operator class, by OID.
    pub operator_class: u32,
    /// Collation, by OID. Zero when the type has none.
    pub collation: u32,
    /// `DESC` and `NULLS FIRST`, as the bits of `pg_index.indoption`.
    pub sort_options: i16,
    /// Parameters of the operator class.
    pub class_options: String,
}

/// What the advisor needs to know before it calls an index unnecessary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexFacts {
    /// Schema name.
    pub schema: String,
    /// Table name.
    pub table: String,
    /// Index name.
    pub index_name: String,
    /// Access method, such as `btree`.
    pub access_method: String,
    /// Key columns in order.
    pub keys: Vec<IndexKey>,
    /// `INCLUDE` columns.
    pub included: Vec<String>,
    /// The `WHERE` condition of a partial index.
    pub predicate: Option<String>,
    /// Storage parameters.
    pub storage_options: Vec<String>,
    /// Whether the database depends on it for more than speed: it is unique or
    /// primary, backs a constraint, is the replica identity, or belongs to the
    /// index of a partitioned table.
    pub enforces: bool,
    /// The foreign keys (`pg_constraint.oid`) of this table whose rows it finds.
    pub foreign_keys: Vec<u32>,
    /// Whether queries can use it. False while it is being built and after a
    /// concurrent build that failed.
    pub usable: bool,
    /// Size on disk in bytes.
    pub size_bytes: u64,
    /// Scans recorded in `pg_stat_user_indexes`.
    pub scans: u64,
}

impl IndexFacts {
    fn columns(&self) -> Vec<String> {
        self.keys
            .iter()
            .map(|key| key.definition.clone())
            .chain(self.included.iter().cloned())
            .collect()
    }

    /// Whether `other` answers every query that this index does, and why.
    fn covered_by(&self, other: &Self) -> Option<RedundantReason> {
        // A partial index holds other rows, and the access method decides which
        // operators work, so neither may differ.
        if !other.usable
            || self.access_method != other.access_method
            || self.predicate != other.predicate
        {
            return None;
        }
        let btree = self.access_method == "btree";
        if self.keys == other.keys && self.included == other.included {
            // Outside B-tree, storage parameters such as pages_per_range decide
            // what the index is good for.
            return (btree || self.storage_options == other.storage_options)
                .then_some(RedundantReason::ExactDuplicate);
        }
        let leads = btree && other.keys.starts_with(&self.keys);
        let carries_included = self.included.iter().all(|column| {
            other.included.contains(column)
                || other.keys.iter().any(|key| &key.definition == column)
        });
        (leads && carries_included).then_some(RedundantReason::PrefixCovered)
    }
}

/// Finds the indexes that could be dropped without losing a rule or a plan.
///
/// An index that enforces something is never in the result, whatever else covers
/// it. Of two equal indexes only one is. An index without scans is not in it when
/// a foreign key would be left without one.
#[must_use]
pub fn redundant_indexes(indexes: &[IndexFacts], min_size_bytes: u64) -> Vec<RedundantIndex> {
    let mut found = Vec::new();
    for current in indexes
        .iter()
        .filter(|index| index.usable && !index.enforces)
    {
        let same_table = indexes.iter().filter(|other| {
            other.schema == current.schema
                && other.table == current.table
                && other.index_name != current.index_name
        });
        let cover = same_table
            .filter_map(|other| Some((other, current.covered_by(other)?)))
            .find(|(other, _)| {
                // Two indexes that cover each other: keep the one that enforces
                // something, then the larger, then the first by name.
                other.covered_by(current).is_none()
                    || other.enforces
                    || (other.size_bytes, &current.index_name)
                        > (current.size_bytes, &other.index_name)
            });
        let (covering_index, reason) = match cover {
            Some((other, reason)) => (Some(other.index_name.clone()), reason),
            None if current.scans == 0 && current.size_bytes >= min_size_bytes => {
                (None, RedundantReason::Unused)
            }
            None => continue,
        };
        found.push(RedundantIndex {
            schema: current.schema.clone(),
            table: current.table.clone(),
            index_name: current.index_name.clone(),
            covering_index,
            reason,
            columns: current.columns(),
            size_bytes: current.size_bytes,
            scans: current.scans,
        });
    }
    // Without an index on its columns, a foreign key has each change of the parent
    // read the whole table. That it was not scanned yet only means that no parent
    // row was deleted or got another key.
    let stays = |index: &IndexFacts| {
        index.usable
            && !found
                .iter()
                .any(|gone| (&gone.schema, &gone.index_name) == (&index.schema, &index.index_name))
    };
    let supported: Vec<u32> = indexes
        .iter()
        .filter(|index| stays(index))
        .flat_map(|index| index.foreign_keys.iter().copied())
        .collect();
    let needed: Vec<(&String, &String)> = indexes
        .iter()
        .filter(|index| {
            index
                .foreign_keys
                .iter()
                .any(|key| !supported.contains(key))
        })
        .map(|index| (&index.schema, &index.index_name))
        .collect();
    found.retain(|index| {
        index.reason != RedundantReason::Unused
            || !needed.contains(&(&index.schema, &index.index_name))
    });
    // An index named as the cover of another is needed once that one is gone.
    let covers: Vec<_> = found
        .iter()
        .filter_map(|index| {
            let cover = index.covering_index.clone()?;
            Some((index.schema.clone(), index.table.clone(), cover))
        })
        .collect();
    found.retain(|index| {
        index.reason != RedundantReason::Unused
            || !covers.iter().any(|(schema, table, cover)| {
                (schema, table, cover) == (&index.schema, &index.table, &index.index_name)
            })
    });
    found
}

/// A column stored in a B-tree index, as `ANALYZE` measured it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StoredColumn {
    /// Average width in bytes of the values that are not NULL.
    pub average_width: i32,
    /// Fraction of NULL values.
    pub null_fraction: f64,
    /// `pg_type.typlen`: negative when the length varies.
    pub type_length: i16,
    /// Alignment in bytes.
    pub alignment: usize,
}

/// How many pages a freshly built B-tree with these rows needs, or `None` when
/// there is too little to go on.
///
/// Rounds up where it has to guess, so that an index is not called bloated for
/// being wide. Duplicate values are stored once, which makes real indexes
/// smaller than this, never larger.
#[must_use]
pub fn expected_btree_pages(
    rows: f64,
    columns: &[StoredColumn],
    fillfactor: u32,
    block_size: usize,
) -> Option<u64> {
    const ITEM_POINTER: usize = 4;
    const TUPLE_HEADER: usize = 8;
    const PAGE_OVERHEAD: usize = 24 + 16;
    const MAX_ALIGN: usize = 8;

    if rows < 0.0 || columns.is_empty() {
        return None;
    }
    let mut data = 0usize;
    let mut varies = false;
    for column in columns {
        let width = usize::try_from(column.average_width).ok()?;
        // A short value of varying length needs no alignment.
        let packed = column.type_length < 0 && width < 127;
        varies |= column.type_length < 0;
        if !packed {
            data = data.next_multiple_of(column.alignment.max(1));
        }
        data += width;
    }
    // Lengths that vary round up by half the alignment on average.
    let padded = if varies { data + MAX_ALIGN / 2 } else { data };
    let data = data.next_multiple_of(MAX_ALIGN).max(padded);
    let null_bitmap = if columns.iter().any(|column| column.null_fraction > 0.0) {
        MAX_ALIGN
    } else {
        0
    };
    let tuple = ITEM_POINTER + TUPLE_HEADER + null_bitmap + data;
    let usable = block_size.checked_sub(PAGE_OVERHEAD)? * fillfactor.clamp(10, 100) as usize / 100;
    let per_page = (usable / tuple).max(1) as f64;
    let mut pages = 1.0;
    let mut level = (rows / per_page).ceil().max(1.0);
    while level > 1.0 {
        pages += level;
        level = (level / per_page.max(2.0)).ceil();
    }
    Some((pages + 1.0) as u64)
}

/// What the scan counter does and does not show.
pub const UNUSED_NOTE: &str = "UNUSED: no scan on this server since its statistics began. A standby counts its own scans. \
     An index that a foreign key needs is not listed.";

/// Reason an index was flagged as redundant or sub-optimal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RedundantReason {
    /// Another index has the same keys, condition and access method.
    ExactDuplicate,
    /// A wider B-tree index begins with the same keys and has the same condition.
    PrefixCovered,
    /// Index has recorded zero scans on a table larger than the minimum threshold.
    Unused,
}

impl RedundantReason {
    /// Human-readable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::ExactDuplicate => "EXACT DUPLICATE",
            Self::PrefixCovered => "PREFIX COVERED",
            Self::Unused => "UNUSED",
        }
    }
}

/// A redundant or unused index discovered in the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedundantIndex {
    /// Schema name.
    pub schema: String,
    /// Table name.
    pub table: String,
    /// Redundant index name.
    pub index_name: String,
    /// Covering index name if prefix-covered or duplicate.
    pub covering_index: Option<String>,
    /// Categorized redundancy reason.
    pub reason: RedundantReason,
    /// Indexed columns.
    pub columns: Vec<String>,
    /// Index size in bytes on disk.
    pub size_bytes: u64,
    /// Total index scans recorded in `pg_stat_user_indexes`.
    pub scans: u64,
}

impl RedundantIndex {
    /// Generates safe, non-blocking cleanup SQL.
    #[must_use]
    pub fn suggested_drop_sql(&self) -> String {
        format!(
            "DROP INDEX CONCURRENTLY IF EXISTS {}.{};",
            quote_identifier(&self.schema),
            quote_identifier(&self.index_name)
        )
    }
}

/// Index page bloat estimation metric.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexBloatMetric {
    /// Schema name.
    pub schema: String,
    /// Table name.
    pub table: String,
    /// Index name.
    pub index_name: String,
    /// Total allocated disk size in bytes.
    pub total_bytes: u64,
    /// Estimated dead tuple / fragmented page wasted bytes.
    pub wasted_bytes: u64,
    /// Bloat percentage (0.0 to 100.0).
    pub bloat_pct: f64,
}

impl IndexBloatMetric {
    /// Generates non-blocking reindex SQL.
    #[must_use]
    pub fn suggested_reindex_sql(&self) -> String {
        format!(
            "REINDEX INDEX CONCURRENTLY {}.{};",
            quote_identifier(&self.schema),
            quote_identifier(&self.index_name)
        )
    }
}

/// A foreign key constraint that lacks a supporting index on child table columns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnindexedForeignKey {
    /// Foreign key constraint name.
    pub constraint_name: String,
    /// Schema name.
    pub schema: String,
    /// Child table containing the foreign key.
    pub child_table: String,
    /// Foreign key columns in the child table.
    pub columns: Vec<String>,
    /// Referenced parent table.
    pub parent_table: String,
}

impl UnindexedForeignKey {
    /// Generates a canonical index name for the foreign key.
    ///
    /// PostgreSQL cuts a name after 63 bytes. Two long names could then be the
    /// same, and `IF NOT EXISTS` would skip the second index, so a long name ends
    /// in a digest of the whole.
    #[must_use]
    pub fn suggested_index_name(&self) -> String {
        let name = format!("idx_{}_{}", self.child_table, self.columns.join("_"));
        if name.len() <= 63 {
            return name;
        }
        let digest = Sha256::digest(name.as_bytes());
        let mut end = 54;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        format!(
            "{}_{:02x}{:02x}{:02x}{:02x}",
            &name[..end],
            digest[0],
            digest[1],
            digest[2],
            digest[3]
        )
    }

    /// Generates non-blocking creation SQL.
    #[must_use]
    pub fn suggested_create_sql(&self) -> String {
        let cols = self
            .columns
            .iter()
            .map(|c| quote_identifier(c))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "CREATE INDEX CONCURRENTLY IF NOT EXISTS {} ON {}.{} ({});",
            quote_identifier(&self.suggested_index_name()),
            quote_identifier(&self.schema),
            quote_identifier(&self.child_table),
            cols
        )
    }
}

/// Result of evaluating a hypothetical index with HypoPG.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HypoIndexTestResult {
    /// Proposed `CREATE INDEX ...` statement.
    pub proposed_index_sql: String,
    /// Evaluated query statement.
    pub query_text: String,
    /// Whether HypoPG was available on the server.
    pub hypo_available: bool,
    /// Original query planner cost without the hypothetical index.
    pub original_cost: f64,
    /// Query planner cost with the hypothetical index active.
    pub hypo_cost: f64,
    /// Cost reduction percentage (0.0 to 100.0).
    pub cost_reduction_pct: f64,
    /// Whether the query plan node chose to use the hypothetical index.
    pub used_in_plan: bool,
    /// Explanatory guidance or installation advice.
    pub notice: Option<String>,
}

/// Complete index advisor report snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AdvisorReport {
    /// Discovered duplicate, prefix-covered, or unused indexes.
    pub redundant_indexes: Vec<RedundantIndex>,
    /// Indexes with estimated B-Tree page bloat.
    pub bloated_indexes: Vec<IndexBloatMetric>,
    /// Foreign keys lacking a supporting index on child columns.
    pub unindexed_foreign_keys: Vec<UnindexedForeignKey>,
    /// Hypothetical index test results.
    pub hypo_tests: Vec<HypoIndexTestResult>,
    /// Whether HypoPG extension is installed in the target database.
    pub hypopg_installed: bool,
    /// B-tree indexes whose bloat could not be estimated, because their table was
    /// never analyzed or its statistics are hidden from this role.
    #[serde(default)]
    pub bloat_not_estimated: u64,
    /// Parts that could not be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_available: Vec<MissingPart>,
}

impl AdvisorReport {
    /// Why the bloat figures are missing, or `None` when they were read.
    #[must_use]
    pub fn bloat_missing(&self) -> Option<&str> {
        missing::reason(&self.not_available, "bloated_indexes")
    }

    /// Why the foreign key check is missing, or `None` when it was read.
    #[must_use]
    pub fn foreign_keys_missing(&self) -> Option<&str> {
        missing::reason(&self.not_available, "unindexed_foreign_keys")
    }

    /// How many bloated indexes were found, or `unknown`.
    #[must_use]
    pub fn bloat_count_label(&self) -> String {
        self.bloat_missing().map_or_else(
            || self.bloated_indexes.len().to_string(),
            |_| "unknown".to_owned(),
        )
    }

    /// How many foreign keys have no index, or `unknown`.
    #[must_use]
    pub fn foreign_key_count_label(&self) -> String {
        self.foreign_keys_missing().map_or_else(
            || self.unindexed_foreign_keys.len().to_string(),
            |_| "unknown".to_owned(),
        )
    }

    /// The health score, or `unknown` when a part of it could not be read.
    #[must_use]
    pub fn health_label(&self) -> String {
        if self.not_available.is_empty() {
            format!("{}%", self.health_score())
        } else {
            "unknown".to_owned()
        }
    }

    /// What to say about indexes without a bloat estimate, if there are any.
    #[must_use]
    pub fn bloat_not_estimated_note(&self) -> Option<String> {
        (self.bloat_not_estimated > 0).then(|| {
            format!(
                "{} B-tree index(es) could not be estimated: run ANALYZE on their tables, or use a role that may read them.",
                self.bloat_not_estimated
            )
        })
    }

    /// Calculates overall index health score from 0% (poor) to 100% (flawless).
    #[must_use]
    pub fn health_score(&self) -> u8 {
        let issues = self.redundant_indexes.len() * 3
            + self.unindexed_foreign_keys.len() * 5
            + self
                .bloated_indexes
                .iter()
                .filter(|b| b.bloat_pct >= 30.0)
                .count()
                * 4;
        100u8
            .saturating_sub(u8::try_from(issues).unwrap_or(u8::MAX))
            .max(10)
    }

    /// Total reclaimable disk space in bytes (redundant index sizes + wasted bloat).
    #[must_use]
    pub fn total_reclaimable_bytes(&self) -> u64 {
        let redundant: u64 = self.redundant_indexes.iter().map(|r| r.size_bytes).sum();
        let bloat: u64 = self.bloated_indexes.iter().map(|b| b.wasted_bytes).sum();
        redundant.saturating_add(bloat)
    }

    /// Formats total reclaimable bytes as a human-readable string (e.g. `14.2 MB`).
    #[must_use]
    pub fn format_reclaimable(&self) -> String {
        format_bytes(self.total_reclaimable_bytes())
    }

    /// Renders the advisor findings into an aligned terminal table.
    #[must_use]
    pub fn render_table(&self, section: AdvisorSection) -> String {
        let mut out = ReportText::default();
        let _ = writeln!(out, "=== Ignatius Index Advisor & Bloat Forensics ===");
        let _ = writeln!(
            out,
            "Health Score: {} | Reclaimable: {} | Redundant: {} | Bloated: {} | Unindexed FKs: {}",
            self.health_label(),
            self.format_reclaimable(),
            self.redundant_indexes.len(),
            self.bloat_count_label(),
            self.foreign_key_count_label()
        );
        let _ = writeln!(
            out,
            "HypoPG Status: {}",
            if self.hypopg_installed {
                "ENABLED"
            } else {
                "NOT INSTALLED (no other section needs it)"
            }
        );
        let _ = writeln!(out);

        if matches!(section, AdvisorSection::All | AdvisorSection::Redundant) {
            let _ = writeln!(out, "-- Redundant & Unused Indexes --");
            if self.redundant_indexes.is_empty() {
                let _ = writeln!(out, "No redundant or duplicate indexes detected.");
            } else {
                let _ = writeln!(
                    out,
                    "{:<24} {:<24} {:<16} {:>10} {:>8} {:<24}",
                    "TABLE", "INDEX", "REASON", "SIZE", "SCANS", "COVERED BY"
                );
                let _ = writeln!(out, "{}", "-".repeat(110));
                for r in &self.redundant_indexes {
                    let table_qual = format!("{}.{}", r.schema, r.table);
                    let covered = r.covering_index.as_deref().unwrap_or("-");
                    let _ = writeln!(
                        out,
                        "{:<24} {:<24} {:<16} {:>10} {:>8} {:<24}",
                        truncate_str(&table_qual, 24),
                        truncate_str(&r.index_name, 24),
                        r.reason.label(),
                        format_bytes(r.size_bytes),
                        r.scans,
                        truncate_str(covered, 24)
                    );
                }
                if self
                    .redundant_indexes
                    .iter()
                    .any(|index| index.reason == RedundantReason::Unused)
                {
                    out.push_str(UNUSED_NOTE);
                    out.push_str("\n");
                }
            }
            let _ = writeln!(out);
        }

        if matches!(section, AdvisorSection::All | AdvisorSection::Bloat) {
            let _ = writeln!(out, "-- B-Tree Index Bloat Forensics --");
            if let Some(reason) = self.bloat_missing() {
                let _ = writeln!(out, "{}", missing::line(reason));
            } else if self.bloated_indexes.is_empty() {
                let _ = writeln!(out, "No bloated indexes exceeding threshold detected.");
            } else {
                let _ = writeln!(
                    out,
                    "{:<24} {:<24} {:>10} {:>10} {:>8} {:<32}",
                    "TABLE", "INDEX", "TOTAL", "WASTED", "BLOAT %", "REMEDIATION"
                );
                let _ = writeln!(out, "{}", "-".repeat(112));
                for b in &self.bloated_indexes {
                    let table_qual = format!("{}.{}", b.schema, b.table);
                    let _ = writeln!(
                        out,
                        "{:<24} {:<24} {:>10} {:>10} {:>7.1}% {:<32}",
                        truncate_str(&table_qual, 24),
                        truncate_str(&b.index_name, 24),
                        format_bytes(b.total_bytes),
                        format_bytes(b.wasted_bytes),
                        b.bloat_pct,
                        b.suggested_reindex_sql()
                    );
                }
            }
            if let Some(note) = self.bloat_not_estimated_note() {
                let _ = writeln!(out, "{note}");
            }
            let _ = writeln!(out);
        }

        if matches!(section, AdvisorSection::All | AdvisorSection::Unindexed) {
            let _ = writeln!(out, "-- Unindexed Foreign Keys --");
            if let Some(reason) = self.foreign_keys_missing() {
                let _ = writeln!(out, "{}", missing::line(reason));
            } else if self.unindexed_foreign_keys.is_empty() {
                let _ = writeln!(out, "All foreign keys have supporting child indexes.");
            } else {
                let _ = writeln!(
                    out,
                    "{:<28} {:<24} {:<20} {:<24}",
                    "CONSTRAINT", "CHILD TABLE", "COLUMNS", "REFERENCES"
                );
                let _ = writeln!(out, "{}", "-".repeat(100));
                for fk in &self.unindexed_foreign_keys {
                    let _ = writeln!(
                        out,
                        "{:<28} {:<24} {:<20} {:<24}",
                        truncate_str(&fk.constraint_name, 28),
                        truncate_str(&format!("{}.{}", fk.schema, fk.child_table), 24),
                        truncate_str(&fk.columns.join(", "), 20),
                        truncate_str(&fk.parent_table, 24)
                    );
                }
            }
            let _ = writeln!(out);
        }

        if section == AdvisorSection::Hypo && self.hypo_tests.is_empty() {
            out.push_str(
                "No hypothetical index was tested: this version has no command that tests one.\n",
            );
        }
        if matches!(section, AdvisorSection::All | AdvisorSection::Hypo)
            && !self.hypo_tests.is_empty()
        {
            let _ = writeln!(out, "-- Hypothetical Index Results (HypoPG) --");
            for t in &self.hypo_tests {
                let _ = writeln!(out, "Proposed: {}", t.proposed_index_sql);
                let _ = writeln!(
                    out,
                    "Original Cost: {:.2} -> Hypo Cost: {:.2} (Savings: {:.1}% | Used: {})",
                    t.original_cost,
                    t.hypo_cost,
                    t.cost_reduction_pct,
                    if t.used_in_plan { "YES" } else { "NO" }
                );
                let _ = writeln!(out);
            }
        }

        out.into_string()
    }

    /// Renders the snapshot as formatted JSON.
    #[must_use]
    pub fn render_json(&self) -> String {
        missing::json(self, &self.not_available)
    }

    /// Renders plain text output suitable for screen readers and simple pipes.
    #[must_use]
    pub fn render_plain(&self, section: AdvisorSection) -> String {
        self.render_table(section)
    }
}

/// Filter section for advisor reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdvisorSection {
    /// Include all diagnostics (redundant, bloat, unindexed, hypo).
    #[default]
    All,
    /// Redundant and unused indexes.
    Redundant,
    /// B-Tree index bloat forensics.
    Bloat,
    /// Missing foreign key indexes.
    Unindexed,
    /// Hypothetical index test results.
    Hypo,
}

impl AdvisorSection {
    /// Accepted CLI strings.
    pub const ACCEPTED: &'static [&'static str] =
        &["all", "redundant", "bloat", "unindexed", "hypo"];

    /// Resolves loosely from user input.
    #[must_use]
    pub fn from_str_loose(s: &str) -> Option<Self> {
        let trimmed = s.trim().to_ascii_lowercase();
        match trimmed.as_str() {
            "all" => Some(Self::All),
            "redundant" | "duplicates" | "dup" => Some(Self::Redundant),
            "bloat" | "wasted" => Some(Self::Bloat),
            "unindexed" | "fk" | "foreign-keys" => Some(Self::Unindexed),
            "hypo" | "hypopg" => Some(Self::Hypo),
            _ => None,
        }
    }
}

/// Output format for advisor reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdvisorFormat {
    /// Aligned table overview.
    #[default]
    Table,
    /// Machine-readable JSON.
    Json,
    /// Linear plain text.
    Plain,
}

/// Helper to format raw bytes into human readable binary units.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KB", b / KIB)
    } else {
        format!("{} B", bytes)
    }
}

/// Truncates string with ellipsis if exceeding max length.
pub(crate) fn truncate_str(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max_len.saturating_sub(3)).collect();
        format!("{}...", truncated)
    }
}
