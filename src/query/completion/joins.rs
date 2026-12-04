//! Local FROM-clause analysis for joined column completion.

use super::{
    Candidate, CandidateKind, ColumnQualifier, CompletionCatalog, CompletionScope,
    EffectiveNamespace, Lexeme, LexemeKind, RelationBinding, RelationRef, SqlIdentifier,
    alias_after, bind_relation, identifier_at, keyword_candidates, last_context_keyword,
    matching_paren, qualifier_before, qualifier_in_relation_position, symbol_at,
};
use crate::query::identifiers::quote_identifier;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

// The completion lexer also accepts incomplete drafts. Bound recursion through
// parenthesized joined tables independently of the length of such a draft.
const MAX_JOIN_DEPTH: usize = 32;

/// Resolves the visible columns of a joined SELECT or the active USING list.
pub(super) fn candidates(
    tokens: &[&Lexeme],
    caret: usize,
    replacement: &Range<usize>,
    ctes: &[SqlIdentifier],
    catalog: &CompletionCatalog,
    namespace: Option<&EffectiveNamespace>,
) -> Option<(CompletionScope, Vec<Candidate>)> {
    if !tokens.iter().any(|token| {
        (token.kind == LexemeKind::Word && token.text.eq_ignore_ascii_case("join"))
            || (token.kind == LexemeKind::Symbol && token.text == ",")
    }) {
        return None;
    }

    let (from, end) = match select_scope(tokens, caret)? {
        SelectScope::From(range) => (range.start, range.end),
        SelectScope::SetOutput => return Some((CompletionScope::Mixed, keyword_candidates())),
    };
    let mut parser = Parser {
        tokens: &tokens[..end],
        pos: from,
        caret,
        replacement,
        ctes,
        catalog,
        namespace,
        sources: Vec::new(),
        active: None,
        joined: false,
    };
    let parsed = parser.parse_list(0);
    if !parser.joined {
        return None;
    }

    let before = &tokens[..caret];
    let qualifier = qualifier_before(before);
    if let Some(Active::Using(columns)) = parser.active {
        // A USING entry is an identifier, even when the surrounding query
        // contains aliases and schema-qualified relation names.
        let visible = if qualifier.is_none() {
            columns
                .iter()
                .map(|column| candidate(column, None, None, None))
                .collect()
        } else {
            Vec::new()
        };
        return Some((CompletionScope::JoinUsing, visible));
    }

    if qualifier
        .as_ref()
        .is_some_and(|qualifier| qualifier_in_relation_position(&before[..qualifier.start]))
        || (qualifier.is_none()
            && last_context_keyword(before).is_some_and(|word| {
                matches!(
                    word.as_str(),
                    "from" | "join" | "update" | "into" | "references"
                )
            }))
    {
        return None;
    }

    // Elsewhere inside FROM, later sources are not necessarily visible.
    // Keep the before-caret analyzer for slots such as table function arguments.
    if parser.active.is_none() && (from..parser.pos).contains(&caret) {
        return None;
    }

    let output = match parser.active {
        Some(Active::On(row)) => row,
        _ => match parsed {
            Some(row) if parser.pos == end || parser.clause_end() => row,
            // Prefer explicit qualification when an unfinished or unmodelled
            // FROM clause prevents proving an unqualified name.
            _ => {
                return qualifier
                    .is_none()
                    .then(|| (CompletionScope::Mixed, keyword_candidates()));
            }
        },
    };
    if let Some(qualifier) = qualifier {
        return qualified(&output, &parser.sources, &qualifier).or_else(|| {
            let schema = qualifier.name.canonical_name();
            if qualifier.schema.is_none() && catalog.has_schema(&schema) {
                Some((
                    CompletionScope::Schema(qualifier.name.text.clone()),
                    super::objects_in_schema(catalog, &schema),
                ))
            } else {
                Some((
                    CompletionScope::QualifiedColumns(qualifier.label()),
                    Vec::new(),
                ))
            }
        });
    }

    Some(unqualified(&output, &parser.sources))
}

enum SelectScope {
    From(Range<usize>),
    SetOutput,
}

