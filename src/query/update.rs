//! Conservative source analysis and planning for a result-cell `UPDATE`.
//!
//! This is intentionally not a general SQL parser. A client-generated write is
//! safe only when the client can explain exactly which relation, column and
//! primary-key row it is using. The accepted shape is therefore one direct
//! projection from one relation. Anything more expressive is refused here,
//! before live metadata or a write effect is requested.

use crate::query::identifiers::{is_identifier_start, quote_identifier, unquoted_identifier_end};
use crate::query::parameters::{ParameterBindings, ParameterError};
use crate::query::statements;
use crate::query::value::Cell;
use secrecy::SecretString;
use std::fmt;

/// Maximum size of a generated update after literal binding.
pub const MAX_UPDATE_SQL_BYTES: usize = 16 * 1024;

const NEW_VALUE_PARAMETER: &str = "__ignatius_new_value";
const OLD_VALUE_PARAMETER: &str = "__ignatius_old_value";
const RELATION_PARAMETER: &str = "__ignatius_relation";

/// SQL predicate on `pg_catalog.pg_class` alias `c` that holds when a table's
/// primary key cannot be shared with inheritance children: either it is a
/// partitioned table (`'p'`, whose key spans partitions) or it has no rows in
/// `pg_catalog.pg_inherits` as a parent.
pub(crate) const NO_INHERITANCE_CHILDREN_SQL: &str = "(c.relkind = 'p' OR NOT EXISTS \
     (SELECT 1 FROM pg_catalog.pg_inherits AS h WHERE h.inhparent = c.oid))";

/// A relation named by the source SQL, before an unqualified name is resolved
/// by PostgreSQL's search path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationReference {
    /// Optional explicit schema.
    pub schema: Option<String>,
    /// Relation name after SQL identifier folding or unquoting.
    pub relation: String,
}

/// The value-free mapping from result columns back to one base relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateSource {
    /// Relation named by the source query.
    pub relation: RelationReference,
    /// Source column for every result position, in result order.
    pub projected_columns: Vec<String>,
    /// Source column selected for editing.
    pub target_column: String,
    /// Zero-based result position selected by the user.
    pub selected_result_column: usize,
}

/// The small metadata shape the planner needs from PostgreSQL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateColumn {
    /// Exact PostgreSQL column name.
    pub name: String,
    /// Whether the column belongs to the primary key.
    pub primary_key: bool,
}

/// A generated update template and its secret values.
///
/// `sql_template` contains only quoted identifiers and private parameter names.
/// The values are deliberately held separately so history and tracing can keep
/// the template while the PostgreSQL adapter binds the values at the last safe
/// boundary.
#[derive(Clone, PartialEq, Eq)]
pub struct UpdatePlan {
    /// The source column being changed.
    pub target_column: String,
    /// Primary-key columns used in the identity predicate, in order.
    pub key_columns: Vec<String>,
    /// SQL with private named placeholders and no user values.
    pub sql_template: String,
    /// Replacement and key values, hidden by Debug.
    pub parameters: ParameterBindings,
    /// Whether execution also checks the observed value and column origin.
    pub(crate) guarded: bool,
    /// Whether execution guards against concurrent modification of the observed cell.
    pub optimistic_guard: bool,
}

impl fmt::Debug for UpdatePlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UpdatePlan")
            .field("target_column", &self.target_column)
            .field("key_columns", &self.key_columns)
            .field("sql_template", &self.sql_template)
            .field("parameters", &"<hidden>")
            .field("optimistic_guard", &self.optimistic_guard)
            .finish()
    }
}

impl UpdatePlan {
    /// Derives the literal-bound statement for the review surface.
    ///
    /// The caller must never put this return value into history or tracing. It
    /// exists so the user can inspect the exact SQL that confirmation would
    /// submit; execution continues to use [`Self::sql_template`] and
    /// [`Self::parameters`].
    pub fn bound_sql(&self) -> Result<String, ParameterError> {
        crate::query::parameters::discover(&self.sql_template)
            .and_then(|template| template.bind(&self.sql_template, &self.parameters))
    }
}

/// Why a source or candidate was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateRefusal {
    /// The source is not one direct, single-table projection.
    UnsupportedSource(&'static str),
    /// The result has no matching source column at the selected position.
    SelectedColumnOutOfBounds,
    /// Result labels do not match the direct projection.
    ProjectionMismatch,
    /// The same source or output name occurs more than once.
    DuplicateColumn(String),
    /// The relation has no primary key.
    NoPrimaryKey,
    /// A primary-key column was not returned by the source query.
    PrimaryKeyNotProjected(String),
    /// A key value in the selected row is SQL NULL.
    NullPrimaryKey(String),
    /// The selected target is itself part of the primary key.
    PrimaryKeyTarget(String),
    /// The target column is not part of the live relation metadata.
    TargetColumnUnavailable(String),
    /// A value cannot cross the existing text-query boundary.
    NulValue,
    /// The retained value for a structured update no longer exists.
    MissingObservedValue,
    /// The generated statement exceeded the client bound.
    TooLarge { bytes: usize, limit: usize },
    /// The planner's own generated template failed its parameter contract.
    InvalidTemplate,
}

