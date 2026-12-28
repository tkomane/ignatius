//! One transient review surface shared by rendering and effect admission.
//!
//! Only the scroll offset belongs in the model. In particular, the generated
//! bound UPDATE below is derived for this call and never cached or debugged.

use crate::app::discovery::KeymapSnapshot;
use crate::app::message::{Action, Direction};
use crate::app::model::Model;
use crate::query::value::{display_width, sanitize_for_display, wrap_to_width};
use crate::ui::layout::{OverlayAnchor, Presentation, overlay_box};
use crate::ui::theme::Token;
use ratatui::layout::Rect;

/// Which existing one-shot confirmation owns the review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Copy,
    Update,
    Production,
    Import,
    /// A maintenance command or routine call a screen runs on production.
    Operation,
    Analyze,
    Parameter,
}

/// The protected review currently owning input, following reducer precedence.
pub(crate) fn active_kind(model: &Model) -> Option<Kind> {
    if model.password_prompt.is_some() {
        return None;
    }
    if model.parameter_prompt.is_some() {
        return Some(Kind::Parameter);
    }
    if model.name_prompt.is_some() || model.connection_details || model.prefix_pending {
        return None;
    }
    if model.pending_import.is_some() {
        return Some(Kind::Import);
    }
    if model.pending_operation.is_some() {
        return Some(Kind::Operation);
    }
    if model.pending_run.is_some() {
        return Some(Kind::Production);
    }
    if model.pending_plan.is_some() {
        return Some(Kind::Analyze);
    }
    if model.pending_copy.is_some() {
        return Some(Kind::Copy);
    }
    if model.update_prompt.is_some() {
        return None;
    }
    model.pending_update.as_ref().map(|_| Kind::Update)
}

/// One already escaped and wrapped row. Deliberately has no Debug output.
pub(crate) struct Row {
    pub(crate) text: String,
    pub(crate) token: Token,
}

/// Derived content and geometry, shared by the reducer and renderer.
///
/// This deliberately does not implement Debug: its transient body may contain
/// the intentional, value-visible UPDATE review.
pub(crate) struct View {
    pub(crate) title: &'static str,
    pub(crate) outer: Rect,
    pub(crate) body: Rect,
    pub(crate) input_area: Option<Rect>,
    pub(crate) rail_area: Rect,
    pub(crate) rows: Vec<Row>,
    pub(crate) input: Option<String>,
    pub(crate) rail: Vec<String>,
    pub(crate) refusal: Vec<String>,
    pub(crate) offset: usize,
    pub(crate) max_scroll: usize,
    pub(crate) usable: bool,
    pub(crate) ready: bool,
}

impl View {
    /// The current wrapped rows, without a narrow integer scroll conversion.
    pub(crate) fn window(&self) -> &[Row] {
        let start = self.offset.min(self.rows.len());
        let end = start
            .saturating_add(usize::from(self.body.height))
            .min(self.rows.len());
        &self.rows[start..end]
    }

    /// Existing navigation intents belong to the modal, never an underlying pane.
    pub(crate) fn navigate(&self, action: &Action) -> Option<usize> {
        let page = usize::from(self.body.height).max(1);
        let next = match action {
            Action::Move(Direction::Up) => self.offset.saturating_sub(1),
            Action::Move(Direction::Down) => self.offset.saturating_add(1),
            Action::MovePage(Direction::Up) => self.offset.saturating_sub(page),
            Action::MovePage(Direction::Down) => self.offset.saturating_add(page),
            Action::MoveLineStart | Action::MoveBufferStart => 0,
            Action::MoveLineEnd | Action::MoveBufferEnd => self.max_scroll,
            _ => return None,
        };
        Some(next.min(self.max_scroll))
    }
}

enum Input {
    Masked(usize),
    Name(String),
}

struct Document {
    title: &'static str,
    width: u16,
    former_height: u16,
    rows: Vec<Row>,
    input: Option<Input>,
    accept: &'static str,
    typed_satisfied: bool,
    valid: bool,
}

fn push(rows: &mut Vec<Row>, text: impl AsRef<str>, token: Token) {
    // Intentional source/body line breaks survive. Controls inside metadata
    // have already been escaped before interpolation into a body line.
    for line in text.as_ref().split('\n') {
        rows.push(Row {
            text: sanitize_for_display(line),
            token,
        });
    }
}

fn preview(rows: &mut Vec<Row>, sql: &str, redact: bool) {
    for line in sql.lines().take(4) {
        let line = if redact {
            crate::diagnostics::redact_text(line)
        } else {
            line.to_owned()
        };
        push(
            rows,
            format!("  {}", sanitize_for_display(&line)),
            Token::Muted,
        );
    }
    if sql.lines().nth(4).is_some() {
        push(
            rows,
            "Preview truncated after four source lines.",
            Token::Warning,
        );
    }
}

