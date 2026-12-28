//! Pure SQL completion semantics.
//!
//! This module deliberately knows nothing about a terminal, a database client,
//! or a clock. PostgreSQL metadata is reduced to [`CompletionCatalog`] by the
//! adapter, and this module turns that snapshot plus an editor buffer into
//! candidates. The same operation is therefore safe to use in the TUI and in
//! plain mode.

use crate::query::highlight::{self, TokenKind};
use crate::query::identifiers::{quote_identifier, unquoted_identifier_end};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

mod joins;

/// The maximum number of candidates drawn or printed at once.
pub const MAX_VISIBLE_CANDIDATES: usize = 12;

/// Maximum number of catalog objects (relations and functions) retained in one
/// completion snapshot before truncation is disclosed.
pub const MAX_CATALOG_OBJECTS: usize = 25_000;

/// Maximum number of relation columns retained in one completion snapshot
/// before truncation is disclosed.
pub const MAX_CATALOG_COLUMNS: usize = 100_000;

/// A PostgreSQL object represented in a catalogue snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CatalogObjectKind {
    /// An ordinary table.
    Table,
    /// A view.
    View,
    /// A materialized view.
    MaterializedView,
    /// A sequence.
    Sequence,
    /// A foreign table.
    ForeignTable,
    /// A partitioned table.
    PartitionedTable,
    /// A function or procedure.
    Function,
}

impl CatalogObjectKind {
    /// A stable word for the UI and plain output.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::View => "view",
            Self::MaterializedView => "materialized view",
            Self::Sequence => "sequence",
            Self::ForeignTable => "foreign table",
            Self::PartitionedTable => "partitioned table",
            Self::Function => "function",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::Table => 0,
            Self::PartitionedTable => 1,
            Self::View => 2,
            Self::MaterializedView => 3,
            Self::ForeignTable => 4,
            Self::Sequence => 5,
            Self::Function => 6,
        }
    }

    /// Builds an object kind from PostgreSQL's `pg_class.relkind` value.
    #[must_use]
    pub fn from_relkind(value: &str) -> Option<Self> {
        match value {
            "r" => Some(Self::Table),
            "v" => Some(Self::View),
            "m" => Some(Self::MaterializedView),
            "S" => Some(Self::Sequence),
            "f" => Some(Self::ForeignTable),
            "p" => Some(Self::PartitionedTable),
            _ => None,
        }
    }
}

/// One object in a completion catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogObject {
    /// What it is.
    pub kind: CatalogObjectKind,
    /// Schema containing the object.
    pub schema: String,
    /// Exact PostgreSQL object name.
    pub name: String,
    /// Whether the current role may read or execute it.
    pub readable: bool,
    /// Function return type or another short detail.
    pub detail: Option<String>,
}

/// One column in a relation held by the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogColumn {
    /// Exact PostgreSQL column name.
    pub name: String,
    /// PostgreSQL's formatted data type.
    pub data_type: String,
}

/// One relation and its columns in a completion catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogRelation {
    /// Schema containing the relation.
    pub schema: String,
    /// Exact PostgreSQL relation name.
    pub name: String,
    /// Columns in attribute order.
    pub columns: Vec<CatalogColumn>,
}

/// A read-only snapshot used for local completion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionCatalog {
    /// Schema-qualified objects, including functions.
    pub objects: Vec<CatalogObject>,
    /// Relations and their columns.
    pub relations: Vec<CatalogRelation>,
    /// Whether the snapshot hit [`MAX_CATALOG_OBJECTS`] or [`MAX_CATALOG_COLUMNS`]
    /// and is incomplete.
    pub truncated: bool,
}

/// Server-observed namespace winners for unqualified relation names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectiveNamespace {
    /// The server-declared search path before implicit namespaces are added.
    pub(crate) declared_path: String,
    /// Exact unqualified relation winners, with unavailable winners retained.
    pub(crate) relations: BTreeMap<String, Option<NamespaceRelation>>,
}

/// One authoritative relation winner and the columns visible to this role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamespaceRelation {
    pub(crate) relation: CatalogRelation,
    pub(crate) selectable_columns: BTreeSet<String>,
}

impl CompletionCatalog {
    /// Whether an exact catalogue schema name exists in this snapshot.
    #[must_use]
    pub fn has_schema(&self, name: &str) -> bool {
        self.objects.iter().any(|object| object.schema == name)
            || self
                .relations
                .iter()
                .any(|relation| relation.schema == name)
    }

    /// Finds a relation by schema and name using SQL's bare-name comparison.
    #[must_use]
    pub fn relation(&self, schema: Option<&str>, name: &str) -> Option<&CatalogRelation> {
        self.relations.iter().find(|relation| {
            schema.is_none_or(|schema| same_identifier(&relation.schema, schema))
                && same_identifier(&relation.name, name)
        })
    }

    /// Returns all relations matching a relation name when no schema was given.
    #[must_use]
    pub fn relations_named(&self, name: &str) -> Vec<&CatalogRelation> {
        self.relations
            .iter()
            .filter(|relation| same_identifier(&relation.name, name))
            .collect()
    }
}

