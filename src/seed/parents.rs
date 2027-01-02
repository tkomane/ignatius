//! Values for foreign keys of several columns.
//!
//! Such a key needs values that stand together in one parent row. Keys that share a
//! column, such as the tenant of a user and of a group, need parent rows that agree on
//! it. Those are joined before the first row is made, so that a row takes one
//! combination, and takes one that no other row has where the primary key needs that.
//!
//! Row `i` prefers parent row `i`. Generated keys count up, so parents that hold the
//! same numbers always agree there.

use super::{
    ColumnGenerator, CompositeForeignKey, DeterministicPrng, GeneratedTableData, SeedFindings,
    SeedStrategy, TableGenerator,
};
use crate::sync::TableKey;
use std::collections::{HashMap, HashSet};

const NULL: &str = "NULL";

/// Whether the column holds another value in every row, as `0.1.0-rc.3` did for a key.
fn is_numbered(column: &ColumnGenerator) -> bool {
    column.is_primary_key || counts_up(column)
}

fn counts_up(column: &ColumnGenerator) -> bool {
    matches!(column.strategy, SeedStrategy::IntegerSequence { .. })
}

fn label(table: &TableKey, fk: &CompositeForeignKey) -> String {
    format!("{} ({})", table.display(), fk.name)
}

fn computed(label: &str, fk: &CompositeForeignKey) -> String {
    format!(
        "{label}: PostgreSQL computes a column of this key, and rejects the rows if the value has \
         no parent in {}",
        fk.parent_table.display()
    )
}

fn position(name: &String, all: &[String]) -> Option<usize> {
    all.iter().position(|other| other == name)
}

fn positions(names: &[String], all: &[String]) -> Option<Vec<usize>> {
    names.iter().map(|name| position(name, all)).collect()
}

fn pick<'a>(row: &[&'a str], at: &[usize]) -> Vec<&'a str> {
    at.iter().map(|&at| row[at]).collect()
}

/// Lets linked columns that count up start from one number: the columns of composite keys
/// with the columns they point at. A child whose two parents hold different numbers of
/// rows already then still finds new rows in both that agree.
pub(crate) fn share_first_numbers(tables: &mut [TableGenerator]) {
    let index: HashMap<&TableKey, usize> = tables
        .iter()
        .enumerate()
        .map(|(at, table)| (&table.key, at))
        .collect();
    let find = |at: usize, name: &String| {
        let column = tables[at].columns.iter().position(|c| c.name == *name)?;
        counts_up(&tables[at].columns[column]).then_some((at, column))
    };
    let mut links = Vec::new();
    for (child, table) in tables.iter().enumerate() {
        for fk in &table.composite_foreign_keys {
            let Some(&parent) = index.get(&fk.parent_table) else {
                continue;
            };
            for (column, referenced) in fk.columns.iter().zip(&fk.parent_columns) {
                if let (Some(column), Some(referenced)) =
                    (find(child, column), find(parent, referenced))
                {
                    links.push([column, referenced]);
                }
            }
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for link in &links {
            let first =
                |(table, column): (usize, usize)| match tables[table].columns[column].strategy {
                    SeedStrategy::IntegerSequence { start, .. } => start,
                    _ => i64::MIN,
                };
            let highest = link.map(first).into_iter().max().unwrap_or_default();
            for &(table, column) in link {
                if let SeedStrategy::IntegerSequence { start, .. } =
                    &mut tables[table].columns[column].strategy
                    && *start < highest
                {
                    *start = highest;
                    changed = true;
                }
            }
        }
    }
}

/// A key whose parent rows are already generated.
struct Key<'a> {
    fk: &'a CompositeForeignKey,
    /// Where its columns stand in the child.
    columns: Vec<usize>,
    /// The values that each parent row gives them.
    parents: Vec<Vec<&'a str>>,
    /// Whether a row can leave the key empty without leaving another one empty.
    optional: bool,
}