fn document(model: &Model, kind: Kind) -> Option<Document> {
    let mut rows = Vec::new();
    let target = model.connection.info().map_or_else(
        || {
            if kind == Kind::Copy {
                "this terminal"
            } else {
                "this database"
            }
            .to_owned()
        },
        |info| {
            let target = if matches!(kind, Kind::Copy | Kind::Analyze) {
                crate::diagnostics::redact_text(&info.target)
            } else {
                info.target.clone()
            };
            sanitize_for_display(&target)
        },
    );
    let mut doc = Document {
        title: "Confirm",
        width: 84,
        former_height: 11,
        rows: Vec::new(),
        input: None,
        accept: "accept",
        typed_satisfied: true,
        valid: true,
    };
    match kind {
        Kind::Copy => {
            let pending = model.pending_copy.as_ref()?;
            doc.accept = "send once";
            match model.pending_copy_kind {
                crate::app::model::CopyKind::Cell => {
                    doc.title = "Confirm copy";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(
                            || format!("column {}", pending.column.saturating_add(1)),
                            |name| {
                                format!(
                                    "column {} ({})",
                                    pending.column.saturating_add(1),
                                    sanitize_for_display(name)
                                )
                            },
                        );
                    push(
                        &mut rows,
                        "Send one selected text value through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Cell: row {}, {column}",
                            pending.source_row.saturating_add(1)
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowJson => {
                    doc.title = "Confirm copy row JSON";
                    let col_count = model.visible_result().map_or(0, |set| set.columns.len());
                    push(
                        &mut rows,
                        "Send one selected row as JSON through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowCsv => {
                    doc.title = "Confirm copy row CSV";
                    let col_count = model.visible_result().map_or(0, |set| set.columns.len());
                    push(
                        &mut rows,
                        "Send one selected row as CSV through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowTsv => {
                    doc.title = "Confirm copy row TSV";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as TSV through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowMarkdown => {
                    doc.title = "Confirm copy row Markdown";
                    let col_count = model.visible_result().map_or(0, |set| set.columns.len());
                    push(
                        &mut rows,
                        "Send one selected row as Markdown through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowYaml => {
                    doc.title = "Confirm copy row YAML";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as YAML through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowHtml => {
                    doc.title = "Confirm copy row as HTML";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as a vertical HTML table through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowToml => {
                    doc.title = "Confirm copy row as TOML";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as a TOML document through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowXml => {
                    doc.title = "Confirm copy row as XML";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as an XML element through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowSqlValues => {
                    doc.title = "Confirm copy row SQL VALUES";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as an escaped SQL VALUES tuple through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowAscii => {
                    doc.title = "Confirm copy row ASCII box";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as a vertical ASCII box table through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowPsqlExpanded => {
                    doc.title = "Confirm copy row psql \\x";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as a psql \\x expanded record through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::RowCopyStdin => {
                    doc.title = "Confirm copy row COPY SQL";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send one selected row as a PostgreSQL COPY FROM STDIN block through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Row: row {}, {} visible column(s)",
                            pending.source_row.saturating_add(1),
                            col_count
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::TableMarkdown => {
                    doc.title = "Confirm copy table Markdown";
                    let total_visible = model.displayed_rows().len();
                    let included =
                        total_visible.min(crate::query::copy_sql::MAX_MARKDOWN_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as Markdown through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_MARKDOWN_COPY_ROWS
                    {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_MARKDOWN_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableCsv => {
                    doc.title = "Confirm copy table CSV";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as CSV through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableJson => {
                    doc.title = "Confirm copy table JSON";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as JSON through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableTsv => {
                    doc.title = "Confirm copy table TSV";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as TSV through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s) (bounded TSV)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!(
                            "Table: {included} visible row(s), {col_count} column(s) (bounded TSV)"
                        )
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableNdjson => {
                    doc.title = "Confirm copy result table as NDJSON";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as NDJSON lines through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableInsertSql => {
                    doc.title = "Confirm copy result table as INSERT SQL";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a multi-row INSERT statement through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableValuesCte => {
                    doc.title = "Confirm copy table as VALUES CTE";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a WITH sample (VALUES ...) CTE through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableYaml => {
                    doc.title = "Confirm copy table as YAML";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a YAML sequence through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableColumnarJson => {
                    doc.title = "Confirm copy table as columnar JSON";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a columnar JSON object through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableHtml => {
                    doc.title = "Confirm copy table as HTML";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as an HTML table through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableSqlValues => {
                    doc.title = "Confirm copy table as SQL VALUES";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as standalone SQL VALUES tuples through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableToml => {
                    doc.title = "Confirm copy table as TOML";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a TOML array of tables through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableXml => {
                    doc.title = "Confirm copy table as XML";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as an XML table through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableAscii => {
                    doc.title = "Confirm copy table ASCII box";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a plain ASCII box table through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TablePsql => {
                    doc.title = "Confirm copy table psql";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a classic psql aligned table through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TablePsqlExpanded => {
                    doc.title = "Confirm copy table psql \\x";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as psql \\x expanded records through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableCopyStdin => {
                    doc.title = "Confirm copy table COPY SQL";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a PostgreSQL COPY FROM STDIN block through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                }
                crate::app::model::CopyKind::TableUpsertSql => {
                    doc.title = "Confirm copy table UPSERT SQL";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a PostgreSQL INSERT ... ON CONFLICT statement through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                    push(
                        &mut rows,
                        "Key is the cursor column; its uniqueness is not checked. An unidentified source table becomes \"table_name\".",
                        Token::Text,
                    );
                    push(
                        &mut rows,
                        "Values are the session's text output; DateStyle and IntervalStyle affect how they read back.",
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::TableTypedValuesCte => {
                    doc.title = "Confirm copy typed VALUES CTE";
                    let total_visible = model.displayed_rows().len();
                    let included = total_visible.min(crate::query::copy_sql::MAX_TABLE_COPY_ROWS);
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send visible retained rows as a typed PostgreSQL VALUES CTE through the terminal?",
                        Token::Warning,
                    );
                    let summary = if total_visible > crate::query::copy_sql::MAX_TABLE_COPY_ROWS {
                        format!(
                            "Table: {included} of {total_visible} visible row(s) (capped at {}), {col_count} column(s)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        )
                    } else {
                        format!("Table: {included} visible row(s), {col_count} column(s)")
                    };
                    push(&mut rows, summary, Token::Text);
                    push(
                        &mut rows,
                        "Types are bare pg_type names from the server; no typmod.",
                        Token::Text,
                    );
                    push(
                        &mut rows,
                        "Values are the session's text output; DateStyle and IntervalStyle affect how they read back.",
                        Token::Text,
                    );
                    if model.visible_floats_rounded() {
                        push(
                            &mut rows,
                            "extra_float_digits is or was below 1: float values are rounded text.",
                            Token::Warning,
                        );
                    }
                }
                crate::app::model::CopyKind::TableCreateTableSql => {
                    doc.title = "Confirm copy CREATE TABLE SQL";
                    let col_count = model.visible_result().map_or(0, |set| {
                        model.result_grid.visible_columns(set.columns.len()).len()
                    });
                    push(
                        &mut rows,
                        "Send the visible result shape as a PostgreSQL CREATE TABLE statement through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!("Table: {col_count} column(s)"),
                        Token::Text,
                    );
                    push(
                        &mut rows,
                        "Shape only: no typmod, NOT NULL, defaults, keys or indexes. An unidentified source table becomes \"table_name\".",
                        Token::Text,
                    );
                    if model.visible_floats_rounded() {
                        push(
                            &mut rows,
                            "extra_float_digits is or was below 1: float values are rounded text.",
                            Token::Warning,
                        );
                    }
                }
                crate::app::model::CopyKind::ColumnValues => {
                    doc.title = "Confirm copy column values";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(|| "column".to_owned(), |name| sanitize_for_display(name));
                    push(
                        &mut rows,
                        "Send visible non-NULL values from one column through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Column: {column} (up to {} non-NULL value(s))",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::ColumnDistinctValues => {
                    doc.title = "Confirm copy distinct column values";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(|| "column".to_owned(), |name| sanitize_for_display(name));
                    push(
                        &mut rows,
                        "Send unique visible non-NULL values from one column through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Column: {column} (up to {} unique non-NULL value(s))",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::ColumnInList => {
                    doc.title = "Confirm copy column IN list";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(|| "column".to_owned(), |name| sanitize_for_display(name));
                    push(
                        &mut rows,
                        "Send visible distinct non-NULL IN (...) list through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Column: {column} (up to {} distinct non-NULL value(s))",
                            crate::query::copy_sql::DEFAULT_IN_LIST_MAX_VALUES
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::ColumnJsonArray => {
                    doc.title = "Confirm copy column as JSON array";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(|| "column".to_owned(), |name| sanitize_for_display(name));
                    push(
                        &mut rows,
                        "Send visible values from one column as a JSON array through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Column: {column} (up to {} value(s), preserving NULL)",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::ColumnSqlLiterals => {
                    doc.title = "Confirm copy column SQL literals";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(|| "column".to_owned(), |name| sanitize_for_display(name));
                    push(
                        &mut rows,
                        "Send distinct non-NULL values from one column as SQL literals through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Column: {column} (up to {} distinct non-NULL literal(s))",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::ColumnMarkdownList => {
                    doc.title = "Confirm copy column as Markdown list";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(|| "column".to_owned(), |name| sanitize_for_display(name));
                    push(
                        &mut rows,
                        "Send distinct non-NULL values from one column as a Markdown list through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!(
                            "Column: {column} (up to {} distinct non-NULL item(s))",
                            crate::query::copy_sql::MAX_TABLE_COPY_ROWS
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::ColumnStats => {
                    doc.title = "Confirm copy column quick-stats";
                    let column = model
                        .visible_result()
                        .and_then(|set| set.columns.get(pending.column))
                        .map_or_else(|| "column".to_owned(), |name| sanitize_for_display(name));
                    push(
                        &mut rows,
                        "Send selected column quick-stats summary through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        format!("Column: {column} ({} visible row(s))", pending.source_row),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::StatementSql => {
                    doc.title = "Confirm copy statement SQL";
                    push(
                        &mut rows,
                        "Send one SQL statement from the editor through the terminal?",
                        Token::Warning,
                    );
                    let span = if pending.source_row == pending.column {
                        format!("Statement: line {}", pending.source_row)
                    } else {
                        format!("Statement: lines {}-{}", pending.source_row, pending.column)
                    };
                    push(&mut rows, span, Token::Text);
                }
                crate::app::model::CopyKind::ObjectQualifiedName => {
                    doc.title = "Confirm copy qualified object name";
                    push(
                        &mut rows,
                        "Send one quoted object identifier through the terminal?",
                        Token::Warning,
                    );
                    push(
                        &mut rows,
                        "Source: selected object in Objects tree",
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanSummary => {
                    doc.title = "Confirm copy query plan summary";
                    push(
                        &mut rows,
                        "Send the active query plan summary through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanNode => {
                    doc.title = "Confirm copy query plan node";
                    push(
                        &mut rows,
                        "Send the selected query plan node details through the terminal?",
                        Token::Warning,
                    );
                    let source = if pending.column > 0 {
                        format!(
                            "Source: selected query plan node (node {} of {})",
                            pending.source_row + 1,
                            pending.column
                        )
                    } else {
                        "Source: selected query plan node".to_owned()
                    };
                    push(&mut rows, source, Token::Text);
                }
                crate::app::model::CopyKind::PlanMarkdown => {
                    doc.title = "Confirm copy query plan as Markdown";
                    push(
                        &mut rows,
                        "Send the active query plan Markdown table through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanJson => {
                    doc.title = "Confirm copy query plan as JSON";
                    push(
                        &mut rows,
                        "Send the active query plan JSON report through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanCsv => {
                    doc.title = "Confirm copy query plan as CSV";
                    push(
                        &mut rows,
                        "Send the active query plan CSV table through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanTsv => {
                    doc.title = "Confirm copy query plan as TSV";
                    push(
                        &mut rows,
                        "Send the active query plan TSV table through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanYaml => {
                    doc.title = "Confirm copy query plan as YAML";
                    push(
                        &mut rows,
                        "Send the active query plan YAML document through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanNdjson => {
                    doc.title = "Confirm copy query plan as NDJSON";
                    push(
                        &mut rows,
                        "Send the active query plan as NDJSON through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanMermaid => {
                    doc.title = "Confirm copy query plan as Mermaid";
                    push(
                        &mut rows,
                        "Send the active query plan as a Mermaid flowchart through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanDot => {
                    doc.title = "Confirm copy plan DOT";
                    push(
                        &mut rows,
                        "Send the active query plan as a Graphviz DOT graph through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanToml => {
                    doc.title = "Confirm copy plan TOML";
                    push(
                        &mut rows,
                        "Send the active query plan as a TOML document through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanXml => {
                    doc.title = "Confirm copy plan XML";
                    push(
                        &mut rows,
                        "Send the active query plan as an XML document through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanHtml => {
                    doc.title = "Confirm copy plan HTML";
                    push(
                        &mut rows,
                        "Send the active query plan as an HTML table through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanAscii => {
                    doc.title = "Confirm copy plan ASCII";
                    push(
                        &mut rows,
                        "Send the active query plan as an ASCII box table through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
                crate::app::model::CopyKind::PlanTree => {
                    doc.title = "Confirm copy plan tree";
                    push(
                        &mut rows,
                        "Send the active query plan as an indented ASCII tree through the terminal?",
                        Token::Warning,
                    );
                    let mode = if pending.column == 1 {
                        "EXPLAIN ANALYZE"
                    } else {
                        "EXPLAIN"
                    };
                    let nodes = pending.source_row;
                    push(
                        &mut rows,
                        format!(
                            "Source: {mode} ({nodes} node{})",
                            if nodes == 1 { "" } else { "s" }
                        ),
                        Token::Text,
                    );
                }
            }
            push(
                &mut rows,
                format!(
                    "Size: {} UTF-8 bytes, {} characters",
                    pending.bytes, pending.characters
                ),
                Token::Info,
            );
            push(
                &mut rows,
                format!("Path: {target} -> terminal clipboard sequence"),
                Token::Text,
            );
            push(
                &mut rows,
                "The terminal, local applications, SSH path, or multiplexer may observe or retain it.",
                Token::Danger,
            );
            push(
                &mut rows,
                "Ignatius writes only; it never reads or clears the clipboard.",
                Token::Text,
            );
            push(
                &mut rows,
                "Terminal acceptance is unconfirmed: this client can only know its write and flush.",
                Token::Text,
            );
        }
        Kind::Update => {
            let pending = model.pending_update.as_ref()?;
            doc.title = "Confirm cell update";
            doc.width = 104;
            doc.former_height = 17;
            doc.accept = "run this UPDATE once";
            push(&mut rows, "Review generated UPDATE", Token::Warning);
            push(
                &mut rows,
                format!(
                    "Target: {}.{}; column: {}",
                    sanitize_for_display(&pending.relation.schema),
                    sanitize_for_display(&pending.relation.relation),
                    sanitize_for_display(&pending.plan.target_column)
                ),
                Token::Text,
            );
            push(
                &mut rows,
                format!(
                    "Selected retained source row: {}",
                    pending.candidate.source_row.saturating_add(1)
                ),
                Token::Text,
            );
            let keys = pending
                .plan
                .key_columns
                .iter()
                .map(|name| sanitize_for_display(name))
                .collect::<Vec<_>>()
                .join(", ");
            push(
                &mut rows,
                format!("Primary-key identity: {keys}"),
                Token::Text,
            );
            push(
                &mut rows,
                if pending.plan.guarded {
                    "The structured edit requires the same column identity, observed value and safe type settings."
                } else {
                    "The replacement is literal text data, including empty text; it cannot add SQL syntax."
                },
                Token::Text,
            );
            if !pending.plan.guarded && pending.plan.optimistic_guard {
                push(
                    &mut rows,
                    "Optimistic check: the generated UPDATE verifies the observed cell value is still unchanged and the table has no inheritance children before applying.",
                    Token::Text,
                );
            }
            push(&mut rows, "Exact bound statement:", Token::Header);
            match pending.plan.bound_sql() {
                Ok(sql) => push(&mut rows, sql, Token::Text),
                Err(_) => {
                    doc.valid = false;
                    push(
                        &mut rows,
                        "The generated statement could not be rendered for review. Cancel and restage it.",
                        Token::Danger,
                    );
                }
            }
            push(&mut rows, "Nothing has been sent yet.", Token::Info);
            push(
                &mut rows,
                "The prior SELECT is a snapshot and will not be rerun automatically.",
                Token::Text,
            );
        }
        Kind::Import => {
            let pending = model.pending_import.as_ref()?;
            let options = &pending.options;
            doc.title = "Confirm production import";
            doc.accept = "import once";
            let display = |name: &str| sanitize_for_display(&crate::diagnostics::redact_text(name));
            let database = display(&pending.connection.database);
            push(
                &mut rows,
                format!("[PROD] Database: {database}"),
                Token::EnvironmentProduction,
            );
            push(
                &mut rows,
                format!(
                    "Destination: {}.{}",
                    display(&crate::query::identifiers::quote_identifier(
                        &options.schema
                    )),
                    display(&crate::query::identifiers::quote_identifier(&options.table))
                ),
                Token::Text,
            );
            push(
                &mut rows,
                if options.dry_run {
                    "Dry run: COPY rows, then roll back."
                } else {
                    "Import: commit the copied rows."
                },
                Token::Warning,
            );
            push(
                &mut rows,
                format!("Type the database name to continue: {database}"),
                Token::Text,
            );
            doc.input = Some(Input::Name(display(&pending.typed)));
            doc.typed_satisfied =
                !pending.typed.is_empty() && pending.typed == pending.connection.database;
        }
        Kind::Operation => {
            let pending = model.pending_operation.as_ref()?;
            let database = sanitize_for_display(&pending.database);
            push(
                &mut rows,
                format!("[PROD] Database: {database}"),
                Token::EnvironmentProduction,
            );
            match &pending.operation {
                crate::app::model::ScreenOperation::Maintenance(options) => {
                    doc.title = "Confirm production maintenance";
                    doc.accept = "run it once";
                    push(
                        &mut rows,
                        format!(
                            "Lock: {}",
                            crate::ops::estimate_maintenance_lock_level(&options.kind)
                        ),
                        Token::Danger,
                    );
                    push(
                        &mut rows,
                        if options.target.is_some() {
                            "Other sessions using this table may wait until it finishes."
                        } else {
                            "The whole database is chosen: it locks each table it rewrites in turn."
                        },
                        Token::Warning,
                    );
                    if let Some(Ok(limits)) = model
                        .maintenance_ops
                        .as_ref()
                        .and_then(|ops| ops.limits.as_ref())
                    {
                        push(
                            &mut rows,
                            format!("Time limits: {}", sanitize_for_display(&limits.describe())),
                            Token::Text,
                        );
                    }
                }
                crate::app::model::ScreenOperation::Routine(_) => {
                    doc.title = "Confirm production routine";
                    doc.accept = "call it once";
                    push(
                        &mut rows,
                        "Rollback is off: whatever this routine changes is kept.",
                        Token::Danger,
                    );
                }
            }
            preview(&mut rows, &pending.sql, false);
            push(
                &mut rows,
                format!("Type the database name to continue: {database}"),
                Token::Warning,
            );
            doc.input = Some(Input::Name(sanitize_for_display(&pending.typed)));
            doc.typed_satisfied = pending.is_satisfied();
        }
        Kind::Production | Kind::Analyze => {
            let (sql, impact, typed, required) = if kind == Kind::Production {
                let pending = model.pending_run.as_ref()?;
                doc.title = if model.pending_tx_commit {
                    "Confirm commit"
                } else if model.pending_read_only_disable {
                    "Confirm read-write mode"
                } else {
                    "Confirm"
                };
                doc.width = 80;
                doc.former_height = 12;
                doc.accept = "run it once";
                push(
                    &mut rows,
                    format!("[PROD] {target}"),
                    Token::EnvironmentProduction,
                );
                push(
                    &mut rows,
                    format!("This statement {}.", pending.impact.label()),
                    Token::Danger,
                );
                (
                    &pending.sql,
                    pending.impact,
                    &pending.typed,
                    &pending.required,
                )
            } else {
                let pending = model.pending_plan.as_ref()?;
                doc.title = "Confirm analyzed plan";
                doc.former_height = 14;
                doc.accept = "execute once and measure it";
                push(
                    &mut rows,
                    "EXPLAIN ANALYZE will execute the statement to measure it.",
                    Token::Danger,
                );
                push(
                    &mut rows,
                    "Side effects are possible. This client will not automatically roll it back.",
                    Token::Warning,
                );
                push(&mut rows, format!("Target: {target}"), Token::Text);
                (
                    &pending.sql,
                    pending.impact,
                    &pending.typed,
                    &pending.required,
                )
            };
            if let Some(note) = crate::query::legacy_only_note(&[sql]) {
                push(&mut rows, note, Token::Warning);
            }
            preview(&mut rows, sql, kind == Kind::Analyze);
            if impact.needs_typed_confirmation() {
                let displayed_required = if kind == Kind::Analyze {
                    crate::diagnostics::redact_text(required)
                } else {
                    required.clone()
                };
                let displayed_typed = if kind == Kind::Analyze {
                    crate::diagnostics::redact_text(typed)
                } else {
                    typed.clone()
                };
                push(
                    &mut rows,
                    format!(
                        "Type the database name to continue: {}",
                        sanitize_for_display(&displayed_required)
                    ),
                    Token::Warning,
                );
                doc.input = Some(Input::Name(sanitize_for_display(&displayed_typed)));
                doc.typed_satisfied = typed == required;
            }
            let advisory = if kind == Kind::Production {
                "This reads leading keywords only. Database permissions are the real control."
            } else {
                "Classification is advisory: database permissions remain the real control."
            };
            push(&mut rows, advisory, Token::Text);
        }
        Kind::Parameter => {
            let prompt = model.parameter_prompt.as_ref()?;
            doc.title = "Parameter";
            doc.input = Some(Input::Masked(prompt.typed_length()));
            push(
                &mut rows,
                format!(
                    "Parameter {} of {}: :{}",
                    prompt.active_index().saturating_add(1),
                    prompt.total(),
                    sanitize_for_display(prompt.active_name().unwrap_or("unknown"))
                ),
                Token::Focus,
            );
            push(
                &mut rows,
                "The answer is literal text data. Quotes, punctuation and newlines stay data; empty text is valid.",
                Token::Text,
            );
            push(
                &mut rows,
                "The SQL template stays unchanged and prompted values are kept nowhere in history.",
                Token::Text,
            );
        }
    }
    doc.rows = rows;
    Some(doc)
}

fn key(snapshot: &KeymapSnapshot, actions: &[Action]) -> String {
    actions
        .iter()
        .find_map(|action| {
            snapshot
                .bindings
                .iter()
                .find(|binding| binding.action == *action)
                .map(|binding| sanitize_for_display(&binding.key))
        })
        .unwrap_or_else(|| "unbound".to_owned())
}

fn acceptance_keys(snapshot: &KeymapSnapshot) -> String {
    let mut keys = Vec::new();
    for action in [Action::Activate, Action::RunBuffer] {
        if let Some(binding) = snapshot
            .bindings
            .iter()
            .find(|binding| binding.action == action)
        {
            let label = sanitize_for_display(&binding.key);
            if !keys.contains(&label) {
                keys.push(label);
            }
        }
    }
    if keys.is_empty() {
        "unbound".into()
    } else {
        keys.join("/")
    }
}

fn compact_navigation_key(label: &str) -> String {
    label
        .split('+')
        .map(|part| match part {
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Wraps disclosure text on word boundaries while preserving every character in
/// exact order, falling back to character wrapping only for unbroken tokens
/// wider than `width`.
fn wrap_prose_to_width(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for source in text.split('\n') {
        if source.is_empty() {
            lines.push(String::new());
            continue;
        }
        let lead_end = source
            .find(|ch: char| !ch.is_whitespace())
            .unwrap_or(source.len());
        if lead_end == source.len() {
            lines.extend(wrap_to_width(source, width));
            continue;
        }

        let mut current = String::new();
        let mut used = 0usize;
        if lead_end > 0 {
            let leading = &source[..lead_end];
            let leading_w = display_width(leading);
            if leading_w < width {
                current.push_str(leading);
                used = leading_w;
            } else {
                let mut chunks = wrap_to_width(leading, width);
                if let Some(last) = chunks.pop() {
                    lines.extend(chunks);
                    used = display_width(&last);
                    current = last;
                }
            }
        }

        let mut rest = &source[lead_end..];
        while !rest.is_empty() {
            let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let word = &rest[..word_end];
            let after_word = &rest[word_end..];
            let space_end = after_word
                .find(|ch: char| !ch.is_whitespace())
                .unwrap_or(after_word.len());
            let spaces = &after_word[..space_end];
            rest = &after_word[space_end..];

            let word_w = display_width(word);
            let spaces_w = display_width(spaces);
            let pair_w = word_w.saturating_add(spaces_w);

            if used.saturating_add(pair_w) <= width {
                current.push_str(word);
                current.push_str(spaces);
                used = used.saturating_add(pair_w);
            } else if word_w <= width {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                if pair_w <= width {
                    current.push_str(word);
                    current.push_str(spaces);
                    used = pair_w;
                } else {
                    current.push_str(word);
                    used = word_w;
                    for ch in spaces.chars() {
                        let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                        if used.saturating_add(ch_w) > width && !current.is_empty() {
                            lines.push(std::mem::take(&mut current));
                            used = 0;
                        }
                        current.push(ch);
                        used = used.saturating_add(ch_w);
                    }
                }
            } else {
                if !current.is_empty() && !current.chars().all(char::is_whitespace) {
                    lines.push(std::mem::take(&mut current));
                    used = 0;
                }
                for ch in word.chars().chain(spaces.chars()) {
                    let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                    if used.saturating_add(ch_w) > width && !current.is_empty() {
                        lines.push(std::mem::take(&mut current));
                        used = 0;
                    }
                    current.push(ch);
                    used = used.saturating_add(ch_w);
                }
            }
        }
        lines.push(current);
    }
    lines
}

fn horizontal_pad(inner_width: u16) -> u16 {
    u16::from(inner_width >= 20)
}

fn wrap_rows(rows: Vec<Row>, width: usize) -> Vec<Row> {
    rows.into_iter()
        .flat_map(|row| {
            wrap_prose_to_width(&row.text, width)
                .into_iter()
                .map(move |text| Row {
                    text,
                    token: row.token,
                })
        })
        .collect()
}

fn wrapped_rail(navigation: &str, state: &str, width: usize) -> Vec<String> {
    [navigation, state]
        .into_iter()
        .flat_map(|line| wrap_prose_to_width(line, width))
        .collect()
}

fn field(input: Input, width: usize, presentation: &Presentation) -> String {
    let cursor = if presentation.glyphs.is_ascii() {
        "|"
    } else {
        "\u{2588}"
    };
    let (label, value) = match input {
        Input::Masked(count) => {
            let room = width.saturating_sub(8);
            let dot = if presentation.glyphs.is_ascii() {
                "*"
            } else {
                "\u{2022}"
            };
            let value = if count == 0 {
                "(empty)".chars().take(room).collect()
            } else if count > room && room >= 3 {
                format!("{}...", dot.repeat(room - 3))
            } else {
                dot.repeat(count.min(room))
            };
            ("Value: ", value)
        }
        Input::Name(value) => {
            let room = width.saturating_sub(7);
            let truncated = display_width(&value) > room;
            let budget = room.saturating_sub(if truncated { 3 } else { 0 });
            let mut reversed = String::new();
            let mut used = 0usize;
            for character in value.chars().rev() {
                let size = display_width(&character.to_string());
                if used.saturating_add(size) > budget {
                    break;
                }
                reversed.push(character);
                used = used.saturating_add(size);
            }
            let tail = reversed.chars().rev().collect::<String>();
            (
                "Name: ",
                if truncated {
                    format!("...{tail}")
                } else {
                    tail
                },
            )
        }
    };
    format!("{label}{value}{cursor}")
}

/// Builds fresh content, canonical wrapped rows, stable rail space and admission.
pub(crate) fn build(
    model: &Model,
    kind: Kind,
    presentation: &Presentation,
    area: Rect,
) -> Option<View> {
    let doc = document(model, kind)?;
    let snapshot = if model.keymap_snapshot.is_empty() {
        crate::ui::Keymap::new().snapshot()
    } else {
        model.keymap_snapshot.clone()
    };
    let accept = acceptance_keys(&snapshot);
    let cancel = key(&snapshot, &[Action::Dismiss, Action::Cancel]);
    let up = key(
        &snapshot,
        &[Action::MovePage(Direction::Up), Action::Move(Direction::Up)],
    );
    let down = key(
        &snapshot,
        &[
            Action::MovePage(Direction::Down),
            Action::Move(Direction::Down),
        ],
    );
    let first = key(&snapshot, &[Action::MoveLineStart, Action::MoveBufferStart]);
    let last = key(&snapshot, &[Action::MoveLineEnd, Action::MoveBufferEnd]);
    let eligible = format!("{accept} to {}; {cancel} to cancel.", doc.accept);
    let blocked = format!("{accept} blocked: review to end; {cancel} to cancel.");
    let typed = format!("{accept} blocked: type exact name; {cancel} to cancel.");
    let input_rows = usize::from(doc.input.is_some());
    // Width does not depend on height, so use it to measure all rail states
    // before reducing outer clearance to preserve the required interaction rows.
    let preliminary = overlay_box(
        area,
        presentation,
        (doc.width, area.height),
        0,
        OverlayAnchor::Center,
    );
    let preliminary_inner_width = preliminary.width.saturating_sub(2);
    let pad = horizontal_pad(preliminary_inner_width);
    let width = usize::from(preliminary_inner_width.saturating_sub(pad.saturating_mul(2)));
    let navigation = if width < 34 {
        format!(
            "{}/{} {}/{} scroll",
            compact_navigation_key(&up),
            compact_navigation_key(&down),
            compact_navigation_key(&first),
            compact_navigation_key(&last),
        )
    } else if width < 50 {
        format!(
            "{}/{} scroll {}/{} top/end",
            compact_navigation_key(&up),
            compact_navigation_key(&down),
            compact_navigation_key(&first),
            compact_navigation_key(&last),
        )
    } else {
        format!("{up}/{down} scroll; {first}/{last} first/last.")
    };
    let eligible_rail = wrapped_rail(&navigation, &eligible, width);
    let blocked_rail = wrapped_rail(&navigation, &blocked, width);
    let typed_rail = wrapped_rail(&navigation, &typed, width);
    let rail_rows = eligible_rail
        .len()
        .max(blocked_rail.len())
        .max(typed_rail.len());
    let minimum = 2usize
        .saturating_add(2)
        .saturating_add(input_rows)
        .saturating_add(rail_rows);
    let available = overlay_box(
        area,
        presentation,
        (doc.width, area.height),
        u16::try_from(minimum).unwrap_or(u16::MAX),
        OverlayAnchor::Center,
    );
    let rows = wrap_rows(doc.rows, width);
    let desired = rows
        .len()
        .saturating_add(rail_rows)
        .saturating_add(input_rows)
        .saturating_add(2)
        .max(usize::from(doc.former_height));
    let height = available
        .height
        .min(u16::try_from(desired).unwrap_or(u16::MAX));
    let outer = Rect::new(
        available.x,
        area.y
            .saturating_add(area.height.saturating_sub(height) / 2),
        available.width,
        height,
    );
    let inner = Rect::new(
        outer.x.saturating_add(1),
        outer.y.saturating_add(1),
        outer.width.saturating_sub(2),
        outer.height.saturating_sub(2),
    );
    let final_pad = horizontal_pad(inner.width);
    let content_x = inner.x.saturating_add(final_pad);
    let content_width = inner.width.saturating_sub(final_pad.saturating_mul(2));
    let body_height =
        usize::from(inner.height).saturating_sub(rail_rows.saturating_add(input_rows));
    let usable = area.width >= super::USABLE_COLUMNS
        && area.height >= super::USABLE_ROWS
        && width >= 8
        && body_height >= 2;
    let body = Rect::new(
        content_x,
        inner.y,
        content_width,
        u16::try_from(body_height).unwrap_or(u16::MAX),
    );
    let max_scroll = rows.len().saturating_sub(body_height);
    let offset = model.review_scroll.min(max_scroll);
    let at_end = offset >= max_scroll;
    let ready = usable && doc.valid && at_end && doc.typed_satisfied;
    let mut rail = if !at_end || !doc.valid {
        blocked_rail
    } else if !doc.typed_satisfied {
        typed_rail
    } else {
        eligible_rail
    };
    rail.resize(rail_rows, String::new());
    let input_area = doc
        .input
        .as_ref()
        .map(|_| Rect::new(content_x, body.bottom(), content_width, 1));
    let rail_area = Rect::new(
        content_x,
        body.bottom()
            .saturating_add(u16::try_from(input_rows).unwrap_or(u16::MAX)),
        content_width,
        u16::try_from(rail_rows).unwrap_or(u16::MAX),
    );
    let input = doc.input.map(|value| field(value, width, presentation));
    let refusal = wrap_prose_to_width(
        &format!("Enlarge terminal to review. {cancel} to cancel."),
        usize::from(inner.width),
    );
    Some(View {
        title: doc.title,
        outer,
        body,
        input_area,
        rail_area,
        rows,
        input,
        rail,
        refusal,
        offset,
        max_scroll,
        usable,
        ready,
    })
}

#[cfg(test)]
mod tests;