/// The semantic group a completion menu is answering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionScope {
    /// SQL words such as SELECT and WHERE.
    Keywords,
    /// Relations and other objects usable after FROM or JOIN.
    Relations,
    /// Columns available in the current expression scope.
    Columns,
    /// Objects restricted to one schema.
    Schema(String),
    /// Columns restricted to one relation or alias.
    QualifiedColumns(String),
    /// Shared column names available in a join's USING list.
    JoinUsing,
    /// A bare relation name identifies more than one schema in the snapshot.
    AmbiguousRelation(String),
    /// Both useful SQL words and context objects are relevant.
    Mixed,
    /// Local psql backslash command names.
    PsqlCommands,
}

impl CompletionScope {
    /// Human-readable context for a menu heading or plain output.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Keywords => "SQL keywords".to_owned(),
            Self::Relations => "tables, views, and functions".to_owned(),
            Self::Columns => "columns in scope".to_owned(),
            Self::Schema(schema) => format!("objects in schema {schema}"),
            Self::QualifiedColumns(name) => format!("columns from {name}"),
            Self::JoinUsing => "shared columns for USING".to_owned(),
            Self::AmbiguousRelation(name) => format!("qualify {name} with its schema"),
            Self::Mixed => "SQL keywords and objects".to_owned(),
            Self::PsqlCommands => "psql commands".to_owned(),
        }
    }
}

/// The kind of one completion candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CandidateKind {
    /// A SQL keyword.
    Keyword,
    /// A common table expression declared in this statement.
    Cte,
    /// A relation column.
    Column,
    /// A catalogue object kind.
    Object(CatalogObjectKind),
    /// A local psql backslash command.
    PsqlCommand,
}

impl CandidateKind {
    /// A stable word for the UI and plain output.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Keyword => "keyword",
            Self::Cte => "CTE",
            Self::Column => "column",
            Self::Object(kind) => kind.label(),
            Self::PsqlCommand => "psql command",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::Cte => 0,
            Self::Column => 1,
            Self::Object(kind) => 2 + kind.rank(),
            Self::Keyword => 20,
            Self::PsqlCommand => 21,
        }
    }
}

/// One insertion candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The name or keyword shown to the user.
    pub label: String,
    /// Text inserted on acceptance.
    pub insert_text: String,
    /// The insertion identifies a column's source with a qualifier.
    pub qualified: bool,
    /// What kind of thing it is.
    pub kind: CandidateKind,
    /// Source schema, when there is one.
    pub schema: Option<String>,
    /// Relation source for a column, when there is one.
    pub source: Option<String>,
    /// Type, return value, or permission detail.
    pub detail: Option<String>,
}

impl Candidate {
    /// Label for selection and confirmation. Source-qualified choices show the inserted SQL.
    #[must_use]
    pub fn display_label(&self) -> &str {
        if self.qualified {
            &self.insert_text
        } else {
            &self.label
        }
    }

    /// Whether this candidate is an exact name match for a plain-mode choice.
    #[must_use]
    pub fn exact_name(&self, name: &str) -> bool {
        self.label == name || self.label.eq_ignore_ascii_case(name)
    }

    /// A stable, all-words detail line for plain mode.
    #[must_use]
    pub fn plain_detail(&self) -> String {
        let mut parts = vec![self.kind.label().to_owned()];
        if let Some(schema) = &self.schema {
            parts.push(format!("schema {schema}"));
        }
        if let Some(source) = &self.source {
            parts.push(format!("from {source}"));
        }
        if let Some(detail) = &self.detail {
            parts.push(detail.clone());
        }
        parts.join(", ")
    }
}

/// The pure answer to a completion request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionResult {
    /// The exact range to replace on acceptance.
    pub replacement: Range<usize>,
    /// The word the user has typed so far.
    pub prefix: String,
    /// The semantic context of the list.
    pub scope: CompletionScope,
    /// Selectable candidates. SQL matches are capped at [`MAX_VISIBLE_CANDIDATES`].
    pub candidates: Vec<Candidate>,
    /// Candidates matching the prefix before the visible bound.
    pub matching_count: usize,
    /// Candidates available in the context before prefix filtering.
    pub total_count: usize,
}

/// Computes completion from the current SQL buffer and cursor.
///
/// `catalog` is optional because keywords remain useful while the metadata
/// snapshot is loading or unavailable. The caller supplies the honest status
/// wording for those cases; this function never turns a missing catalogue into
/// a claim that the database has no objects.
#[must_use]
pub fn complete(sql: &str, cursor: usize, catalog: Option<&CompletionCatalog>) -> CompletionResult {
    complete_with_prefix(sql, cursor, catalog, None)
}

/// Computes completion with an optional explicit prefix override.
///
/// Plain mode has no cursor editing, so `\\complete ord` can ask for the same
/// context with a supplied prefix while the TUI always uses the bytes before
/// its cursor. The replacement range remains the analyzer's range either way.
#[must_use]
pub fn complete_with_prefix(
    sql: &str,
    cursor: usize,
    catalog: Option<&CompletionCatalog>,
    prefix_override: Option<&str>,
) -> CompletionResult {
    complete_from_snapshot(sql, cursor, catalog, prefix_override, None)
}