impl<'a> Key<'a> {
    fn new(
        fk: &'a CompositeForeignKey,
        columns: Vec<usize>,
        parent: &'a GeneratedTableData,
        referenced: &[usize],
    ) -> Self {
        let mut seen = HashSet::new();
        let in_part = columns.len() < fk.columns.len();
        let parents = parent
            .rows
            .iter()
            .map(|row| {
                let values: Vec<&str> = referenced.iter().map(|&at| row[at].as_str()).collect();
                values
            })
            // A column can stand twice in a key, and then needs one value.
            .filter(|values| {
                !values.contains(&NULL)
                    && (1..columns.len()).all(|at| {
                        columns[..at]
                            .iter()
                            .position(|other| *other == columns[at])
                            .is_none_or(|first| values[first] == values[at])
                    })
            })
            // Several parents can hold the part of the key that is known.
            .filter(|values| !in_part || seen.insert(values.clone()))
            .collect();
        Self {
            fk,
            columns,
            parents,
            optional: false,
        }
    }

    fn any(&self, child: &[ColumnGenerator], test: fn(&ColumnGenerator) -> bool) -> bool {
        self.columns.iter().any(|&at| test(&child[at]))
    }

    /// The places of the columns that both keys have, in each of them.
    fn shared(&self, columns: &[usize]) -> (Vec<usize>, Vec<usize>) {
        self.columns
            .iter()
            .enumerate()
            .filter_map(|(here, column)| {
                let there = columns.iter().position(|other| other == column)?;
                Some((here, there))
            })
            .unzip()
    }
}

/// Keys that a row fills together, with the combinations of their parent rows.
struct Group<'a> {
    keys: Vec<&'a CompositeForeignKey>,
    columns: Vec<usize>,
    /// An empty text stands for a value that the column has to make up itself.
    rows: Vec<Vec<&'a str>>,
    in_order: bool,
}

impl<'a> Group<'a> {
    /// Combines parent rows that agree on every shared column, at most `limit` times.
    /// With `once`, no two combinations give the same primary key.
    fn join(mut keys: Vec<Key<'a>>, child: &[ColumnGenerator], once: bool, limit: usize) -> Self {
        for at in 0..keys.len() {
            let is_free = |column: &usize| {
                let mut others = keys.iter().enumerate();
                child[*column].is_nullable
                    && others.all(|(other, key)| other == at || !key.columns.contains(column))
            };
            keys[at].optional = keys[at].columns.iter().any(is_free);
        }
        // Keys of the primary key first: the first one decides the order of the rows.
        // Keys that can stay empty last: they take what the others leave.
        keys.sort_by_key(|key| (!key.any(child, is_numbered), key.optional));
        if keys.len() > 2 {
            keep_agreeing(&mut keys);
        }
        let mut group = Self {
            keys: keys.iter().map(|key| key.fk).collect(),
            columns: Vec::new(),
            rows: vec![Vec::new()],
            in_order: keys.iter().any(|key| key.any(child, is_numbered)),
        };
        for (step, mut key) in keys.into_iter().enumerate() {
            let (shared, known) = key.shared(&group.columns);
            let fresh: Vec<usize> = (0..key.columns.len())
                .filter(|&at| {
                    !group.columns.contains(&key.columns[at])
                        && !key.columns[..at].contains(&key.columns[at])
                })
                .collect();
            let in_primary_key = |at: &usize| child[key.columns[*at]].is_primary_key;
            // One match is enough where another would not make another primary key.
            let every_match = step == 0 || fresh.iter().any(in_primary_key);
            if once && every_match && !(0..key.columns.len()).all(|at| in_primary_key(&at)) {
                let part: Vec<usize> = (0..key.columns.len()).filter(in_primary_key).collect();
                let mut seen = HashSet::new();
                key.parents
                    .retain(|parent| seen.insert(pick(parent, &part)));
            }

            let mut matches: HashMap<Vec<&str>, Vec<usize>> = HashMap::new();
            for (at, parent) in key.parents.iter().enumerate() {
                matches.entry(pick(parent, &shared)).or_default().push(at);
            }
            let missing: Vec<&str> = fresh
                .iter()
                .map(|&at| {
                    if child[key.columns[at]].is_nullable {
                        NULL
                    } else {
                        ""
                    }
                })
                .collect();
            let mut joined = Vec::new();
            let mut waiting = Vec::with_capacity(group.rows.len());
            for (at, row) in group.rows.iter().enumerate() {
                if let Some(found) = matches.get(&pick(row, &known)) {
                    let first = found.binary_search(&at).unwrap_or(at % found.len());
                    waiting.push((row, found, first));
                } else if missing.contains(&NULL) {
                    joined.push([row.as_slice(), &missing].concat());
                }
            }
            // Each row gets its first match before any gets a second one.
            let rounds = if every_match { key.parents.len() } else { 1 };
            for round in 0..rounds {
                waiting.retain(|(_, found, _)| round < found.len());
                if waiting.is_empty() || joined.len() >= limit {
                    break;
                }
                for (row, found, first) in waiting.iter().take(limit - joined.len()) {
                    let parent = &key.parents[found[(first + round) % found.len()]];
                    joined.push([row.as_slice(), &pick(parent, &fresh)].concat());
                }
            }
            group.rows = joined;
            group
                .columns
                .extend(fresh.iter().map(|&at| key.columns[at]));
        }
        group
    }
}

