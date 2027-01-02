//! Primary keys and other unique keys, whose values no two rows may share.
//!
//! Each column draws its value by itself, so two rows can draw the same key. The later one
//! then takes the next combination of parents that no row has, another value of a column
//! that makes up its own, or the next of the few values that an enum has. Nothing changes
//! in a run where no key repeats.

use super::parents::KeyPlan;
use super::{
    ColumnGenerator, DeterministicPrng, GeneratedTableData, ReferencePools, SeedFindings,
    SeedStrategy, TableGenerator, TypeFamily, bare_value, quote_literal, split_modifier,
    text_limit,
};
use crate::sync::TableKey;
use std::collections::{HashMap, HashSet};

const NULL: &str = "NULL";

/// How often a column draws again before it counts instead.
const DRAWS: usize = 100;

/// How many draws in a row, for each key that is taken, find no free value before a column
/// counts as used up.
const MISSES: usize = 100;

/// The highest number that an integer column draws.
const DRAWN_NUMBERS: usize = 10_000;

/// Keys that the tables hold already, by table and by the places of the key's columns.
pub(crate) type HeldKeys = HashMap<(TableKey, Vec<usize>), HashSet<Vec<String>>>;

/// What the rows that are there already change about a run.
#[derive(Default)]
pub(crate) struct Beside {
    pub(crate) held: HeldKeys,
    /// How often the run has been made again, because the database held some of its keys.
    pub(crate) round: u32,
}