/// Computes completion using server-observed winners for unqualified names.
#[must_use]
pub(crate) fn complete_with_namespace(
    sql: &str,
    cursor: usize,
    catalog: Option<&CompletionCatalog>,
    prefix_override: Option<&str>,
    namespace: Option<&EffectiveNamespace>,
) -> CompletionResult {
    const PENDING: EffectiveNamespace = EffectiveNamespace {
        declared_path: String::new(),
        relations: std::collections::BTreeMap::new(),
    };
    complete_from_snapshot(
        sql,
        cursor,
        catalog,
        prefix_override,
        Some(namespace.unwrap_or(&PENDING)),
    )
}

fn complete_from_snapshot(
    sql: &str,
    cursor: usize,
    catalog: Option<&CompletionCatalog>,
    prefix_override: Option<&str>,
    namespace: Option<&EffectiveNamespace>,
) -> CompletionResult {
    let (context, lexemes) = analyze_context(sql, cursor);
    if context.in_literal_or_comment {
        return CompletionResult {
            replacement: context.replacement,
            prefix: context.prefix,
            scope: CompletionScope::Keywords,
            candidates: Vec::new(),
            matching_count: 0,
            total_count: 0,
        };
    }

    let before_end = lexemes.partition_point(|lexeme| lexeme.end <= context.replacement.start);
    let statement_start = lexemes[..before_end]
        .iter()
        .rposition(|lexeme| lexeme.kind == LexemeKind::Symbol && lexeme.text == ";")
        .map_or(0, |index| index + 1);
    let statement_end = lexemes[before_end..]
        .iter()
        .position(|lexeme| lexeme.kind == LexemeKind::Symbol && lexeme.text == ";")
        .map_or(lexemes.len(), |index| before_end + index);
    let statement: Vec<_> = lexemes[statement_start..statement_end]
        .iter()
        .filter(|lexeme| !is_comment(lexeme))
        .collect();
    let caret = statement.partition_point(|lexeme| lexeme.end <= context.replacement.start);
    let before = &statement[..caret];
    let ctes = cte_names(before);
    let joined = catalog.and_then(|catalog| {
        joins::candidates(
            &statement,
            caret,
            &context.replacement,
            &ctes,
            catalog,
            namespace,
        )
    });
    let (scope, mut candidates) = joined.unwrap_or_else(|| {
        let refs = relation_refs(before);
        candidates_for_context(before, &refs, &ctes, catalog, namespace)
    });

    let display_prefix = prefix_override.map_or_else(|| context.prefix.clone(), ToOwned::to_owned);
    let total_count = candidates.len();
    candidates
        .retain(|candidate| starts_with_ascii_case_insensitive(&candidate.label, &display_prefix));
    candidates.sort_by(|left, right| compare_candidates(left, right, &display_prefix));
    let matching_count = candidates.len();
    candidates.truncate(MAX_VISIBLE_CANDIDATES);

    CompletionResult {
        replacement: context.replacement,
        prefix: display_prefix,
        scope,
        candidates,
        matching_count,
        total_count,
    }
}

/// Applies a UTF-8-safe replacement to a string.
///
/// Editor and plain mode both call this operation so acceptance has one range
/// validation rule. A false result means the range was invalid or already held
/// the replacement and the caller must not create an undo step or claim success.
pub fn replace_range(text: &mut String, range: Range<usize>, replacement: &str) -> bool {
    if range.start > range.end
        || range.end > text.len()
        || !text.is_char_boundary(range.start)
        || !text.is_char_boundary(range.end)
        || &text[range.clone()] == replacement
    {
        return false;
    }
    text.replace_range(range, replacement);
    true
}

/// The lexical/context portion of a completion request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionContext {
    /// Cursor at a valid UTF-8 boundary.
    pub cursor: usize,
    /// Exact word or partial quoted identifier range.
    pub replacement: Range<usize>,
    /// User-entered prefix without the opening quote.
    pub prefix: String,
    /// True when the cursor is in a protected SQL region.
    pub in_literal_or_comment: bool,
}

/// Finds the current replacement range and rejects strings/comments.
#[must_use]
pub fn context(sql: &str, cursor: usize) -> CompletionContext {
    analyze_context(sql, cursor).0
}

fn analyze_context(sql: &str, cursor: usize) -> (CompletionContext, Vec<Lexeme<'_>>) {
    let cursor = clamp_cursor(sql, cursor);
    let syntax = highlight::tokens(sql);
    let protected = syntax.iter().any(|token| {
        matches!(token.kind, TokenKind::Literal | TokenKind::Comment)
            && ((cursor > token.start && cursor <= token.end)
                || (cursor == token.start && token.start < sql.len()))
    });

    let lexemes = lexemes_from_tokens(sql, &syntax);
    let current = lexemes.iter().find(|lexeme| {
        matches!(lexeme.kind, LexemeKind::Word | LexemeKind::Quoted)
            && ((lexeme.start < cursor && cursor < lexeme.end) || lexeme.end == cursor)
    });

    let (replacement, prefix) = match current {
        Some(lexeme) if lexeme.kind == LexemeKind::Quoted => {
            let raw = &sql[lexeme.start..cursor];
            (lexeme.start..lexeme.end, unquote_identifier(raw))
        }
        Some(lexeme) => (
            lexeme.start..lexeme.end,
            sql[lexeme.start..cursor].to_owned(),
        ),
        None => (cursor..cursor, String::new()),
    };

    (
        CompletionContext {
            cursor,
            replacement,
            prefix,
            in_literal_or_comment: protected,
        },
        lexemes,
    )
}