/// Leaves out the parent rows that some other key has no match for, so that joining
/// the first keys does not use up the limit on combinations that lead nowhere.
fn keep_agreeing(keys: &mut [Key<'_>]) {
    for other in 0..keys.len() {
        if keys[other].optional {
            continue;
        }
        for key in 0..keys.len() {
            let (here, there) = keys[key].shared(&keys[other].columns);
            if key != other && !here.is_empty() {
                let known: HashSet<Vec<&str>> = keys[other]
                    .parents
                    .iter()
                    .map(|parent| pick(parent, &there))
                    .collect();
                keys[key]
                    .parents
                    .retain(|parent| known.contains(&pick(parent, &here)));
            }
        }
    }
}

/// A key from a table to itself. Its parents are the rows above, or the row itself.
struct OwnKey<'a> {
    fk: &'a CompositeForeignKey,
    columns: Vec<usize>,
    referenced: Vec<usize>,
    /// The places in the key that the parent decides. The others hold a value already.
    open: Vec<usize>,
    kept: Vec<usize>,
    /// Whether each row is its own parent, because an open column is numbered.
    itself: bool,
    /// The rows above by their values in the kept places.
    above: HashMap<Vec<String>, Vec<usize>>,
    /// Whether some row has its parent neither above it nor in itself.
    unsure: bool,
}

impl OwnKey<'_> {
    fn fill(
        &self,
        row: &mut [String],
        above: &[Vec<String>],
        child: &[ColumnGenerator],
        prng: &mut DeterministicPrng,
    ) {
        if !self.itself {
            let kept: Vec<String> = self
                .kept
                .iter()
                .map(|&at| row[self.columns[at]].clone())
                .collect();
            if let Some(found) = self.above.get(&kept) {
                let parent = &above[found[prng.next_u64() as usize % found.len()]];
                for &at in &self.open {
                    row[self.columns[at]].clone_from(&parent[self.referenced[at]]);
                }
                return;
            }
            let mut empty = false;
            for &at in &self.open {
                if child[self.columns[at]].is_nullable {
                    row[self.columns[at]] = NULL.to_owned();
                    empty = true;
                }
            }
            if empty {
                return;
            }
        }
        for &at in &self.open {
            if row[self.columns[at]].is_empty() {
                row[self.columns[at]] = row[self.referenced[at]].clone();
            }
        }
    }

    fn settle(&mut self, row: &[String], at: usize) {
        let value = |column: &usize| row[*column].as_str();
        let holds = self.columns.iter().any(|column| value(column) == NULL)
            || self
                .columns
                .iter()
                .map(value)
                .eq(self.referenced.iter().map(value))
            || (!self.itself && self.above.contains_key(&self.referred(&self.columns, row)));
        self.unsure |= !holds;
        if !self.itself && !self.referenced.iter().any(|column| value(column) == NULL) {
            let kept = self.referred(&self.referenced, row);
            self.above.entry(kept).or_default().push(at);
        }
    }

    fn referred(&self, columns: &[usize], row: &[String]) -> Vec<String> {
        self.kept
            .iter()
            .map(|&at| row[columns[at]].clone())
            .collect()
    }
}