impl fmt::Display for UpdateRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSource(reason) => write!(f, "cell update is unavailable: {reason}"),
            Self::SelectedColumnOutOfBounds => {
                f.write_str("cell update is unavailable: the selected result column is stale")
            }
            Self::ProjectionMismatch => f.write_str(
                "cell update is unavailable: PostgreSQL's result columns do not match the direct projection",
            ),
            Self::DuplicateColumn(name) => write!(
                f,
                "cell update is unavailable: column {name:?} appears more than once"
            ),
            Self::NoPrimaryKey => {
                f.write_str("cell update is unavailable: the relation has no primary key")
            }
            Self::PrimaryKeyNotProjected(name) => write!(
                f,
                "cell update is unavailable: primary-key column {name:?} was not returned"
            ),
            Self::NullPrimaryKey(name) => write!(
                f,
                "cell update is unavailable: primary-key column {name:?} is NULL in this row"
            ),
            Self::PrimaryKeyTarget(name) => write!(
                f,
                "cell update is unavailable: primary-key column {name:?} cannot be edited in this slice"
            ),
            Self::TargetColumnUnavailable(name) => write!(
                f,
                "cell update is unavailable: selected column {name:?} is not writable metadata"
            ),
            Self::NulValue => f.write_str(
                "cell update is unavailable: the replacement or key value contains NUL",
            ),
            Self::MissingObservedValue => {
                f.write_str("structured edit is unavailable: the observed value is missing")
            }
            Self::TooLarge { bytes, limit } => write!(
                f,
                "cell update is unavailable: the generated statement is {bytes} bytes, over the {limit}-byte limit"
            ),
            Self::InvalidTemplate => {
                f.write_str("cell update is unavailable: the generated parameter template is invalid")
            }
        }
    }
}

/// Parses the source of a retained result and maps one selected result column
/// back to a direct source column.
pub fn parse_source(
    sql: &str,
    result_columns: &[String],
    selected_result_column: usize,
) -> Result<UpdateSource, UpdateRefusal> {
    let (parsed_relation, projections) = source_shape(sql)?;

    let projected_columns = if projections.len() == 1 && projections[0].is_star {
        if result_columns.is_empty() {
            return Err(UpdateRefusal::UnsupportedSource(
                "the result has no columns to edit",
            ));
        }
        result_columns.to_vec()
    } else {
        if projections.len() != result_columns.len() {
            return Err(UpdateRefusal::ProjectionMismatch);
        }
        for (projection, result) in projections.iter().zip(result_columns) {
            if projection.output.as_deref() != Some(result.as_str()) {
                return Err(UpdateRefusal::ProjectionMismatch);
            }
        }
        projections
            .iter()
            .map(|projection| projection.source.clone().expect("non-star projection"))
            .collect()
    };

    if selected_result_column >= projected_columns.len() {
        return Err(UpdateRefusal::SelectedColumnOutOfBounds);
    }
    if let Some(duplicate) = duplicate_name(result_columns) {
        return Err(UpdateRefusal::DuplicateColumn(duplicate.to_owned()));
    }
    if let Some(duplicate) = duplicate_name(&projected_columns) {
        return Err(UpdateRefusal::DuplicateColumn(duplicate.to_owned()));
    }

    Ok(UpdateSource {
        relation: parsed_relation.reference,
        target_column: projected_columns[selected_result_column].clone(),
        projected_columns,
        selected_result_column,
    })
}

/// Whether an edit could use this statement's result if PostgreSQL reports
/// matching direct columns and a complete key. Probe only these statements.
pub(crate) fn may_update_source(sql: &str) -> bool {
    source_shape(sql).is_ok()
}

fn source_shape(sql: &str) -> Result<(ParsedRelation, Vec<Projection>), UpdateRefusal> {
    let (tokens, from, parsed_relation) = source_relation(sql)?;
    let projections = parse_projections(&tokens[1..from], &parsed_relation)?;
    Ok((parsed_relation, projections))
}