// ---------------------------------------------------------------------------
// Context extraction

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LexemeKind {
    Word,
    Quoted,
    Symbol,
    Protected,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Lexeme<'a> {
    start: usize,
    end: usize,
    kind: LexemeKind,
    text: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SqlIdentifier {
    text: String,
    quoted: bool,
}

impl SqlIdentifier {
    fn canonical_name(&self) -> Cow<'_, str> {
        if self.quoted || !self.text.bytes().any(|byte| byte.is_ascii_uppercase()) {
            Cow::Borrowed(&self.text)
        } else {
            Cow::Owned(self.text.to_ascii_lowercase())
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.canonical_name() == other.canonical_name()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RelationRef {
    schema: Option<SqlIdentifier>,
    name: Option<SqlIdentifier>,
    alias: Option<SqlIdentifier>,
}

struct ColumnQualifier {
    schema: Option<SqlIdentifier>,
    name: SqlIdentifier,
    start: usize,
}

impl ColumnQualifier {
    fn label(&self) -> String {
        match &self.schema {
            Some(schema) => format!("{}.{}", schema.text, self.name.text),
            None => self.name.text.clone(),
        }
    }
}

fn lexemes_from_tokens<'a>(sql: &'a str, syntax: &[highlight::Token]) -> Vec<Lexeme<'a>> {
    let bytes = sql.as_bytes();
    let mut result = Vec::new();
    let mut token_index = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        while token_index < syntax.len() && syntax[token_index].end <= i {
            token_index += 1;
        }
        // The name of a `:name` is read by itself: after the colon of a slice
        // such as `a[1:n]` it is a column.
        if let Some(token) = syntax
            .get(token_index)
            .filter(|token| token.start == i && bytes[i] != b':')
        {
            let kind = match token.kind {
                TokenKind::Literal | TokenKind::Comment => LexemeKind::Protected,
                TokenKind::Identifier if !sql[token.start..token.end].starts_with('$') => {
                    LexemeKind::Quoted
                }
                TokenKind::Keyword => LexemeKind::Word,
                _ => LexemeKind::Other,
            };
            result.push(Lexeme {
                start: token.start,
                end: token.end,
                kind,
                text: &sql[token.start..token.end],
            });
            i = token.end.max(i + 1);
            continue;
        }

        let byte = bytes[i];
        if byte.is_ascii_whitespace() {
            i += 1;
        } else if highlight::is_word_start(byte) {
            let end = unquoted_identifier_end(bytes, i);
            result.push(Lexeme {
                start: i,
                end,
                kind: LexemeKind::Word,
                text: &sql[i..end],
            });
            i = end;
        } else if byte.is_ascii_punctuation() || byte == b'\x7f' {
            result.push(Lexeme {
                start: i,
                end: i + 1,
                kind: LexemeKind::Symbol,
                text: &sql[i..i + 1],
            });
            i += 1;
        } else {
            let end = sql[i..]
                .char_indices()
                .nth(1)
                .map_or(sql.len(), |(offset, _)| i + offset);
            result.push(Lexeme {
                start: i,
                end,
                kind: LexemeKind::Other,
                text: &sql[i..end],
            });
            i = end;
        }
    }
    result
}