/// How the rows of one table get the values of their composite foreign keys.
pub(super) struct KeyPlan<'a> {
    groups: Vec<Group<'a>>,
    own: Vec<OwnKey<'a>>,
    /// Columns that stay empty, because the key has no parent rows to draw from.
    empty: Vec<usize>,
    /// Whether this plan gives the column its value.
    pub(super) fills: Vec<bool>,
    /// How many rows the table gets.
    pub(super) rows: usize,
    /// Keys whose parents may come after their rows, to look at when all tables are filled.
    later: Vec<CompositeForeignKey>,
}

impl<'a> KeyPlan<'a> {
    /// Plans the table that follows the ones in `generated`, which stand in the order
    /// of `tables`. What it cannot do goes to `findings`.
    pub(super) fn new(
        table: &'a TableGenerator,
        tables: &HashMap<&TableKey, usize>,
        generated: &'a [GeneratedTableData],
        rows: usize,
        findings: &mut SeedFindings,
    ) -> Self {
        let child = &table.columns;
        let mut plan = Self {
            groups: Vec::new(),
            own: Vec::new(),
            empty: Vec::new(),
            fills: vec![false; child.len()],
            rows,
            later: Vec::new(),
        };
        if table.composite_foreign_keys.is_empty() {
            return plan;
        }
        let names: Vec<String> = child.iter().map(|column| column.name.clone()).collect();
        let mut keys = Vec::new();
        let mut own = Vec::new();
        let mut loose = Vec::new();
        for fk in &table.composite_foreign_keys {
            let parent = tables.get(&fk.parent_table).copied();
            let theirs = match parent {
                _ if fk.parent_table == table.key => Some(&names),
                Some(at) => generated.get(at).map(|parent| &parent.columns),
                None => None,
            };
            if fk.columns.len() != fk.parent_columns.len() {
                let label = label(&table.key, fk);
                findings
                    .refused
                    .push(format!("{label}: the columns of both tables must match"));
                continue;
            }
            // PostgreSQL computes a generated column, and no row here has its value. The
            // others still come from one parent.
            let (mut columns, mut referenced) = (Vec::new(), Vec::new());
            let mut stays_empty = false;
            for (column, parent_column) in fk.columns.iter().zip(&fk.parent_columns) {
                let there = theirs.map_or(Some(0), |theirs| position(parent_column, theirs));
                let Some(here) = position(column, &names) else {
                    continue;
                };
                if let Some(there) = there {
                    columns.push(here);
                    referenced.push(there);
                } else if child[here].is_nullable {
                    stays_empty = true;
                    plan.fills[here] = true;
                    plan.empty.push(here);
                }
            }
            if columns.len() < fk.columns.len() {
                let label = label(&table.key, fk);
                let parent = fk.parent_table.display();
                findings.notes.push(if stays_empty {
                    format!(
                        "{label}: the key stays empty, because PostgreSQL computes a column of it \
                         in {parent}"
                    )
                } else {
                    computed(&label, fk)
                });
            }
            if columns.is_empty() {
                continue;
            } else if fk.parent_table == table.key {
                own.push((fk, columns, referenced));
            } else if let Some(parent) = parent.and_then(|at| generated.get(at)) {
                keys.push(Key::new(fk, columns, parent, &referenced));
            } else {
                loose.push((fk, columns, parent.is_some()));
            }
        }

        let mut groups: Vec<Vec<Key<'a>>> = Vec::new();
        for key in keys {
            let (joined, mut apart): (Vec<_>, Vec<_>) = groups.into_iter().partition(|group| {
                group.iter().any(|other| {
                    !other.shared(&key.columns).0.is_empty()
                        || (key.any(child, is_numbered) && other.any(child, is_numbered))
                })
            });
            let mut joined: Vec<Key<'a>> = joined.into_iter().flatten().collect();
            joined.push(key);
            apart.push(joined);
            groups = apart;
        }
        for keys in groups {
            plan.join(table, keys, findings);
        }
        for (fk, columns, is_later) in loose {
            plan.leave(table, fk, &columns, is_later, findings);
        }
        for (fk, columns, referenced) in own {
            plan.point_inside(fk, columns, referenced, child);
        }
        plan
    }