/// Finds the FROM clause of the SELECT arm containing the caret. Query
/// parentheses establish a fresh scope, unlike expression parentheses.
fn select_scope(tokens: &[&Lexeme], caret: usize) -> Option<SelectScope> {
    let mut opens = Vec::new();
    for index in 0..caret {
        match symbol_at(tokens, index) {
            Some("(") => opens.push(index),
            Some(")") => {
                opens.pop();
            }
            _ => {}
        }
    }
    let active = opens
        .into_iter()
        .rev()
        .find(|&open| query_at(tokens, open + 1));
    let start = active.map_or(0, |open| open + 1);
    let end = active
        .and_then(|open| matching_paren(tokens, open))
        .unwrap_or(tokens.len());
    let mut selected = false;
    let mut from = None;
    let mut set_operation = false;
    let mut depth = 0usize;
    for index in start..end {
        match symbol_at(tokens, index) {
            Some("(" | "[") => depth += 1,
            Some(")" | "]") => depth = depth.saturating_sub(1),
            _ if depth == 0 => {
                if word_is_any(tokens, index, &["union", "intersect", "except"]) {
                    if index >= caret {
                        return from.map(|from| SelectScope::From(from..index));
                    }
                    set_operation = true;
                    selected = false;
                    from = None;
                } else if set_operation
                    && index < caret
                    && (word_is_any(tokens, index, &["limit", "offset", "fetch"])
                        || (word_is(tokens, index, "order") && word_is(tokens, index + 1, "by")))
                {
                    // A trailing set-operation clause addresses result names.
                    // Neither SELECT arm's table qualifiers are visible here.
                    return Some(SelectScope::SetOutput);
                } else if word_is(tokens, index, "select") && index < caret {
                    selected = true;
                } else if selected
                    && from.is_none()
                    && word_is(tokens, index, "from")
                    && !word_is(tokens, index.saturating_sub(1), "distinct")
                {
                    from = Some(index + 1);
                }
            }
            _ => {}
        }
    }
    from.map(|from| SelectScope::From(from..end))
}

fn word_is(tokens: &[&Lexeme], index: usize, word: &str) -> bool {
    tokens.get(index).is_some_and(|token| {
        token.kind == LexemeKind::Word && token.text.eq_ignore_ascii_case(word)
    })
}

fn word_is_any(tokens: &[&Lexeme], index: usize, words: &[&str]) -> bool {
    words.iter().any(|word| word_is(tokens, index, word))
}

fn query_at(tokens: &[&Lexeme], index: usize) -> bool {
    word_is_any(tokens, index, &["select", "with", "values", "table"])
}

#[derive(Clone)]
struct Column<'a> {
    name: Cow<'a, str>,
    data_type: Option<&'a str>,
    source: Option<usize>,
    selectable: bool,
}

impl<'a> Column<'a> {
    fn merged(name: Cow<'a, str>) -> Self {
        Self::merged_with(name, true)
    }

    fn merged_with(name: Cow<'a, str>, selectable: bool) -> Self {
        Self {
            name,
            data_type: None,
            source: None,
            selectable,
        }
    }
}

#[derive(Clone, Default)]
struct Row<'a> {
    columns: Vec<Column<'a>>,
    visible_sources: Vec<usize>,
    complete: bool,
}

impl Row<'_> {
    fn append(&mut self, other: Self) {
        self.columns.extend(other.columns);
        self.visible_sources.extend(other.visible_sources);
        self.complete &= other.complete;
    }
}

struct Source<'a> {
    name: SqlIdentifier,
    schema: Option<String>,
    aliased: bool,
    ambiguous: Option<String>,
    // Only singly addressable names, sorted for membership checks.
    columns: Vec<Column<'a>>,
}

enum Active<'a> {
    On(Row<'a>),
    Using(Vec<Column<'a>>),
}

struct Alias {
    name: SqlIdentifier,
    names: Vec<SqlIdentifier>,
}

struct Names {
    span: Range<usize>,
    names: Vec<(usize, SqlIdentifier)>,
    closed: bool,
}

struct Parser<'sql, 'cat> {
    tokens: &'sql [&'sql Lexeme],
    pos: usize,
    caret: usize,
    replacement: &'sql Range<usize>,
    ctes: &'sql [SqlIdentifier],
    catalog: &'cat CompletionCatalog,
    namespace: Option<&'cat EffectiveNamespace>,
    sources: Vec<Source<'cat>>,
    active: Option<Active<'cat>>,
    joined: bool,
}