/// The value as PostgreSQL compares it. A `numeric` can have fewer than the two decimals
/// of a literal: `5.10` and `5.20` are the same `numeric(3,0)`. Text can ignore case, or
/// the blanks at its end.
fn stored(column: &ColumnGenerator, literal: &str) -> String {
    if matches!(TypeFamily::of(&column.data_type), TypeFamily::Text) {
        return bare_value(literal).trim_end().to_lowercase();
    }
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

/// The text with a number that makes it another one, and no longer than the column allows.
/// A short code is the number alone, with letters so that more of them fit. It starts over
/// after the last one.
fn numbered(literal: &str, number: usize, limit: Option<usize>) -> String {
    let value = bare_value(literal);
    let (head, tail) = value.split_at(value.find('@').unwrap_or(value.len()));
    let gap = if head.contains(' ') { ' ' } else { '_' };
    let end = format!("{gap}{number}{tail}");
    let limit = limit.unwrap_or(usize::MAX);
    let room = limit.saturating_sub(end.chars().count());
    if room > 0 {
        let head: String = head.chars().take(room).collect();
        return quote_literal(&format!("{head}{end}"));
    }
    let mut code = vec!['0'; limit];
    let mut rest = number;
    for place in code.iter_mut().rev() {
        *place = char::from(b"0123456789abcdefghijklmnopqrstuvwxyz"[rest % 36]);
        rest /= 36;
    }
    quote_literal(&code.into_iter().collect::<String>())
}

/// Columns that take their values together, and all the values they can take.
struct Choice {
    columns: Vec<usize>,
    values: Vec<Vec<String>>,
}

/// One primary key or unique key.
struct Key {
    columns: Vec<usize>,
    is_primary: bool,
    /// Whether two rows with an empty column still count as the same.
    empty_repeats: bool,
    /// Whether two rows with the same known values can both stand: PostgreSQL computes a
    /// part of the key, or its index leaves rows out.
    in_part: bool,
    /// Those that draw a parent, each with the pool it draws from.
    drawn: Vec<(usize, (TableKey, String))>,
    taken: HashSet<Vec<String>>,
    /// The parents, and then the parents with all other values that are few. Listed once a
    /// row has needed them.
    choices: Option<[Vec<Choice>; 2]>,
    /// How many combinations were tried, for each value of the rest of the key.
    tried: [HashMap<Vec<String>, usize>; 2],
    /// How far a column has counted, for each value of the rest of the key.
    counted: HashMap<Vec<String>, usize>,
    /// How many draws in a row found nothing, for each value of the rest of the key.
    missed: HashMap<Vec<String>, usize>,
    left_out: usize,
    emptied: usize,
}

impl Key {
    fn value(&self, table: &TableGenerator, row: &[String]) -> Vec<String> {
        let columns = self.columns.iter();
        columns
            .map(|&at| stored(&table.columns[at], &row[at]))
            .collect()
    }

    fn rest(&self, table: &TableGenerator, row: &[String], without: &[usize]) -> Vec<String> {
        let rest = self.columns.iter().filter(|at| !without.contains(at));
        rest.map(|&at| stored(&table.columns[at], &row[at]))
            .collect()
    }

    fn repeats(&self, table: &TableGenerator, row: &[String]) -> bool {
        (self.empty_repeats || self.columns.iter().all(|&at| row[at] != NULL))
            && self.taken.contains(&self.value(table, row))
    }

    fn names(&self, table: &TableGenerator) -> String {
        let columns = self.columns.iter();
        let names: Vec<&str> = columns.map(|&at| table.columns[at].name.as_str()).collect();
        names.join(", ")
    }

    fn list_choices(
        &self,
        table: &TableGenerator,
        filled: &[bool],
        plan: &KeyPlan<'_>,
        references: &ReferencePools,
    ) -> [Vec<Choice>; 2] {
        let parents = |(at, parent): &(usize, (TableKey, String))| {
            let column = &table.columns[*at];
            let mut seen = HashSet::new();
            let values = references.get(parent).into_iter().flatten();
            let values =
                values.filter(|value| *value != NULL && seen.insert(stored(column, value)));
            Choice {
                columns: vec![*at],
                values: values.map(|value| vec![value.clone()]).collect(),
            }
        };
        let parents = || self.drawn.iter().map(parents).collect::<Vec<_>>();
        let mut all = parents();
        for &at in self.columns.iter().filter(|&&at| !filled[at]) {
            let values: Vec<String> = match &table.columns[at].strategy {
                SeedStrategy::EnumChoice { choices } => {
                    choices.iter().map(|choice| quote_literal(choice)).collect()
                }
                SeedStrategy::BooleanRatio { .. } => vec!["true".into(), "false".into()],
                _ => continue,
            };
            all.push(Choice {
                columns: vec![at],
                values: values.into_iter().map(|value| vec![value]).collect(),
            });
        }
        // The plan keeps the primary key apart by itself.
        if !self.is_primary {
            for (columns, rows) in plan.combinations(&self.columns) {
                let mut seen = HashSet::new();
                let part: Vec<usize> = (0..columns.len())
                    .filter(|&at| self.columns.contains(&columns[at]))
                    .collect();
                let rows = rows.iter().filter(|row| {
                    let part = part.iter().map(|&at| row[at]);
                    !row.contains(&"") && seen.insert(part.collect::<Vec<_>>())
                });
                all.push(Choice {
                    columns: columns.to_vec(),
                    values: rows
                        .map(|row| row.iter().map(|&value| value.to_owned()).collect())
                        .collect(),
                });
            }
        }
        [parents(), all]
    }

    /// Puts the next free combination into the row. A combination that was tried is taken
    /// and stays so, which is why no row has to start over.
    fn take_next(&mut self, table: &TableGenerator, row: &mut [String], all: bool) -> bool {
        let Some(lists) = self.choices.take() else {
            return false;
        };
        let choices = &lists[usize::from(all)];
        let columns: Vec<usize> = choices.iter().flat_map(|c| &c.columns).copied().collect();
        let rest = self.rest(table, row, &columns);
        let tried = &self.tried[usize::from(all)];
        let mut tried = tried.get(&rest).copied().unwrap_or(0);
        let found = loop {
            let mut number = tried;
            for choice in choices {
                // Without parents in this run the column has one value, which it drew.
                let count = choice.values.len().max(1);
                if let Some(values) = choice.values.get(number % count) {
                    for (&column, value) in choice.columns.iter().zip(values) {
                        row[column].clone_from(value);
                    }
                }
                number /= count;
            }
            if number > 0 {
                break false;
            }
            tried += 1;
            if !self.repeats(table, row) {
                break true;
            }
        };
        self.tried[usize::from(all)].insert(rest, tried);
        self.choices = Some(lists);
        found
    }

    /// Gives a column that makes up its value another one. It draws, and counts where that
    /// finds nothing. From then on it counts first, because few values are left to draw.
    fn make_up(
        &mut self,
        table: &TableGenerator,
        filled: &[bool],
        row: &mut [String],
        prng: &mut DeterministicPrng,
        first: usize,
    ) -> bool {
        for at in self.columns.clone() {
            let draws = match table.columns[at].strategy {
                _ if filled[at] => continue,
                SeedStrategy::IntegerSequence { .. }
                | SeedStrategy::EnumChoice { .. }
                | SeedStrategy::BooleanRatio { .. }
                | SeedStrategy::ForeignKeySample { .. }
                | SeedStrategy::Unsupported => continue,
                SeedStrategy::ConstantText { .. } => 0,
                _ => DRAWS,
            };
            let before = row[at].clone();
            let rest = self.rest(table, row, &[at]);
            let counts_first = self.counted.contains_key(&rest);
            for counts in [counts_first, !counts_first] {
                let found = if counts {
                    self.count_on(table, row, at, &rest, first)
                } else {
                    self.draw_again(table, row, at, &rest, draws, prng)
                };
                if found {
                    return true;
                }
                row[at].clone_from(&before);
            }
        }
        false
    }

    /// Draws values until one is free, unless so many draws in a row found none that none is
    /// left.
    fn draw_again(
        &mut self,
        table: &TableGenerator,
        row: &mut [String],
        at: usize,
        rest: &[String],
        draws: usize,
        prng: &mut DeterministicPrng,
    ) -> bool {
        let empty = ReferencePools::new();
        let missed = self.missed.get(rest).copied().unwrap_or(0);
        if missed > MISSES * self.taken.len() {
            return false;
        }
        for _ in 0..draws {
            row[at] = table.columns[at].generate_sql_literal(prng, 0, &empty);
            if !self.repeats(table, row) {
                self.missed.remove(rest);
                return true;
            }
        }
        self.missed.insert(rest.to_vec(), missed + draws);
        false
    }

    /// Takes the next number that makes the value a free one.
    fn count_on(
        &mut self,
        table: &TableGenerator,
        row: &mut [String],
        at: usize,
        rest: &[String],
        first: usize,
    ) -> bool {
        let column = &table.columns[at];
        let before = row[at].clone();
        let limit = text_limit(&column.data_type);
        // Past this many numbers they start over.
        let largest = match (
            TypeFamily::of(&column.data_type),
            split_modifier(&column.data_type).0.as_str(),
        ) {
            (TypeFamily::Text, _) => limit
                .and_then(|limit| 36_usize.checked_pow(u32::try_from(limit).ok()?))
                .unwrap_or(usize::MAX),
            // After the numbers that the column draws.
            (TypeFamily::Integer, "smallint") => 32_767 - DRAWN_NUMBERS,
            (TypeFamily::Integer, _) => 2_147_483_647 - DRAWN_NUMBERS,
            _ => 0,
        };
        let mut count = self.counted.get(rest).copied().unwrap_or(0);
        let found = loop {
            if count >= largest {
                break false;
            }
            count += 1;
            let number = first.saturating_add(count);
            row[at] = match TypeFamily::of(&column.data_type) {
                TypeFamily::Integer => (DRAWN_NUMBERS + 1 + number % largest).to_string(),
                _ => numbered(&before, number, limit),
            };
            if !self.repeats(table, row) {
                break true;
            }
        };
        self.counted.insert(rest.to_vec(), count);
        found
    }

    /// Leaves a column of the key empty, which no other row can repeat.
    fn empty(&mut self, table: &TableGenerator, row: &mut [String]) -> bool {
        let mut columns = self.columns.iter().rev();
        let Some(&at) = columns.find(|&&at| table.columns[at].is_nullable) else {
            return false;
        };
        if self.is_primary || self.empty_repeats {
            return false;
        }
        row[at] = NULL.to_owned();
        self.emptied += 1;
        true
    }
}

/// The keys of a table that its rows could repeat.
fn keys_of(table: &TableGenerator, filled: &[bool]) -> Vec<Key> {
    let primary = table.columns.iter().enumerate();
    let primary: Vec<usize> = primary
        .filter(|(_, column)| column.is_primary_key)
        .map(|(at, _)| at)
        .collect();
    let mut keys = vec![(primary, true, table.computes_key, false)];
    for key in &table.unique_keys {
        let mut columns = Vec::new();
        let mut in_part = false;
        for name in &key.columns {
            match table.columns.iter().position(|c| c.name == *name) {
                Some(at) if columns.contains(&at) => {}
                Some(at) => columns.push(at),
                None => in_part = true,
            }
        }
        // A text, a number or a date in the `WHERE` mostly leaves every row out. A choice
        // between a few values takes some rows in.
        in_part |= key.only_where.iter().any(|name| {
            let column = table.columns.iter().find(|c| c.name == *name);
            !column.is_some_and(|column| {
                matches!(
                    column.strategy,
                    SeedStrategy::EnumChoice { .. } | SeedStrategy::BooleanRatio { .. }
                )
            })
        });
        // Of two indexes on the same columns the stricter rule counts.
        match keys.iter_mut().find(|(other, ..)| *other == columns) {
            Some((_, _, other_in_part, empty_repeats)) => {
                *other_in_part &= in_part;
                *empty_repeats |= key.empty_repeats;
            }
            None => keys.push((columns, false, in_part, key.empty_repeats)),
        }
    }
    // A column that counts up makes every row another one.
    let counts = |at: &usize| {
        !filled[*at]
            && matches!(
                table.columns[*at].strategy,
                SeedStrategy::IntegerSequence { .. }
            )
    };
    keys.retain(|(columns, ..)| !columns.is_empty() && !columns.iter().any(counts));
    let drawn = |columns: &[usize]| {
        let drawn = columns.iter().filter_map(|&at| {
            let SeedStrategy::ForeignKeySample {
                parent_table,
                parent_column,
            } = &table.columns[at].strategy
            else {
                return None;
            };
            (!filled[at] && *parent_table != table.key)
                .then(|| (at, (parent_table.clone(), parent_column.clone())))
        });
        drawn.collect()
    };
    keys.into_iter()
        .map(|(columns, is_primary, in_part, empty_repeats)| Key {
            drawn: drawn(&columns),
            columns,
            is_primary,
            empty_repeats,
            in_part,
            taken: HashSet::new(),
            choices: None,
            tried: Default::default(),
            counted: HashMap::new(),
            missed: HashMap::new(),
            left_out: 0,
            emptied: 0,
        })
        .collect()
}

/// A key of generated rows to look up in the database.
pub(crate) struct Lookup {
    /// The places of its columns in the table.
    pub(crate) columns: Vec<usize>,
    /// Each key as a run compares it, and the values to look for.
    pub(crate) keys: Vec<(Vec<String>, Vec<String>)>,
}

/// The keys of the rows that a table could hold already. Numbers that count up start after
/// the highest one.
pub(crate) fn lookups(table: &TableGenerator, data: &GeneratedTableData) -> Vec<Lookup> {
    let keys = keys_of(table, &vec![false; table.columns.len()]);
    let keys = keys.into_iter().map(|key| {
        let rows = data.rows.iter();
        let rows = rows.filter(|row| key.columns.iter().all(|&at| row[at] != NULL));
        let values = |row: &Vec<String>| {
            let columns = key.columns.iter();
            columns.map(|&at| bare_value(&row[at])).collect()
        };
        Lookup {
            keys: rows
                .map(|row| (key.value(table, row), values(row)))
                .collect(),
            columns: key.columns,
        }
    });
    keys.collect()
}

/// Keeps the keys of one table apart while its rows are made.
pub(super) struct Repeats<'a> {
    table: &'a TableGenerator,
    filled: Vec<bool>,
    keys: Vec<Key>,
    /// What the rows draw from again. It is apart from the run, so that the tables after
    /// this one keep their rows.
    seed: u64,
    /// What a column that counts starts after.
    first: usize,
}