    fn join(&mut self, table: &'a TableGenerator, keys: Vec<Key<'a>>, findings: &mut SeedFindings) {
        let child = &table.columns;
        let has = |at: usize| keys.iter().any(|key| key.columns.contains(&at));
        let mut in_primary_key = (0..child.len()).filter(|&at| child[at].is_primary_key);
        // A column of the primary key that never repeats makes every row another one.
        let once = in_primary_key.clone().any(has)
            && !in_primary_key.any(|at| {
                !has(at) && (counts_up(&child[at]) || child[at].strategy == SeedStrategy::UuidV4)
            });
        let shared: Vec<&str> = (0..child.len())
            .filter(|at| keys.iter().filter(|key| key.columns.contains(at)).count() > 1)
            .map(|at| child[at].name.as_str())
            .collect();
        let counted = (0..child.len()).all(|at| !has(at) || counts_up(&child[at]));
        let group = Group::join(keys, child, once, self.rows);

        let list = |part: fn(&CompositeForeignKey) -> String| {
            let mut parts: Vec<String> = group.keys.iter().map(|fk| part(fk)).collect();
            parts.dedup();
            parts.join(", ")
        };
        let names = list(|fk| fk.name.clone());
        let parents = list(|fk| fk.parent_table.display());
        let table = table.key.display();
        if group.rows.is_empty() {
            let reason = if shared.is_empty() {
                format!("{table} ({names}): this run has no row in {parents} that fits")
            } else {
                let shared = shared.join(", ");
                format!("{table} ({names}): the new rows in {parents} do not agree on {shared}")
            };
            // Numbers that count up can still meet parents from before this run.
            if counted {
                findings.notes.push(reason);
            } else {
                findings.refused.push(reason);
            }
            return;
        }
        if once && group.rows.len() < self.rows {
            findings.notes.push(format!(
                "{table} gets {} of {} rows, because its primary key needs another combination of \
                 parent rows in {parents} for each row ({names})",
                group.rows.len(),
                self.rows
            ));
            self.rows = group.rows.len();
        }
        for &at in &group.columns {
            self.fills[at] = true;
        }
        self.groups.push(group);
    }

    /// Plans a key without generated parent rows: it stays empty where it can, and its
    /// columns keep their own values where it cannot.
    fn leave(
        &mut self,
        table: &TableGenerator,
        fk: &CompositeForeignKey,
        columns: &[usize],
        is_later: bool,
        findings: &mut SeedFindings,
    ) {
        let empty: Vec<usize> = columns
            .iter()
            .copied()
            .filter(|&at| table.columns[at].is_nullable && !self.fills[at])
            .collect();
        let label = label(&table.key, fk);
        let parent = fk.parent_table.display();
        let reason = if is_later {
            "is filled after it"
        } else {
            "is not part of this run"
        };
        if !empty.is_empty() {
            findings.notes.push(format!(
                "{label}: the key stays empty, because {parent} {reason}"
            ));
            for &at in &empty {
                self.fills[at] = true;
            }
            self.empty.extend(empty);
        } else if is_later {
            self.later.push(fk.clone());
        } else {
            findings.notes.push(format!(
                "{label}: {parent} {reason}, so it must already hold the parents of these rows"
            ));
        }
    }

    fn point_inside(
        &mut self,
        fk: &'a CompositeForeignKey,
        columns: Vec<usize>,
        referenced: Vec<usize>,
        child: &[ColumnGenerator],
    ) {
        if columns == referenced {
            return; // Every row refers to itself.
        }
        let (open, kept): (Vec<usize>, Vec<usize>) = (0..columns.len())
            .partition(|&at| columns[at] != referenced[at] && !self.fills[columns[at]]);
        let itself = open.iter().any(|&at| is_numbered(&child[columns[at]]));
        for &at in &open {
            // A row that is its own parent needs the values of the parent first.
            self.fills[columns[at]] = !(itself && referenced.contains(&columns[at]));
        }
        self.own.push(OwnKey {
            fk,
            columns,
            referenced,
            open,
            kept,
            itself,
            above: HashMap::new(),
            unsure: false,
        });
    }

