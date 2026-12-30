//! Primary keys that hold foreign keys of one column, such as the one of a join table.
//!
//! Each such column draws a parent of its own, so two rows can draw the same primary key.
//! The later one then takes the next combination of parents that no row has.

use super::parents::KeyPlan;
use super::{
    ColumnGenerator, DeterministicPrng, GeneratedTableData, ReferencePools, SeedFindings,
    SeedStrategy, TableGenerator, split_modifier,
};
use crate::sync::TableKey;
use std::collections::{HashMap, HashSet};

/// The value as PostgreSQL stores it, for `numeric` with fewer than the two decimals
/// that a literal has: `5.10` and `5.20` are the same `numeric(3,0)`.
fn stored(column: &ColumnGenerator, literal: &str) -> String {
    let (name, modifier) = split_modifier(&column.data_type);
    let digits = match modifier.as_slice() {
        [_, scale @ ..] if name == "numeric" => 2 - scale.first().copied().unwrap_or(0),
        _ => 0,
    };
    if digits > 0
        && let Ok(cents) = literal.replace('.', "").parse::<i64>()
        && let Some(unit) = u32::try_from(digits)
            .ok()
            .and_then(|d| 10_i64.checked_pow(d))
    {
        return ((cents + unit / 2) / unit).to_string();
    }
    literal.to_owned()
}

/// Keeps the primary keys of one table apart while its rows are made.
pub(super) struct Repeats<'a> {
    table: &'a TableGenerator,
    /// The columns of the primary key.
    key: Vec<usize>,
    /// Those that draw a parent, each with the pool it draws from.
    drawn: Vec<(usize, (TableKey, String))>,
    taken: HashSet<Vec<String>>,
    /// The different values of each pool, once a row has needed them.
    parents: Vec<Vec<String>>,
    /// How many combinations were tried, for each value of the rest of the key.
    tried: HashMap<Vec<String>, usize>,
    left_out: usize,
}

impl<'a> Repeats<'a> {
    /// `filled` marks the columns that belong to a key of several columns.
    pub(super) fn new(table: &'a TableGenerator, filled: &[bool]) -> Self {
        let columns = table.columns.iter().enumerate();
        let drawn = columns.clone().filter_map(|(at, column)| {
            let SeedStrategy::ForeignKeySample {
                parent_table,
                parent_column,
            } = &column.strategy
            else {
                return None;
            };
            (column.is_primary_key && !filled[at] && *parent_table != table.key)
                .then(|| (at, (parent_table.clone(), parent_column.clone())))
        });
        Self {
            table,
            key: columns
                .filter(|(_, column)| column.is_primary_key)
                .map(|(at, _)| at)
                .collect(),
            drawn: drawn.collect(),
            taken: HashSet::new(),
            parents: Vec::new(),
            tried: HashMap::new(),
            left_out: 0,
        }
    }

    fn key_of(&self, row: &[String]) -> Vec<String> {
        let key = self.key.iter();
        key.map(|&at| stored(&self.table.columns[at], &row[at]))
            .collect()
    }

    /// Takes the primary key of a finished row, and gives the row other parents where an
    /// earlier row has the key. Says whether the row can stay.
    pub(super) fn settle(
        &mut self,
        row: &mut [String],
        above: &[Vec<String>],
        plan: &KeyPlan<'_>,
        references: &mut ReferencePools,
        prng: &mut DeterministicPrng,
    ) -> bool {
        if self.drawn.is_empty() || self.taken.insert(self.key_of(row)) {
            return true;
        }
        if self.parents.is_empty() {
            self.parents = self.pools(references);
        }
        // Two rows with the same known values can still differ in a column that PostgreSQL
        // computes. Such a row stays as it was drawn where nothing else is left.
        let drawn = self.table.computes_key.then(|| row.to_vec());
        let stays = self.take_next(row) && {
            let changed: Vec<usize> = self.drawn.iter().map(|(at, _)| *at).collect();
            plan.follow(&changed, row, above, &self.table.columns, prng);
            self.taken.insert(self.key_of(row))
        };
        if let Some(drawn) = drawn.filter(|_| !stays) {
            row.clone_from_slice(&drawn);
            return true;
        }
        self.left_out += usize::from(!stays);
        // The row is in the pools already, with the parents it drew first.
        for (column, value) in self.table.columns.iter().zip(row) {
            let pool = (self.table.key.clone(), column.name.clone());
            if let Some(pool) = references.get_mut(&pool) {
                pool.pop();
                if stays {
                    pool.push(value.clone());
                }
            }
        }
        stays
    }

    fn pools(&self, references: &ReferencePools) -> Vec<Vec<String>> {
        let pool = |(at, parent): &(usize, (TableKey, String))| {
            let column = &self.table.columns[*at];
            let mut seen = HashSet::new();
            let values = references.get(parent).into_iter().flatten();
            values
                .filter(|value| *value != "NULL" && seen.insert(stored(column, value)))
                .cloned()
                .collect()
        };
        self.drawn.iter().map(pool).collect()
    }

    /// Puts the next free combination into the row. A combination that was tried is taken
    /// and stays so, which is why no row has to start over.
    fn take_next(&mut self, row: &mut [String]) -> bool {
        let is_drawn = |column: &usize| self.drawn.iter().any(|(at, _)| at == column);
        let rest = self.key.iter().filter(|column| !is_drawn(column));
        let rest = rest.map(|&at| stored(&self.table.columns[at], &row[at]));
        let rest: Vec<String> = rest.collect();
        let mut tried = self.tried.get(&rest).copied().unwrap_or(0);
        let found = loop {
            let mut number = tried;
            for ((at, _), parents) in self.drawn.iter().zip(&self.parents) {
                // Without parents in this run the column has one value, which it drew.
                let count = parents.len().max(1);
                if let Some(parent) = parents.get(number % count) {
                    row[*at].clone_from(parent);
                }
                number /= count;
            }
            if number > 0 {
                break false;
            }
            tried += 1;
            if !self.taken.contains(&self.key_of(row)) {
                break true;
            }
        };
        self.tried.insert(rest, tried);
        found
    }

    /// Says how many rows are missing, because no combination was left for them.
    pub(super) fn finish(
        self,
        rows: usize,
        tables: &HashMap<&TableKey, usize>,
        generated: &[GeneratedTableData],
        findings: &mut SeedFindings,
    ) {
        if self.left_out == 0 {
            return;
        }
        let list = |mut parts: Vec<String>| {
            parts.dedup();
            parts.join(", ")
        };
        let parents = self.drawn.iter().map(|(_, (parent, _))| parent.display());
        let columns = self.drawn.iter();
        let columns = columns.map(|(at, _)| self.table.columns[*at].name.clone());
        let mut note = format!(
            "{} gets {} of {rows} rows, because its primary key needs another combination of \
             parent rows in {} for each row ({})",
            self.table.key.display(),
            rows - self.left_out,
            list(parents.collect()),
            list(columns.collect()),
        );
        for (_, (parent, _)) in &self.drawn {
            let reason = match tables.get(parent) {
                None => "is not part of this run",
                Some(&at) if at >= generated.len() => "is filled after it",
                Some(_) => continue,
            };
            let reason = format!("; {} {reason}", parent.display());
            if !note.contains(&reason) {
                note.push_str(&reason);
            }
        }
        findings.notes.push(note);
    }
}