/// The single relation a `SELECT` reads, with its tokens and `FROM` position.
fn source_relation(sql: &str) -> Result<(Vec<Token>, usize, ParsedRelation), UpdateRefusal> {
    if statements::legacy_reading(sql).is_some() {
        return Err(UpdateRefusal::UnsupportedSource(
            "the statement reads differently if standard_conforming_strings is off",
        ));
    }
    let mut tokens = lex(sql)?;
    read_names(&mut tokens);
    if let Some(index) = tokens
        .iter()
        .position(|token| matches!(token, Token::Symbol(';')))
    {
        if index + 1 != tokens.len() {
            return Err(UpdateRefusal::UnsupportedSource(
                "multiple statements are not editable through a result cell",
            ));
        }
        tokens.pop();
    }
    if !word_at(&tokens, 0).is_some_and(|word| word.eq_ignore_ascii_case("select")) {
        return Err(UpdateRefusal::UnsupportedSource(
            "the retained statement is not a SELECT",
        ));
    }

    let from = top_level_word(&tokens, "from").ok_or(UpdateRefusal::UnsupportedSource(
        "the SELECT has no direct FROM relation",
    ))?;
    if ["union", "intersect", "except"]
        .iter()
        .any(|word| top_level_word(&tokens, word).is_some())
    {
        return Err(UpdateRefusal::UnsupportedSource(
            "set operations are not editable through a result cell",
        ));
    }
    let parsed_relation = parse_relation(&tokens, from)?;
    Ok((tokens, from, parsed_relation))
}

/// Target of a generated `INSERT` or `COPY ... FROM STDIN` statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertTarget {
    /// Relation named by the source query.
    pub relation: RelationReference,
    /// Source column for each requested result position, in request order.
    pub columns: Vec<String>,
}

/// Why a source relation's column list could not be written truthfully.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertColumnRefusal {
    /// The named result column is not one plain column of the source relation.
    Unmapped(String),
    /// The named source column would be listed twice.
    Repeated(String),
}

impl fmt::Display for InsertColumnRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unmapped(label) => write!(
                f,
                "Cannot name source columns: result column {label:?} does not map to one plain column of the source table"
            ),
            Self::Repeated(name) => write!(
                f,
                "Cannot name source columns: source column {name:?} is selected more than once"
            ),
        }
    }
}

/// Maps the requested result positions back to the columns of the one relation
/// the statement reads. Result labels may be aliases, so they are never used as
/// that relation's column names.
///
/// Returns `Ok(None)` when no single source relation can be identified (a join,
/// a set operation, a CTE, no `FROM`), where the caller has only a placeholder
/// target to offer.
///
/// # Errors
///
/// Refuses when the relation is known but a requested position is not a plain
/// column of it, or when two positions name the same column.
pub fn map_insert_columns(
    sql: &str,
    result_columns: &[String],
    positions: &[usize],
) -> Result<Option<InsertTarget>, InsertColumnRefusal> {
    let Ok((tokens, from, parsed_relation)) = source_relation(sql) else {
        return Ok(None);
    };
    let sources = column_sources(&tokens[1..from], &parsed_relation, result_columns);
    let mut columns: Vec<String> = Vec::with_capacity(positions.len());
    for &position in positions {
        let Some(source) = sources.get(position).cloned().flatten() else {
            let label = result_columns.get(position).cloned().unwrap_or_default();
            return Err(InsertColumnRefusal::Unmapped(label));
        };
        if columns.contains(&source) {
            return Err(InsertColumnRefusal::Repeated(source));
        }
        columns.push(source);
    }
    Ok(Some(InsertTarget {
        relation: parsed_relation.reference,
        columns,
    }))
}

/// The result position that holds each of these columns of the one relation that the
/// statement reads, or `None` when one of them is not in the result.
#[must_use]
pub fn positions_of(sql: &str, result_columns: &[String], wanted: &[&str]) -> Option<Vec<usize>> {
    let (tokens, from, parsed_relation) = source_relation(sql).ok()?;
    let sources = column_sources(&tokens[1..from], &parsed_relation, result_columns);
    wanted
        .iter()
        .map(|name| {
            sources
                .iter()
                .position(|source| source.as_deref() == Some(name))
        })
        .collect()
}