    /// Fills the columns of `row` that belong to a key. What stays an empty text is for
    /// the column to make up.
    pub(super) fn fill(
        &self,
        row: &mut [String],
        above: &[Vec<String>],
        child: &[ColumnGenerator],
        prng: &mut DeterministicPrng,
    ) {
        for group in &self.groups {
            // One number for each key, so that a table after this one that does not refer
            // to it gets the same rows however the keys are joined.
            let drawn = group.keys.iter().fold(0, |_, _| prng.next_u64()) as usize;
            let at = if group.in_order { above.len() } else { drawn };
            let values = &group.rows[at % group.rows.len()];
            for (&column, value) in group.columns.iter().zip(values) {
                row[column] = (*value).to_owned();
            }
        }
        for &column in &self.empty {
            row[column] = NULL.to_owned();
        }
        for key in &self.own {
            key.fill(row, above, child, prng);
        }
    }

    /// The columns that parents of other tables fill together, and the values they can
    /// have, for each group that holds one of `columns`.
    pub(super) fn combinations(&self, columns: &[usize]) -> Vec<(&[usize], &[Vec<&'a str>])> {
        let groups = self.groups.iter();
        groups
            .filter(|group| group.columns.iter().any(|at| columns.contains(at)))
            .map(|group| (group.columns.as_slice(), group.rows.as_slice()))
            .collect()
    }

    /// Fills the keys to the own table again where they share one of the `changed` columns.
    pub(super) fn follow(
        &self,
        changed: &[usize],
        row: &mut [String],
        above: &[Vec<String>],
        child: &[ColumnGenerator],
        prng: &mut DeterministicPrng,
    ) {
        for key in &self.own {
            let shares = |at: &usize| key.columns.contains(at) || key.referenced.contains(at);
            if !changed.iter().any(shares) {
                continue;
            }
            let before = row.to_vec();
            let open = key.open.iter().map(|&at| key.columns[at]);
            let open: Vec<usize> = open.filter(|&column| self.fills[column]).collect();
            for &column in &open {
                row[column].clear();
            }
            key.fill(row, above, child, prng);
            for column in open {
                if row[column].is_empty() {
                    row[column].clone_from(&before[column]);
                }
            }
        }
    }

    /// Takes note of a finished row, which the rows below it can refer to.
    pub(super) fn settle(&mut self, row: &[String], at: usize) {
        for key in &mut self.own {
            key.settle(row, at);
        }
    }

    /// The keys to look at with [`check`] when all tables are filled.
    pub(super) fn finish(mut self) -> Vec<CompositeForeignKey> {
        let unsure = self.own.iter().filter(|key| key.unsure);
        self.later.extend(unsure.map(|key| key.fk.clone()));
        self.later
    }
}

/// Looks whether the rows of `child` have their parents among all generated rows.
pub(super) fn check(
    table: &TableGenerator,
    fk: &CompositeForeignKey,
    child: &GeneratedTableData,
    parent: &GeneratedTableData,
    findings: &mut SeedFindings,
) {
    let read = |data: &GeneratedTableData, names: &[String]| {
        let columns = positions(names, &data.columns)?;
        let rows = data.rows.iter();
        Some(
            rows.map(|row| columns.iter().map(|&at| row[at].clone()).collect())
                .collect::<Vec<Vec<String>>>(),
        )
    };
    let Some(rows) = read(child, &fk.columns) else {
        return; // Said when the child was planned.
    };
    let Some(parents) = read(parent, &fk.parent_columns) else {
        findings.notes.push(computed(&label(&table.key, fk), fk));
        return;
    };
    let parents: HashSet<Vec<String>> = parents.into_iter().collect();
    let has_parent =
        |row: &Vec<String>| row.iter().any(|value| value == NULL) || parents.contains(row);
    if rows.iter().all(has_parent) {
        return;
    }
    let reason = format!(
        "{}: the new rows in {} hold no parent for some of these rows",
        label(&table.key, fk),
        fk.parent_table.display()
    );
    // Numbers that count up can still meet parents from before this run.
    let counted = table
        .columns
        .iter()
        .all(|column| !fk.columns.contains(&column.name) || counts_up(column));
    if counted {
        findings.notes.push(reason);
    } else {
        findings.refused.push(reason);
    }
}