fn relation_refs(lexemes: &[&Lexeme<'_>]) -> Vec<RelationRef> {
    let mut refs = Vec::new();
    let mut resume_at = 0;
    for (index, lexeme) in lexemes.iter().enumerate() {
        if index < resume_at {
            continue;
        }
        // A completed subquery's internal names are no longer in scope. The
        // enclosing FROM or JOIN can still bind its alias independently.
        if symbol_at(lexemes, index) == Some("(")
            && word_at(lexemes, index + 1).is_some_and(is_query_start_keyword)
            && let Some(close) = matching_paren(lexemes, index)
        {
            resume_at = close + 1;
            continue;
        }
        if lexeme.kind != LexemeKind::Word || !is_relation_keyword(lexeme.text) {
            continue;
        }
        let mut cursor = index + 1;
        if word_at(lexemes, cursor).is_some_and(|word| word.eq_ignore_ascii_case("lateral")) {
            cursor += 1;
        }
        if symbol_at(lexemes, cursor) == Some("(") {
            if let Some(close) = matching_paren(lexemes, cursor) {
                let alias = alias_after(lexemes, close + 1);
                refs.push(RelationRef {
                    schema: None,
                    name: None,
                    alias,
                });
            }
            continue;
        }
        let Some(first) = identifier_at(lexemes, cursor) else {
            continue;
        };
        cursor += 1;
        let (schema, name) = if symbol_at(lexemes, cursor) == Some(".") {
            if let Some(second) = identifier_at(lexemes, cursor + 1) {
                cursor += 2;
                (Some(first), second)
            } else {
                (None, first)
            }
        } else {
            (None, first)
        };
        let alias = alias_after(lexemes, cursor);
        refs.push(RelationRef {
            schema,
            name: Some(name),
            alias,
        });
    }
    refs
}

fn alias_after(lexemes: &[&Lexeme<'_>], mut index: usize) -> Option<SqlIdentifier> {
    if word_at(lexemes, index).is_some_and(|word| word.eq_ignore_ascii_case("as")) {
        index += 1;
    }
    identifier_at(lexemes, index).filter(|identifier| {
        identifier.quoted
            || (!highlight::is_keyword(&identifier.text)
                && !identifier.text.eq_ignore_ascii_case("natural")
                && !identifier.text.eq_ignore_ascii_case("tablesample"))
    })
}

fn cte_names(lexemes: &[&Lexeme<'_>]) -> Vec<SqlIdentifier> {
    let Some(with) = first_active_with(lexemes) else {
        return Vec::new();
    };
    let mut index = with + 1;
    let recursive =
        word_at(lexemes, index).is_some_and(|word| word.eq_ignore_ascii_case("recursive"));
    if recursive {
        index += 1;
    }
    let mut names = Vec::new();
    while let Some(name) = identifier_at(lexemes, index) {
        let mut after_name = index + 1;
        if symbol_at(lexemes, after_name) == Some("(") {
            let Some(close) = matching_paren(lexemes, after_name) else {
                break;
            };
            after_name = close + 1;
        }
        if !word_at(lexemes, after_name).is_some_and(|word| word.eq_ignore_ascii_case("as")) {
            break;
        }
        let Some(open) = (after_name + 1..lexemes.len())
            .find(|candidate| symbol_at(lexemes, *candidate) == Some("("))
        else {
            break;
        };
        let close = matching_paren(lexemes, open);
        if recursive || close.is_some() {
            names.push(name);
        }
        let Some(close) = close else {
            break;
        };
        if symbol_at(lexemes, close + 1) != Some(",") {
            break;
        }
        index = close + 2;
    }
    names
}

fn first_active_with(lexemes: &[&Lexeme<'_>]) -> Option<usize> {
    let mut with = None;
    let mut outer = Vec::new();
    for (index, lexeme) in lexemes.iter().enumerate() {
        match (lexeme.kind, lexeme.text) {
            (LexemeKind::Symbol, "(") => outer.push(with),
            (LexemeKind::Symbol, ")") => {
                if let Some(previous) = outer.pop() {
                    with = previous;
                }
            }
            (LexemeKind::Word, word) if with.is_none() && word.eq_ignore_ascii_case("with") => {
                with = Some(index);
            }
            _ => {}
        }
    }
    with
}

fn candidates_for_context(
    before: &[&Lexeme<'_>],
    refs: &[RelationRef],
    ctes: &[SqlIdentifier],
    catalog: Option<&CompletionCatalog>,
    namespace: Option<&EffectiveNamespace>,
) -> (CompletionScope, Vec<Candidate>) {
    if let Some(qualifier) = qualifier_before(before) {
        let relation_position = qualifier_in_relation_position(&before[..qualifier.start]);
        return candidates_for_qualifier(
            qualifier,
            relation_position,
            refs,
            ctes,
            catalog,
            namespace,
        );
    }

    let relation_position = last_context_keyword(before).is_some_and(is_relation_keyword);

    if relation_position {
        let mut candidates = catalog.map_or_else(Vec::new, relation_objects);
        candidates.extend(ctes.iter().map(|name| Candidate {
            label: name.text.clone(),
            insert_text: quote_identifier(&name.canonical_name()),
            qualified: false,
            kind: CandidateKind::Cte,
            schema: None,
            source: None,
            detail: Some("defined in this statement".to_owned()),
        }));
        // Relation positions benefit from the same discoverability as every
        // other position, but keywords sort after actual objects.
        candidates.extend(keyword_candidates());
        return (CompletionScope::Relations, candidates);
    }

    let mut candidates = Vec::new();
    let mut ambiguous = None;
    if let Some(catalog) = catalog {
        for relation_ref in refs {
            match bind_relation(catalog, relation_ref, ctes, namespace) {
                RelationBinding::Bound(bound) => {
                    let source = relation_ref
                        .alias
                        .as_ref()
                        .or(relation_ref.name.as_ref())
                        .map_or(bound.relation.name.as_str(), |name| name.text.as_str());
                    candidates.extend(columns_for_relation(&bound, source));
                }
                RelationBinding::Ambiguous(name) => {
                    ambiguous.get_or_insert(name);
                }
                RelationBinding::Unavailable => {}
            }
        }
    }
    let scope = match ambiguous {
        Some(name) => CompletionScope::AmbiguousRelation(name),
        None if candidates.is_empty() => CompletionScope::Mixed,
        None => CompletionScope::Columns,
    };
    candidates.extend(keyword_candidates());
    (scope, candidates)
}

fn candidates_for_qualifier(
    qualifier: ColumnQualifier,
    relation_position: bool,
    refs: &[RelationRef],
    ctes: &[SqlIdentifier],
    catalog: Option<&CompletionCatalog>,
    namespace: Option<&EffectiveNamespace>,
) -> (CompletionScope, Vec<Candidate>) {
    let label = qualifier.label();
    let scope = CompletionScope::QualifiedColumns(label.clone());
    if !relation_position {
        match (relation_for_qualifier(refs, &qualifier), catalog) {
            (QualifierMatch::Ambiguous, _) => {
                let name = qualifier.name.canonical_name().into_owned();
                return (CompletionScope::AmbiguousRelation(name), Vec::new());
            }
            (QualifierMatch::Relation(relation), Some(catalog)) => {
                return match bind_relation(catalog, relation, ctes, namespace) {
                    RelationBinding::Bound(bound)
                        if qualifier.schema.as_ref().is_none_or(|schema| {
                            bound.relation.schema == schema.canonical_name().as_ref()
                        }) =>
                    {
                        (scope, columns_for_relation(&bound, &label))
                    }
                    RelationBinding::Ambiguous(name) => {
                        (CompletionScope::AmbiguousRelation(name), Vec::new())
                    }
                    _ => (scope, Vec::new()),
                };
            }
            _ => {}
        }
    }
    if let Some(catalog) = catalog
        && (relation_position || qualifier.schema.is_none())
    {
        let schema = qualifier.name.canonical_name();
        if catalog.has_schema(&schema) {
            let candidates = objects_in_schema(catalog, &schema);
            return (CompletionScope::Schema(qualifier.name.text), candidates);
        }
    }
    (scope, Vec::new())
}

fn qualifier_before(before: &[&Lexeme<'_>]) -> Option<ColumnQualifier> {
    let (name, index) = identifier_before_dot(before)?;
    let (schema, start) = match identifier_before_dot(&before[..index]) {
        Some((schema, start)) => (Some(schema), start),
        None => (None, index),
    };
    Some(ColumnQualifier {
        schema,
        name,
        start,
    })
}

fn identifier_before_dot(lexemes: &[&Lexeme<'_>]) -> Option<(SqlIdentifier, usize)> {
    let dot = lexemes.len().checked_sub(1)?;
    if symbol_at(lexemes, dot) != Some(".") {
        return None;
    }
    let index = dot.checked_sub(1)?;
    identifier_at(lexemes, index).map(|name| (name, index))
}

fn qualifier_in_relation_position(before: &[&Lexeme<'_>]) -> bool {
    let mut preceding = before.iter().enumerate().rev();
    let position = match preceding.next() {
        Some((_, lexeme))
            if lexeme.kind == LexemeKind::Word
                && (lexeme.text.eq_ignore_ascii_case("lateral")
                    || lexeme.text.eq_ignore_ascii_case("only")) =>
        {
            preceding.next()
        }
        Some((_, lexeme)) if lexeme.kind == LexemeKind::Symbol && lexeme.text == "(" => {
            if !preceding.next().is_some_and(|(_, lexeme)| {
                lexeme.kind == LexemeKind::Word && lexeme.text.eq_ignore_ascii_case("only")
            }) {
                return false;
            }
            preceding.next()
        }
        position => position,
    };

    position.is_some_and(|(index, lexeme)| match lexeme.kind {
        LexemeKind::Word => is_relation_keyword(lexeme.text),
        LexemeKind::Symbol if lexeme.text == "," => comma_in_from_list(&before[..index]),
        _ => false,
    })
}

/// A comma separates relation names only in a FROM list at its own nesting
/// level. Expression commas inside function calls or brackets stay local.
fn comma_in_from_list(before: &[&Lexeme<'_>]) -> bool {
    let mut nested = 0;
    for lexeme in before.iter().rev() {
        match (lexeme.kind, lexeme.text) {
            (LexemeKind::Symbol, ")" | "]") => nested += 1,
            (LexemeKind::Symbol, "(" | "[") if nested == 0 => return false,
            (LexemeKind::Symbol, "(" | "[") => nested -= 1,
            (LexemeKind::Word, word) if nested == 0 => {
                if word.eq_ignore_ascii_case("from") {
                    return true;
                }
                if is_from_list_terminator(word) {
                    return false;
                }
            }
            _ => {}
        }
    }
    false
}

enum QualifierMatch<'a> {
    Relation(&'a RelationRef),
    Ambiguous,
    Missing,
}

fn relation_for_qualifier<'a>(
    refs: &'a [RelationRef],
    qualifier: &ColumnQualifier,
) -> QualifierMatch<'a> {
    if let Some(schema) = &qualifier.schema {
        let mut unaliased = refs.iter().rev().filter(|relation| {
            relation.alias.is_none()
                && relation
                    .name
                    .as_ref()
                    .is_some_and(|name| name.matches(&qualifier.name))
        });
        return unaliased
            .clone()
            .find(|relation| {
                relation
                    .schema
                    .as_ref()
                    .is_some_and(|declared| declared.matches(schema))
            })
            .or_else(|| unaliased.find(|relation| relation.schema.is_none()))
            .map_or(QualifierMatch::Missing, QualifierMatch::Relation);
    }
    let mut matching = refs.iter().rev().filter(|relation| {
        relation
            .alias
            .as_ref()
            .or(relation.name.as_ref())
            .is_some_and(|name| name.matches(&qualifier.name))
    });
    let Some(relation) = matching.next() else {
        return QualifierMatch::Missing;
    };
    if relation.alias.is_none() && matching.any(|candidate| candidate.alias.is_none()) {
        return QualifierMatch::Ambiguous;
    }
    QualifierMatch::Relation(relation)
}

struct BoundRelation<'a> {
    relation: &'a CatalogRelation,
    selectable_columns: Option<&'a BTreeSet<String>>,
}

enum RelationBinding<'a> {
    Bound(BoundRelation<'a>),
    Ambiguous(String),
    Unavailable,
}

fn bind_relation<'a>(
    catalog: &'a CompletionCatalog,
    relation: &RelationRef,
    ctes: &[SqlIdentifier],
    namespace: Option<&'a EffectiveNamespace>,
) -> RelationBinding<'a> {
    let Some(name) = &relation.name else {
        return RelationBinding::Unavailable;
    };
    if relation.schema.is_none() && ctes.iter().any(|cte| cte.matches(name)) {
        return RelationBinding::Unavailable;
    }

    let name = name.canonical_name();
    if relation.schema.is_none()
        && let Some(namespace) = namespace
    {
        return match namespace.relations.get(name.as_ref()) {
            Some(Some(winner)) if winner.relation.name == name.as_ref() => {
                RelationBinding::Bound(BoundRelation {
                    relation: &winner.relation,
                    selectable_columns: Some(&winner.selectable_columns),
                })
            }
            Some(_) => RelationBinding::Unavailable,
            None => RelationBinding::Ambiguous(name.into_owned()),
        };
    }
    let mut relations = catalog
        .relations
        .iter()
        .filter(|relation| relation.name == name.as_ref());
    if let Some(schema) = &relation.schema {
        let schema = schema.canonical_name();
        return relations
            .find(|relation| relation.schema == schema.as_ref())
            .map_or(RelationBinding::Unavailable, |relation| {
                RelationBinding::Bound(BoundRelation {
                    relation,
                    selectable_columns: None,
                })
            });
    }

    // The object list can reveal a competing identity even when it has no
    // column rows or this role cannot read it.
    let first_relation = relations.next();
    let mut schemas = first_relation
        .into_iter()
        .chain(relations)
        .map(|relation| relation.schema.as_str())
        .chain(catalog.objects.iter().filter_map(|object| {
            (object.kind != CatalogObjectKind::Function && object.name == name.as_ref())
                .then_some(object.schema.as_str())
        }));
    if let Some(first_schema) = schemas.next()
        && schemas.any(|schema| schema != first_schema)
    {
        return RelationBinding::Ambiguous(name.to_string());
    }
    first_relation.map_or(RelationBinding::Unavailable, |relation| {
        RelationBinding::Bound(BoundRelation {
            relation,
            selectable_columns: None,
        })
    })
}

fn objects_in_schema(catalog: &CompletionCatalog, schema: &str) -> Vec<Candidate> {
    catalog
        .objects
        .iter()
        .filter(|object| object.schema == schema)
        .map(|object| object_candidate(object, false))
        .collect()
}

fn relation_objects(catalog: &CompletionCatalog) -> Vec<Candidate> {
    catalog
        .objects
        .iter()
        .filter(|object| object.kind != CatalogObjectKind::Function || object.readable)
        .map(|object| object_candidate(object, true))
        .collect()
}

fn object_candidate(object: &CatalogObject, include_schema: bool) -> Candidate {
    let name = quote_identifier(&object.name);
    let insert_text = if include_schema {
        format!("{}.{name}", quote_identifier(&object.schema))
    } else {
        name
    };
    Candidate {
        label: object.name.clone(),
        insert_text,
        qualified: false,
        kind: CandidateKind::Object(object.kind),
        schema: Some(object.schema.clone()),
        source: None,
        detail: if object.readable {
            object.detail.clone()
        } else {
            Some("not readable by this role".to_owned())
        },
    }
}

fn columns_for_relation(bound: &BoundRelation<'_>, source: &str) -> Vec<Candidate> {
    bound
        .relation
        .columns
        .iter()
        .filter_map(|column| {
            if bound
                .selectable_columns
                .is_some_and(|columns| !columns.contains(&column.name))
            {
                return None;
            }
            Some(Candidate {
                label: column.name.clone(),
                insert_text: quote_identifier(&column.name),
                qualified: false,
                kind: CandidateKind::Column,
                schema: Some(bound.relation.schema.clone()),
                source: Some(source.to_owned()),
                detail: Some(column.data_type.clone()),
            })
        })
        .collect()
}

fn keyword_candidates() -> Vec<Candidate> {
    highlight::KEYWORDS
        .iter()
        .map(|word| Candidate {
            label: word.to_ascii_uppercase(),
            insert_text: word.to_ascii_uppercase(),
            qualified: false,
            kind: CandidateKind::Keyword,
            schema: None,
            source: None,
            detail: None,
        })
        .collect()
}

fn compare_candidates(left: &Candidate, right: &Candidate, prefix: &str) -> Ordering {
    let left_exact = usize::from(!left.label.eq_ignore_ascii_case(prefix));
    let right_exact = usize::from(!right.label.eq_ignore_ascii_case(prefix));
    left_exact
        .cmp(&right_exact)
        .then_with(|| left.kind.rank().cmp(&right.kind.rank()))
        .then_with(|| cmp_ascii_case_insensitive(&left.label, &right.label))
        .then_with(|| left.schema.cmp(&right.schema))
        .then_with(|| left.source.cmp(&right.source))
}

fn last_context_keyword<'a>(before: &[&Lexeme<'a>]) -> Option<&'a str> {
    before.iter().rev().find_map(|lexeme| {
        (lexeme.kind == LexemeKind::Word
            && (highlight::is_keyword(lexeme.text) || is_relation_keyword(lexeme.text)))
        .then_some(lexeme.text)
    })
}

fn matching_paren(lexemes: &[&Lexeme<'_>], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in open..lexemes.len() {
        match symbol_at(lexemes, index) {
            Some("(") => depth += 1,
            Some(")") => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn identifier_at(lexemes: &[&Lexeme<'_>], index: usize) -> Option<SqlIdentifier> {
    let lexeme = *lexemes.get(index)?;
    matches!(lexeme.kind, LexemeKind::Word | LexemeKind::Quoted).then(|| SqlIdentifier {
        text: unquote_identifier(lexeme.text),
        quoted: lexeme.kind == LexemeKind::Quoted,
    })
}

fn is_comment(lexeme: &Lexeme<'_>) -> bool {
    lexeme.kind == LexemeKind::Protected
        && (lexeme.text.starts_with("--") || lexeme.text.starts_with("/*"))
}

fn word_at<'a>(lexemes: &[&Lexeme<'a>], index: usize) -> Option<&'a str> {
    let lexeme = *lexemes.get(index)?;
    (lexeme.kind == LexemeKind::Word).then_some(lexeme.text)
}

fn symbol_at<'a>(lexemes: &[&Lexeme<'a>], index: usize) -> Option<&'a str> {
    let lexeme = *lexemes.get(index)?;
    (lexeme.kind == LexemeKind::Symbol).then_some(lexeme.text)
}