impl<'cat> Parser<'_, 'cat> {
    fn parse_list(&mut self, depth: usize) -> Option<Row<'cat>> {
        let mut result = self.join_chain(depth)?;
        while self.take_symbol(",") {
            self.joined = true;
            result.append(self.join_chain(depth)?);
        }
        Some(result)
    }

    fn join_chain(&mut self, depth: usize) -> Option<Row<'cat>> {
        let mut left = self.source(depth)?;
        while let Some((natural, end)) = self.join_at(self.pos) {
            self.joined = true;
            self.pos = end;
            let right = self.source(depth)?;
            if natural {
                let names = shared_names(&left, &right);
                self.merge(&mut left, right, names, None);
            } else if self.take_word("using") {
                self.using(&mut left, right)?;
            } else {
                if self.take_word("on") {
                    let start = self.pos;
                    self.skip_condition();
                    if (start..=self.pos).contains(&self.caret) {
                        let mut scope = left.clone();
                        scope.append(right.clone());
                        self.active = Some(Active::On(scope));
                    }
                }
                left.append(right);
            }
        }
        Some(left)
    }

    fn source(&mut self, depth: usize) -> Option<Row<'cat>> {
        self.take_word("lateral");
        self.take_word("only");
        if symbol_at(self.tokens, self.pos) == Some("(") {
            if query_at(self.tokens, self.pos + 1) {
                self.pos = matching_paren(self.tokens, self.pos)? + 1;
                return Some(self.opaque_alias());
            }
            if depth == MAX_JOIN_DEPTH {
                return None;
            }
            self.pos += 1;
            let mut row = self.parse_list(depth + 1)?;
            self.take_symbol(")").then_some(())?;
            if let Some(alias) = self.alias() {
                rename(&mut row, &alias.names);
                row.visible_sources.clear();
                self.expose(&mut row, alias.name, None, true, None);
            }
            return Some(row);
        }

        let first = identifier_at(self.tokens, self.pos)?;
        self.pos += 1;
        let (schema, name) = if self.take_symbol(".") {
            let name = identifier_at(self.tokens, self.pos)?;
            self.pos += 1;
            (Some(first), name)
        } else {
            (None, first)
        };
        let function = symbol_at(self.tokens, self.pos) == Some("(");
        if function {
            self.pos = matching_paren(self.tokens, self.pos)? + 1;
            if self.take_word("with") {
                self.take_word("ordinality");
            }
        } else {
            self.take_symbol("*");
        }
        let alias = self.alias();
        if self.take_word("tablesample") {
            identifier_at(self.tokens, self.pos)?;
            self.pos += 1;
            if self.take_symbol(".") {
                identifier_at(self.tokens, self.pos)?;
                self.pos += 1;
            }
            self.skip_parenthesized()?;
            if self.take_word("repeatable") {
                self.skip_parenthesized()?;
            }
        }
        let relation = RelationRef {
            schema: schema.clone(),
            name: Some(name.clone()),
            alias: alias.as_ref().map(|alias| alias.name.clone()),
        };
        let binding = if function {
            RelationBinding::Unavailable
        } else {
            bind_relation(self.catalog, &relation, self.ctes, self.namespace)
        };
        let mut row = Row::default();
        let (schema, ambiguous) = match binding {
            RelationBinding::Bound(bound) => {
                row.complete = true;
                row.columns = bound
                    .relation
                    .columns
                    .iter()
                    .map(|column| Column {
                        name: Cow::Borrowed(&column.name),
                        data_type: Some(&column.data_type),
                        source: None,
                        selectable: bound
                            .selectable_columns
                            .is_none_or(|columns| columns.contains(&column.name)),
                    })
                    .collect();
                (Some(bound.relation.schema.clone()), None)
            }
            RelationBinding::Ambiguous(name) => (None, Some(name)),
            RelationBinding::Unavailable => {
                (schema.map(|name| name.canonical_name().into_owned()), None)
            }
        };
        let aliased = alias.is_some();
        let exposed = if let Some(alias) = alias {
            rename(&mut row, &alias.names);
            alias.name
        } else {
            name
        };
        self.expose(&mut row, exposed, schema, aliased, ambiguous);
        Some(row)
    }

    fn opaque_alias(&mut self) -> Row<'cat> {
        let mut row = Row::default();
        if let Some(alias) = self.alias() {
            self.expose(&mut row, alias.name, None, true, None);
        }
        row
    }

    fn expose(
        &mut self,
        row: &mut Row<'cat>,
        name: SqlIdentifier,
        schema: Option<String>,
        aliased: bool,
        ambiguous: Option<String>,
    ) {
        let index = self.sources.len();
        for column in &mut row.columns {
            column.source = Some(index);
        }
        let counts = counts(&row.columns);
        let mut columns: Vec<_> = row
            .columns
            .iter()
            .filter(|column| counts[column.name.as_ref()] == 1)
            .cloned()
            .collect();
        columns.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        self.sources.push(Source {
            name,
            schema,
            aliased,
            ambiguous,
            columns,
        });
        row.visible_sources.push(index);
    }

    fn alias(&mut self) -> Option<Alias> {
        let name = alias_after(self.tokens, self.pos)?;
        self.take_word("as");
        self.pos += 1;
        let names = if symbol_at(self.tokens, self.pos) == Some("(") {
            let start = self.pos;
            match self.names() {
                Some(names) => names.names.into_iter().map(|(_, name)| name).collect(),
                None => {
                    self.pos = matching_paren(self.tokens, start)? + 1;
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        Some(Alias { name, names })
    }

    fn using(&mut self, left: &mut Row<'cat>, right: Row<'cat>) -> Option<()> {
        let start = self.pos;
        let Some(list) = self.names() else {
            if symbol_at(self.tokens, start) == Some("(")
                && (start + 1..=matching_paren(self.tokens, start).unwrap_or(self.tokens.len()))
                    .contains(&self.caret)
            {
                self.active = Some(Active::Using(Vec::new()));
            }
            return None;
        };
        if (list.span.start..=list.span.end).contains(&self.caret) {
            let used: HashSet<_> = list
                .names
                .iter()
                .filter(|(index, _)| {
                    let token = self.tokens[*index];
                    token.end <= self.replacement.start || token.start >= self.replacement.end
                })
                .map(|(_, name)| name.canonical_name())
                .collect();
            let shared = shared_names(left, &right)
                .into_iter()
                .filter(|name| !used.contains(name.as_ref()))
                .filter(|name| selectable(left, name) && selectable(&right, name))
                .map(Column::merged)
                .collect();
            self.active = Some(Active::Using(shared));
        }
        if list.closed {
            let names = list
                .names
                .into_iter()
                .map(|(_, name)| Cow::Owned(name.canonical_name().into_owned()))
                .collect();
            let alias = if self.take_word("as") {
                let name = identifier_at(self.tokens, self.pos);
                self.pos += usize::from(name.is_some());
                name
            } else {
                None
            };
            self.merge(left, right, names, alias);
        } else {
            left.complete = false;
            left.append(right);
        }
        Some(())
    }

    fn names(&mut self) -> Option<Names> {
        self.take_symbol("(").then_some(())?;
        let start = self.pos;
        let mut names = Vec::new();
        while self.pos < self.tokens.len() && symbol_at(self.tokens, self.pos) != Some(")") {
            names.push((self.pos, identifier_at(self.tokens, self.pos)?));
            self.pos += 1;
            if !self.take_symbol(",") && symbol_at(self.tokens, self.pos) != Some(")") {
                if self.pos != self.tokens.len() {
                    return None;
                }
                break;
            }
        }
        let span = start..self.pos;
        let closed = self.take_symbol(")");
        Some(Names {
            span,
            names,
            closed,
        })
    }

    fn merge(
        &mut self,
        left: &mut Row<'cat>,
        right: Row<'cat>,
        names: Vec<Cow<'cat, str>>,
        alias: Option<SqlIdentifier>,
    ) {
        let allowed: HashSet<_> = shared_names(left, &right).into_iter().collect();
        let mut seen = HashSet::new();
        let valid = names
            .iter()
            .all(|name| allowed.contains(name) && seen.insert(name.clone()));
        if !valid {
            left.append(right);
            left.complete = false;
            return;
        }

        let merged_visibility: Vec<bool> = names
            .iter()
            .map(|name| selectable(left, name.as_ref()) && selectable(&right, name.as_ref()))
            .collect();
        left.append(right);
        left.columns.retain(|column| !seen.contains(&column.name));
        let mut merged = Row {
            columns: names
                .into_iter()
                .zip(merged_visibility)
                .map(|(name, visible)| Column::merged_with(name, visible))
                .collect(),
            visible_sources: Vec::new(),
            complete: true,
        };
        if let Some(name) = alias {
            self.expose(&mut merged, name, None, true, None);
        }
        // PostgreSQL places the joined columns first. Retain that order so
        // a surrounding table alias's positional column list renames correctly.
        merged.columns.append(&mut left.columns);
        left.columns = merged.columns;
        left.visible_sources.extend(merged.visible_sources);
    }

    fn join_at(&self, mut index: usize) -> Option<(bool, usize)> {
        let natural = word_is(self.tokens, index, "natural");
        index += usize::from(natural);
        if word_is_any(
            self.tokens,
            index,
            &["inner", "left", "right", "full", "cross"],
        ) {
            index += 1;
            index += usize::from(word_is(self.tokens, index, "outer"));
        }
        word_is(self.tokens, index, "join").then_some((natural, index + 1))
    }

    fn skip_condition(&mut self) {
        let mut depth = 0usize;
        while self.pos < self.tokens.len() {
            let symbol = symbol_at(self.tokens, self.pos);
            if depth == 0
                && (matches!(symbol, Some("," | ")"))
                    || self.join_at(self.pos).is_some()
                    || self.clause_end())
            {
                break;
            }
            match symbol {
                Some("(" | "[") => depth += 1,
                Some(")" | "]") => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.pos += 1;
        }
    }

    fn clause_end(&self) -> bool {
        word_is_any(
            self.tokens,
            self.pos,
            &[
                "where", "group", "having", "window", "order", "limit", "offset", "fetch", "for",
            ],
        )
    }

    fn take_word(&mut self, word: &str) -> bool {
        let found = word_is(self.tokens, self.pos, word);
        self.pos += usize::from(found);
        found
    }

    fn take_symbol(&mut self, symbol: &str) -> bool {
        let found = symbol_at(self.tokens, self.pos) == Some(symbol);
        self.pos += usize::from(found);
        found
    }

    fn skip_parenthesized(&mut self) -> Option<()> {
        (symbol_at(self.tokens, self.pos) == Some("(")).then_some(())?;
        self.pos = matching_paren(self.tokens, self.pos)? + 1;
        Some(())
    }
}

fn rename(row: &mut Row<'_>, names: &[SqlIdentifier]) {
    if row.complete && names.len() > row.columns.len() {
        row.complete = false;
    }
    for (column, alias) in row.columns.iter_mut().zip(names) {
        column.name = Cow::Owned(alias.canonical_name().into_owned());
    }
}

fn counts<'a>(columns: &'a [Column<'_>]) -> HashMap<&'a str, usize> {
    let mut counts = HashMap::new();
    for column in columns {
        *counts.entry(column.name.as_ref()).or_insert(0) += 1;
    }
    counts
}

fn shared_names<'a>(left: &Row<'a>, right: &Row<'a>) -> Vec<Cow<'a, str>> {
    if !left.complete || !right.complete {
        return Vec::new();
    }
    let left_counts = counts(&left.columns);
    let right_counts = counts(&right.columns);
    left.columns
        .iter()
        .filter(|column| {
            left_counts.get(column.name.as_ref()) == Some(&1)
                && right_counts.get(column.name.as_ref()) == Some(&1)
        })
        .map(|column| column.name.clone())
        .collect()
}

fn selectable(row: &Row<'_>, name: &str) -> bool {
    row.columns
        .iter()
        .find(|column| column.name.as_ref() == name)
        .is_some_and(|column| column.selectable)
}

fn qualified(
    row: &Row<'_>,
    sources: &[Source<'_>],
    qualifier: &ColumnQualifier,
) -> Option<(CompletionScope, Vec<Candidate>)> {
    let schema = qualifier.schema.as_ref().map(SqlIdentifier::canonical_name);
    let label = qualifier.label();
    let mut matched = row
        .visible_sources
        .iter()
        .map(|&index| &sources[index])
        .filter(|source| {
            source.name.matches(&qualifier.name)
                && schema.as_ref().is_none_or(|schema| {
                    !source.aliased && source.schema.as_deref() == Some(schema.as_ref())
                })
        });
    let source = matched.next()?;
    if matched.next().is_some() || source.ambiguous.is_some() {
        let scope = CompletionScope::AmbiguousRelation(source.ambiguous.clone().unwrap_or(label));
        return Some((scope, Vec::new()));
    }
    let candidates = source
        .columns
        .iter()
        .filter(|column| column.selectable)
        .map(|column| candidate(column, source.schema.as_deref(), Some(&label), None))
        .collect();
    Some((CompletionScope::QualifiedColumns(label), candidates))
}

fn unqualified(row: &Row<'_>, sources: &[Source<'_>]) -> (CompletionScope, Vec<Candidate>) {
    let counts = counts(&row.columns);
    let qualifiers = unique_qualifiers(row, sources);

    let mut candidates = Vec::new();
    for column in &row.columns {
        let source = column.source.map(|index| &sources[index]);
        let schema = source.and_then(|source| source.schema.as_deref());
        let label = source.map(|source| source.name.text.as_str());
        if column.selectable && row.complete && counts[column.name.as_ref()] == 1 {
            candidates.push(candidate(column, schema, label, None));
        } else if let Some(index) = column.source
            && column.selectable
            && let Some(path) = qualifiers.get(&index)
            && sources[index]
                .columns
                .binary_search_by(|choice| choice.name.cmp(&column.name))
                .is_ok()
        {
            candidates.push(candidate(column, schema, label, Some(path)));
        }
    }
    let ambiguous = row
        .visible_sources
        .iter()
        .find_map(|&index| sources[index].ambiguous.clone());
    let scope = match ambiguous {
        Some(name) => CompletionScope::AmbiguousRelation(name),
        None if candidates.is_empty() => CompletionScope::Mixed,
        None => CompletionScope::Columns,
    };
    candidates.extend(keyword_candidates());
    (scope, candidates)
}

fn unique_qualifiers(row: &Row<'_>, sources: &[Source<'_>]) -> HashMap<usize, String> {
    let mut bare_names = HashMap::new();
    let mut schema_names = HashMap::new();
    for &index in &row.visible_sources {
        let source = &sources[index];
        let name = source.name.canonical_name();
        *bare_names.entry(name.clone()).or_insert(0) += 1;
        if let Some(schema) = source.schema.as_deref().filter(|_| !source.aliased) {
            *schema_names.entry((schema, name)).or_insert(0) += 1;
        }
    }

    row.visible_sources
        .iter()
        .filter_map(|&index| {
            let source = &sources[index];
            let name = source.name.canonical_name();
            if bare_names[name.as_ref()] == 1 {
                return Some((index, quote_identifier(&name)));
            }
            let schema = source.schema.as_deref().filter(|_| !source.aliased)?;
            (schema_names.get(&(schema, name.clone())) == Some(&1)).then(|| {
                (
                    index,
                    format!("{}.{}", quote_identifier(schema), quote_identifier(&name)),
                )
            })
        })
        .collect()
}

fn candidate(
    column: &Column<'_>,
    schema: Option<&str>,
    source: Option<&str>,
    qualifier: Option<&str>,
) -> Candidate {
    let name = quote_identifier(&column.name);
    let insert_text = match qualifier {
        Some(qualifier) => format!("{qualifier}.{name}"),
        None => name,
    };
    Candidate {
        label: column.name.to_string(),
        insert_text,
        qualified: qualifier.is_some(),
        kind: CandidateKind::Column,
        schema: schema.map(str::to_owned),
        source: source.map(str::to_owned),
        detail: Some(column.data_type.unwrap_or("joined column").to_owned()),
    }
}