/// The source column behind each result position, where there is exactly one.
fn column_sources(
    mut list: &[Token],
    relation: &ParsedRelation,
    result_columns: &[String],
) -> Vec<Option<String>> {
    let unknown = vec![None; result_columns.len()];
    // `ALL` and plain `DISTINCT` choose rows, not columns.
    if word_at(list, 0).is_some_and(|word| {
        word.eq_ignore_ascii_case("all") || word.eq_ignore_ascii_case("distinct")
    }) && !word_at(list, 1).is_some_and(|word| word.eq_ignore_ascii_case("on"))
    {
        list = &list[1..];
    }
    let Ok(parts) = split_top_level(list) else {
        return unknown;
    };
    let mut projections = Vec::with_capacity(parts.len());
    for part in parts {
        let projection = if is_constant_keyword(part) {
            None
        } else {
            parse_projection(without_schema(part, relation), &relation.qualifier).ok()
        };
        // `(row).*` and another relation's star expand to a number of columns
        // this cannot know, so no later or earlier position can be trusted.
        if ends_in_star(part) && !projection.as_ref().is_some_and(|item| item.is_star) {
            return unknown;
        }
        projections.push(projection);
    }
    if let [Some(only)] = projections.as_slice()
        && only.is_star
    {
        return result_columns.iter().cloned().map(Some).collect();
    }
    // A star beside other items, or a count or name that disagrees with the
    // result, means the positions cannot be lined up.
    if projections.len() != result_columns.len()
        || projections
            .iter()
            .zip(result_columns)
            .any(|(projection, label)| {
                projection.as_ref().is_some_and(|item| {
                    item.is_star || item.output.as_deref() != Some(label.as_str())
                })
            })
    {
        return unknown;
    }
    projections
        .into_iter()
        .map(|projection| projection.and_then(|item| item.source))
        .collect()
}

/// Whether an item is written as an expansion into several columns.
fn ends_in_star(part: &[Token]) -> bool {
    part.len() >= 2
        && symbol_at(part, part.len() - 2) == Some('.')
        && symbol_at(part, part.len() - 1) == Some('*')
}

/// Drops the schema from a `schema.relation.column` item that names the source
/// relation itself, which is still a plain column of it.
fn without_schema<'a>(part: &'a [Token], relation: &ParsedRelation) -> &'a [Token] {
    let names_source = relation.reference.schema.is_some()
        && identifier_at(part, 0) == relation.reference.schema
        && symbol_at(part, 1) == Some('.')
        && identifier_at(part, 2).as_deref() == Some(relation.qualifier.as_str())
        && relation.qualifier == relation.reference.relation
        && symbol_at(part, 3) == Some('.');
    if names_source { &part[2..] } else { part }
}

/// Whether an item starts with a reserved word that PostgreSQL reads as a value,
/// which the lexer cannot otherwise tell from a column name.
fn is_constant_keyword(part: &[Token]) -> bool {
    word_at(part, 0).is_some_and(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "null"
                | "true"
                | "false"
                | "user"
                | "current_catalog"
                | "current_date"
                | "current_role"
                | "current_schema"
                | "current_time"
                | "current_timestamp"
                | "current_user"
                | "localtime"
                | "localtimestamp"
                | "session_user"
                | "system_user"
        )
    })
}

/// Plans one update after live relation metadata has been read.
pub fn plan_update(
    source: &UpdateSource,
    resolved_schema: &str,
    resolved_relation: &str,
    result_columns: &[String],
    selected_row: &[Cell],
    relation_columns: &[UpdateColumn],
    replacement: &str,
) -> Result<UpdatePlan, UpdateRefusal> {
    build_update(
        source,
        resolved_schema,
        resolved_relation,
        result_columns,
        selected_row,
        relation_columns,
        Replacement {
            text: replacement,
            guard: None,
        },
    )
}

pub(crate) struct GuardedValue<'a> {
    pub(crate) text: &'a str,
    pub(crate) origin: crate::structured::Origin,
    pub(crate) kind: crate::structured::Kind,
}

pub(crate) fn plan_guarded_update(
    source: &UpdateSource,
    resolved_schema: &str,
    resolved_relation: &str,
    result_columns: &[String],
    selected_row: &[Cell],
    relation_columns: &[UpdateColumn],
    replacement: GuardedValue<'_>,
) -> Result<UpdatePlan, UpdateRefusal> {
    build_update(
        source,
        resolved_schema,
        resolved_relation,
        result_columns,
        selected_row,
        relation_columns,
        Replacement {
            text: replacement.text,
            guard: Some((replacement.origin, replacement.kind)),
        },
    )
}

struct Replacement<'a> {
    text: &'a str,
    guard: Option<(crate::structured::Origin, crate::structured::Kind)>,
}