fn is_relation_keyword(word: &str) -> bool {
    word.eq_ignore_ascii_case("from")
        || word.eq_ignore_ascii_case("join")
        || word.eq_ignore_ascii_case("update")
        || word.eq_ignore_ascii_case("into")
        || word.eq_ignore_ascii_case("references")
}

fn is_query_start_keyword(word: &str) -> bool {
    word.eq_ignore_ascii_case("select")
        || word.eq_ignore_ascii_case("with")
        || word.eq_ignore_ascii_case("values")
        || word.eq_ignore_ascii_case("table")
}

fn is_from_list_terminator(word: &str) -> bool {
    word.eq_ignore_ascii_case("select")
        || word.eq_ignore_ascii_case("where")
        || word.eq_ignore_ascii_case("group")
        || word.eq_ignore_ascii_case("having")
        || word.eq_ignore_ascii_case("window")
        || word.eq_ignore_ascii_case("order")
        || word.eq_ignore_ascii_case("limit")
        || word.eq_ignore_ascii_case("offset")
        || word.eq_ignore_ascii_case("fetch")
        || word.eq_ignore_ascii_case("for")
        || word.eq_ignore_ascii_case("union")
        || word.eq_ignore_ascii_case("intersect")
        || word.eq_ignore_ascii_case("except")
        || word.eq_ignore_ascii_case("set")
        || word.eq_ignore_ascii_case("values")
        || word.eq_ignore_ascii_case("returning")
}