impl<'a> Repeats<'a> {
    /// `filled` marks the columns that belong to a foreign key of several columns.
    pub(super) fn new(
        table: &'a TableGenerator,
        filled: &[bool],
        beside: &Beside,
        rows: usize,
        seed: u64,
    ) -> Self {
        let mut keys = keys_of(table, filled);
        for key in &mut keys {
            let held = (table.key.clone(), key.columns.clone());
            if let Some(held) = beside.held.get(&held) {
                key.taken.clone_from(held);
            }
        }
        // Each round goes on from the last one, and now and then starts somewhere else, so
        // that few rounds pass a table full of the same keys.
        let leap = beside.round.checked_ilog2().map_or(0, |leap| leap + 1);
        let passed = leap
            .checked_sub(1)
            .and_then(|leap| 8_usize.checked_pow(leap));
        // After many runs each of the draws that start at one place is taken, and then every
        // round starts somewhere else.
        let place = if beside.round < 64 {
            leap
        } else {
            beside.round
        };
        Self {
            table,
            filled: filled.to_vec(),
            keys,
            seed: seed ^ u64::from(place).rotate_right(8),
            first: rows.saturating_mul(passed.unwrap_or(0)).saturating_add(1),
        }
    }

    /// Takes the keys of a finished row, and changes the row where an earlier row has one
    /// of them. Says whether the row can stay.
    pub(super) fn settle(
        &mut self,
        row: &mut [String],
        above: &[Vec<String>],
        plan: &KeyPlan<'_>,
        references: &mut ReferencePools,
        prng: &mut DeterministicPrng,
    ) -> bool {
        let table = self.table;
        // A change for one key can repeat another one.
        let mut passes = 8 * self.keys.len();
        let place = (above.len() as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut again = DeterministicPrng::new(self.seed ^ place);
        let mut stays_drawn = vec![false; self.keys.len()];
        let mut changed = false;
        loop {
            let mut keys = self.keys.iter_mut().zip(&mut stays_drawn);
            let Some((key, stays_drawn)) =
                keys.find(|(key, stays_drawn)| !**stays_drawn && key.repeats(table, row))
            else {
                break;
            };
            if key.choices.is_none() {
                key.choices = Some(key.list_choices(table, &self.filled, plan, references));
            }
            let before = row.to_vec();
            let is_new = passes > 0
                && ((!key.drawn.is_empty() && key.take_next(table, row, false))
                    || {
                        row.clone_from_slice(&before);
                        key.make_up(table, &self.filled, row, &mut again, self.first)
                    }
                    || key.take_next(table, row, true)
                    || {
                        row.clone_from_slice(&before);
                        key.empty(table, row)
                    });
            passes = passes.saturating_sub(1);
            if is_new {
                changed = true;
                let columns = (0..row.len()).filter(|&at| row[at] != before[at]);
                let columns: Vec<usize> = columns.collect();
                plan.follow(&columns, row, above, &table.columns, prng);
            } else if key.in_part {
                row.clone_from_slice(&before);
                *stays_drawn = true;
            } else {
                key.left_out += 1;
                self.replace_in(references, None);
                return false;
            }
        }
        if changed {
            self.replace_in(references, Some(row));
        }
        for key in &mut self.keys {
            let value = key.value(table, row);
            key.taken.insert(value);
        }
        true
    }

    /// The row is in the pools already, with the values that it drew first.
    fn replace_in(&self, references: &mut ReferencePools, row: Option<&[String]>) {
        for (at, column) in self.table.columns.iter().enumerate() {
            let pool = (self.table.key.clone(), column.name.clone());
            if let Some(pool) = references.get_mut(&pool) {
                pool.pop();
                if let Some(row) = row {
                    pool.push(row[at].clone());
                }
            }
        }
    }

    /// Says what is missing, because no value was left for some rows.
    pub(super) fn finish(
        self,
        rows: usize,
        tables: &HashMap<&TableKey, usize>,
        generated: &[GeneratedTableData],
        findings: &mut SeedFindings,
    ) {
        let list = |mut parts: Vec<String>| {
            parts.dedup();
            parts.join(", ")
        };
        let table = self.table.key.display();
        let left_out: usize = self.keys.iter().map(|key| key.left_out).sum();
        for key in &self.keys {
            let kind = if key.is_primary { "primary" } else { "unique" };
            let names = key.names(self.table);
            if key.emptied > 0 {
                findings.notes.push(format!(
                    "{table} leaves its {kind} key ({names}) empty in {} rows, because seed finds \
                     no other value for it",
                    key.emptied
                ));
            }
            if key.left_out == 0 {
                continue;
            }
            let mut note = format!("{table} gets {} of {rows} rows, because ", rows - left_out);
            if key.drawn.is_empty() {
                note.push_str(&format!(
                    "seed finds no other value for its {kind} key ({names})"
                ));
                findings.notes.push(note);
                continue;
            }
            let parents = key.drawn.iter().map(|(_, (parent, _))| parent.display());
            let columns = key.drawn.iter();
            let columns = columns.map(|(at, _)| self.table.columns[*at].name.clone());
            note.push_str(&format!(
                "its {kind} key needs another combination of parent rows in {} for each row ({})",
                list(parents.collect()),
                list(columns.collect()),
            ));
            for (_, (parent, _)) in &key.drawn {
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
}