fn build_update(
    source: &UpdateSource,
    resolved_schema: &str,
    resolved_relation: &str,
    result_columns: &[String],
    selected_row: &[Cell],
    relation_columns: &[UpdateColumn],
    replacement: Replacement<'_>,
) -> Result<UpdatePlan, UpdateRefusal> {
    if source.selected_result_column >= result_columns.len()
        || source.selected_result_column >= selected_row.len()
    {
        return Err(UpdateRefusal::SelectedColumnOutOfBounds);
    }
    if source.projected_columns.len() != result_columns.len() {
        return Err(UpdateRefusal::ProjectionMismatch);
    }

    let keys: Vec<&UpdateColumn> = relation_columns
        .iter()
        .filter(|column| column.primary_key)
        .collect();
    if keys.is_empty() {
        return Err(UpdateRefusal::NoPrimaryKey);
    }

    let target = relation_columns
        .iter()
        .find(|column| column.name == source.target_column)
        .ok_or_else(|| UpdateRefusal::TargetColumnUnavailable(source.target_column.clone()))?;
    if target.primary_key {
        return Err(UpdateRefusal::PrimaryKeyTarget(target.name.clone()));
    }

    let mut key_values = Vec::with_capacity(keys.len());
    for key in keys {
        let result_index = source
            .projected_columns
            .iter()
            .position(|column| column == &key.name)
            .ok_or_else(|| UpdateRefusal::PrimaryKeyNotProjected(key.name.clone()))?;
        let cell = selected_row
            .get(result_index)
            .ok_or(UpdateRefusal::SelectedColumnOutOfBounds)?;
        let value = cell
            .raw()
            .ok_or_else(|| UpdateRefusal::NullPrimaryKey(key.name.clone()))?;
        key_values.push((key.name.clone(), value.to_owned()));
    }

    let mut parameter_names = vec![NEW_VALUE_PARAMETER.to_owned()];
    let mut parameter_values = vec![SecretString::from(replacement.text.to_owned())];
    let mut predicate = Vec::with_capacity(key_values.len());
    for (index, (name, value)) in key_values.iter().enumerate() {
        let parameter = format!("__ignatius_key_{index}");
        parameter_names.push(parameter.clone());
        parameter_values.push(SecretString::from(value.clone()));
        predicate.push(format!("{} = :{parameter}", quote_identifier(name)));
    }

    let relation = format!(
        "{}.{}",
        quote_identifier(resolved_schema),
        quote_identifier(resolved_relation),
    );
    let column = quote_identifier(&target.name);
    let observed = &selected_row[source.selected_result_column];
    let push_observed_text_guard =
        |old: &str,
         parameter_names: &mut Vec<String>,
         parameter_values: &mut Vec<SecretString>,
         predicate: &mut Vec<String>| {
            parameter_names.push(OLD_VALUE_PARAMETER.to_owned());
            parameter_values.push(SecretString::from(old.to_owned()));
            // Use the type's own output text and a bytewise comparison. A
            // concurrent modification of the selected value invalidates this
            // predicate in the same UPDATE.
            predicate.push(format!(
                "{column} IS NOT NULL AND pg_catalog.format('%s', {column}) COLLATE pg_catalog.\"C\" \
                 OPERATOR(pg_catalog.=) :{OLD_VALUE_PARAMETER}"
            ));
        };
    if let Some((origin, kind)) = replacement.guard {
        let old = observed.raw().ok_or(UpdateRefusal::MissingObservedValue)?;
        push_observed_text_guard(
            old,
            &mut parameter_names,
            &mut parameter_values,
            &mut predicate,
        );
        parameter_names.extend([RELATION_PARAMETER, "__ignatius_attribute"].map(str::to_owned));
        parameter_values
            .extend([&relation, &target.name].map(|v| SecretString::from(v.to_owned())));
        // The update checks the result's origin even if a same-named table or
        // column was recreated after the metadata lookup.
        predicate.push(format!(
            "EXISTS (SELECT 1 FROM pg_catalog.pg_attribute AS a \
             WHERE a.attrelid = pg_catalog.to_regclass(:{RELATION_PARAMETER})::pg_catalog.oid \
             AND a.attrelid = '{}'::pg_catalog.oid AND a.attnum = {} \
             AND a.atttypid = '{}'::pg_catalog.oid AND a.atttypmod = {} \
             AND a.attname = :__ignatius_attribute AND NOT a.attisdropped)",
            origin.table, origin.attribute, origin.type_oid, origin.typmod,
        ));
        // Confirm that the live key still guarantees at most one matching row.
        // Declarative partitions have a relation-wide key. Traditional table
        // inheritance and deferrable keys can instead expose duplicate keys.
        parameter_names.push("__ignatius_key_columns".to_owned());
        let keys = key_values.iter().map(|(name, _)| name).collect::<Vec<_>>();
        parameter_values.push(SecretString::from(
            serde_json::to_string(&keys).map_err(|_| UpdateRefusal::InvalidTemplate)?,
        ));
        predicate.push(format!(
            "EXISTS (SELECT 1 FROM pg_catalog.pg_index AS i \
               JOIN pg_catalog.pg_class AS c ON c.oid = i.indrelid \
               WHERE i.indrelid = '{}'::pg_catalog.oid \
               AND i.indisprimary AND i.indisvalid AND i.indimmediate \
               AND {NO_INHERITANCE_CHILDREN_SQL} \
               AND (SELECT pg_catalog.jsonb_agg(k.attname::pg_catalog.text ORDER BY k.attnum) \
                    FROM pg_catalog.pg_attribute AS k WHERE k.attrelid = i.indrelid \
                    AND k.attnum = ANY(i.indkey[0: i.indnkeyatts - 1])) \
                 = :__ignatius_key_columns::pg_catalog.jsonb)",
            origin.table,
        ));
        // A non-round-trippable float rendering can make an unchanged textual
        // PK or nested value ambiguous. Array input also needs array NULLs.
        predicate
            .push("pg_catalog.current_setting('extra_float_digits')::pg_catalog.int4 > 0".into());
        if matches!(kind, crate::structured::Kind::Array { .. }) {
            predicate.push("pg_catalog.current_setting('array_nulls') = 'on'".into());
        }
    } else {
        match observed.raw() {
            Some(old) => push_observed_text_guard(
                old,
                &mut parameter_names,
                &mut parameter_values,
                &mut predicate,
            ),
            None => predicate.push(format!("{column} IS NULL")),
        }
        // Re-check inheritance on the target relation itself (not row tableoid,
        // which would still let a child row match) so a child attached between
        // the metadata lookup and execution makes this UPDATE match 0 rows.
        parameter_names.push(RELATION_PARAMETER.to_owned());
        parameter_values.push(SecretString::from(relation.clone()));
        predicate.push(format!(
            "EXISTS (SELECT 1 FROM pg_catalog.pg_class AS c \
             WHERE c.oid = pg_catalog.to_regclass(:{RELATION_PARAMETER})::pg_catalog.oid \
             AND {NO_INHERITANCE_CHILDREN_SQL})"
        ));
    }
    let sql_template = format!(
        "UPDATE {relation} SET {column} = :{NEW_VALUE_PARAMETER} WHERE {}",
        predicate.join(" AND "),
    );
    let parameters = ParameterBindings::from_secrets(parameter_names, parameter_values)
        .map_err(|_| UpdateRefusal::InvalidTemplate)?;
    let bound = crate::query::parameters::discover(&sql_template)
        .and_then(|template| template.bind(&sql_template, &parameters))
        .map_err(|error| match error {
            ParameterError::NulValue { .. } => UpdateRefusal::NulValue,
            _ => UpdateRefusal::InvalidTemplate,
        })?;
    if bound.len() > MAX_UPDATE_SQL_BYTES {
        return Err(UpdateRefusal::TooLarge {
            bytes: bound.len(),
            limit: MAX_UPDATE_SQL_BYTES,
        });
    }

    Ok(UpdatePlan {
        target_column: target.name.clone(),
        key_columns: key_values.into_iter().map(|(name, _)| name).collect(),
        sql_template,
        parameters,
        guarded: replacement.guard.is_some(),
        optimistic_guard: true,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Projection {
    source: Option<String>,
    output: Option<String>,
    is_star: bool,
}

struct ParsedRelation {
    reference: RelationReference,
    qualifier: String,
}

fn parse_relation(tokens: &[Token], from: usize) -> Result<ParsedRelation, UpdateRefusal> {
    let mut index = from + 1;
    if word_at(tokens, index).is_some_and(|word| word.eq_ignore_ascii_case("only")) {
        return Err(UpdateRefusal::UnsupportedSource(
            "FROM ONLY is not editable through a result cell because an update can reach inherited rows",
        ));
    }
    let Some(first) = identifier_at(tokens, index) else {
        return Err(UpdateRefusal::UnsupportedSource(
            "FROM must name one base relation",
        ));
    };
    index += 1;
    let (schema, relation) = if symbol_at(tokens, index) == Some('.') {
        let Some(second) = identifier_at(tokens, index + 1) else {
            return Err(UpdateRefusal::UnsupportedSource(
                "the schema-qualified relation is incomplete",
            ));
        };
        index += 2;
        (Some(first), second)
    } else {
        (None, first)
    };

    // An alias is useful for a direct projection, but it may not hide another
    // source. The clause check below deliberately names joins and commas.
    let qualifier = if word_at(tokens, index).is_some_and(|word| word.eq_ignore_ascii_case("as")) {
        let Some(alias) = identifier_at(tokens, index + 1) else {
            return Err(UpdateRefusal::UnsupportedSource(
                "the relation alias is incomplete",
            ));
        };
        index += 2;
        alias
    } else if identifier_at(tokens, index).is_some_and(|name| !is_clause_word(&name)) {
        let alias = identifier_at(tokens, index).expect("checked above");
        index += 1;
        alias
    } else {
        relation.clone()
    };

    if symbol_at(tokens, index) == Some(',') {
        return Err(UpdateRefusal::UnsupportedSource(
            "multiple FROM relations are not editable",
        ));
    }
    if word_at(tokens, index).is_some_and(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "join" | "left" | "right" | "full" | "inner" | "cross" | "lateral"
        )
    }) {
        return Err(UpdateRefusal::UnsupportedSource(
            "joins are not editable through a result cell",
        ));
    }
    if index < tokens.len() && !is_clause_token(tokens, index) {
        return Err(UpdateRefusal::UnsupportedSource(
            "the FROM clause contains more than one source",
        ));
    }

    Ok(ParsedRelation {
        reference: RelationReference { schema, relation },
        qualifier,
    })
}

fn parse_projections(
    tokens: &[Token],
    relation: &ParsedRelation,
) -> Result<Vec<Projection>, UpdateRefusal> {
    let parts = split_top_level(tokens)?;
    if parts.is_empty() {
        return Err(UpdateRefusal::UnsupportedSource(
            "the SELECT has no direct projection",
        ));
    }
    let mut projections = Vec::with_capacity(parts.len());
    for part in parts {
        projections.push(parse_projection(part, &relation.qualifier)?);
    }
    if projections
        .iter()
        .filter(|projection| projection.is_star)
        .count()
        > 0
        && projections.len() != 1
    {
        return Err(UpdateRefusal::UnsupportedSource(
            "star must be the only projection",
        ));
    }
    Ok(projections)
}

fn parse_projection(part: &[Token], alias: &str) -> Result<Projection, UpdateRefusal> {
    if part.len() == 1 && symbol_at(part, 0) == Some('*') {
        return Ok(Projection {
            source: None,
            output: None,
            is_star: true,
        });
    }
    if part.len() == 3
        && identifier_at(part, 0).is_some()
        && symbol_at(part, 1) == Some('.')
        && symbol_at(part, 2) == Some('*')
    {
        let qualifier = identifier_at(part, 0).expect("checked above");
        if qualifier != alias {
            return Err(UpdateRefusal::UnsupportedSource(
                "the star projection names another relation",
            ));
        }
        return Ok(Projection {
            source: None,
            output: None,
            is_star: true,
        });
    }

    let Some(first) = identifier_at(part, 0) else {
        return Err(UpdateRefusal::UnsupportedSource(
            "computed expressions are not editable",
        ));
    };
    let (qualifier, source, mut index) = if symbol_at(part, 1) == Some('.') {
        let Some(second) = identifier_at(part, 2) else {
            return Err(UpdateRefusal::UnsupportedSource(
                "a qualified source column is incomplete",
            ));
        };
        (Some(first), second, 3)
    } else {
        (None, first, 1)
    };
    if qualifier.is_some_and(|value| value != alias) {
        return Err(UpdateRefusal::UnsupportedSource(
            "the projection names another relation",
        ));
    }

    let output = if word_at(part, index).is_some_and(|word| word.eq_ignore_ascii_case("as")) {
        let Some(output) = identifier_at(part, index + 1) else {
            return Err(UpdateRefusal::UnsupportedSource(
                "a column alias is incomplete",
            ));
        };
        index += 2;
        output
    } else if let Some(candidate) = identifier_at(part, index)
        && !is_clause_word(&candidate)
    {
        index += 1;
        candidate
    } else {
        source.clone()
    };
    if index != part.len() {
        return Err(UpdateRefusal::UnsupportedSource(
            "computed expressions are not editable",
        ));
    }
    Ok(Projection {
        source: Some(source),
        output: Some(output),
        is_star: false,
    })
}

fn duplicate_name(names: &[String]) -> Option<&str> {
    names.iter().enumerate().find_map(|(index, name)| {
        names[..index]
            .iter()
            .any(|candidate| candidate == name)
            .then_some(name.as_str())
    })
}

fn top_level_word(tokens: &[Token], wanted: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match token {
            Token::Symbol('(' | '[') => depth += 1,
            Token::Symbol(')' | ']') => depth = depth.saturating_sub(1),
            Token::Word(word) if depth == 0 && word.eq_ignore_ascii_case(wanted) => {
                return Some(index);
            }
            _ => {}
        }
    }
    None
}