fn starts_with_ascii_case_insensitive(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text
            .as_bytes()
            .iter()
            .zip(prefix.as_bytes())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn cmp_ascii_case_insensitive(left: &str, right: &str) -> Ordering {
    left.bytes()
        .map(|b| b.to_ascii_lowercase())
        .cmp(right.bytes().map(|b| b.to_ascii_lowercase()))
}

fn unquote_identifier(value: &str) -> String {
    let Some(inner) = value.strip_prefix('"') else {
        return value.to_owned();
    };
    let mut chars = inner.chars().peekable();
    let mut identifier = String::with_capacity(inner.len());
    while let Some(character) = chars.next() {
        if character == '"' && chars.next_if_eq(&'"').is_none() {
            break;
        }
        identifier.push(character);
    }
    identifier
}

fn same_identifier(left: &str, right: &str) -> bool {
    left == right
        || (is_bare_identifier(left)
            && is_bare_identifier(right)
            && left.eq_ignore_ascii_case(right))
}

fn is_bare_identifier(value: &str) -> bool {
    // Keep exact matching for names containing a dollar sign. This catalogue
    // comparison has no quote metadata.
    let bytes = value.as_bytes();
    bytes
        .first()
        .is_some_and(|byte| highlight::is_word_start(*byte))
        && bytes.iter().all(|byte| highlight::is_word_byte(*byte))
}

fn clamp_cursor(sql: &str, cursor: usize) -> usize {
    let mut cursor = cursor.min(sql.len());
    while cursor > 0 && !sql.is_char_boundary(cursor) {
        cursor -= 1;
    }
    cursor
}

#[cfg(test)]
mod tests;