fn split_top_level(tokens: &[Token]) -> Result<Vec<&[Token]>, UpdateRefusal> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match token {
            Token::Symbol('(' | '[') => depth += 1,
            Token::Symbol(')' | ']') => {
                if depth == 0 {
                    return Err(UpdateRefusal::UnsupportedSource(
                        "the source projection has unbalanced parentheses",
                    ));
                }
                depth -= 1;
            }
            Token::Symbol(',') if depth == 0 => {
                if start == index {
                    return Err(UpdateRefusal::UnsupportedSource(
                        "the source projection contains an empty item",
                    ));
                }
                parts.push(&tokens[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(UpdateRefusal::UnsupportedSource(
            "the source projection has unbalanced parentheses",
        ));
    }
    if start == tokens.len() {
        return Err(UpdateRefusal::UnsupportedSource(
            "the source projection contains an empty item",
        ));
    }
    parts.push(&tokens[start..]);
    Ok(parts)
}

fn identifier_at(tokens: &[Token], index: usize) -> Option<String> {
    match tokens.get(index)? {
        Token::Ident(name) => Some(name.clone()),
        Token::Word(word) if !is_clause_word(word) => Some(word.to_ascii_lowercase()),
        _ => None,
    }
}

fn word_at(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index)? {
        Token::Word(word) => Some(word),
        _ => None,
    }
}

fn symbol_at(tokens: &[Token], index: usize) -> Option<char> {
    match tokens.get(index)? {
        Token::Symbol(symbol) => Some(*symbol),
        _ => None,
    }
}

fn is_clause_token(tokens: &[Token], index: usize) -> bool {
    word_at(tokens, index).is_some_and(is_clause_word)
}

fn is_clause_word(word: &str) -> bool {
    matches!(
        word.to_ascii_lowercase().as_str(),
        "where"
            | "order"
            | "group"
            | "having"
            | "limit"
            | "offset"
            | "fetch"
            | "for"
            | "window"
            | "union"
            | "intersect"
            | "except"
            | "join"
            | "left"
            | "right"
            | "full"
            | "inner"
            | "outer"
            | "cross"
            | "lateral"
            | "as"
            | "distinct"
            | "all"
            | "into"
    )
}

/// Turns a word into a name where PostgreSQL reads it as one whatever it spells:
/// after the dot in `s.order` or `o.group`, and after `AS` in `AS from`. Left as
/// a word it would pass for a clause, or for the `FROM` that names the relation.
fn read_names(tokens: &mut [Token]) {
    for index in 1..tokens.len() {
        let names = match (&tokens[index - 1], index.checked_sub(2).map(|i| &tokens[i])) {
            (Token::Word(word), _) => word.eq_ignore_ascii_case("as"),
            // Not the decimal point of `1.`, whose digits are not a name.
            (Token::Symbol('.'), Some(before)) => matches!(
                before,
                Token::Word(_) | Token::Ident(_) | Token::Symbol(')' | ']')
            ),
            _ => false,
        };
        if names && let Token::Word(word) = &tokens[index] {
            tokens[index] = Token::Ident(word.to_ascii_lowercase());
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Ident(String),
    Symbol(char),
    Literal,
}

fn lex(sql: &str) -> Result<Vec<Token>, UpdateRefusal> {
    let bytes = sql.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            byte if byte.is_ascii_whitespace() => index += 1,
            b'\'' => {
                let Some(end) = statements::closed_single_quoted(sql, index) else {
                    return Err(UpdateRefusal::UnsupportedSource(
                        "the statement has an unterminated string literal",
                    ));
                };
                index = end;
                tokens.push(Token::Literal);
            }
            b'"' => {
                let Some(end) = statements::closed_double_quoted(sql, index) else {
                    return Err(UpdateRefusal::UnsupportedSource(
                        "the statement has an unterminated quoted identifier",
                    ));
                };
                let raw = &sql[index + 1..end - 1];
                tokens.push(Token::Ident(raw.replace("\"\"", "\"")));
                index = end;
            }
            b'$' => match statements::dollar_quote(sql, index) {
                statements::DollarQuote::Closed(end) => {
                    tokens.push(Token::Literal);
                    index = end;
                }
                statements::DollarQuote::Unterminated => {
                    return Err(UpdateRefusal::UnsupportedSource(
                        "the statement has an unterminated dollar-quoted literal",
                    ));
                }
                statements::DollarQuote::NotQuote => {
                    tokens.push(Token::Symbol('$'));
                    index += 1;
                }
            },
            b'-' if bytes.get(index + 1) == Some(&b'-') => {
                index = statements::skip_line_comment(sql, index);
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                let Some(end) = statements::closed_block_comment(sql, index) else {
                    return Err(UpdateRefusal::UnsupportedSource(
                        "the statement has an unterminated block comment",
                    ));
                };
                index = end;
            }
            byte if is_identifier_start(byte) => {
                let start = index;
                index = unquoted_identifier_end(bytes, index);
                tokens.push(Token::Word(sql[start..index].to_owned()));
            }
            byte if byte.is_ascii_punctuation() => {
                tokens.push(Token::Symbol(byte as char));
                index += 1;
            }
            _ => {
                let end = sql[index..]
                    .char_indices()
                    .nth(1)
                    .map_or(sql.len(), |(offset, _)| index + offset);
                tokens.push(Token::Symbol('?'));
                index = end;
            }
        }
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests;
