//! Preview and apply local edits for the psql commands the client understands.

use super::{edit_editor, sync_editor_after_buffer_change};
use crate::app::message::Action;
use crate::app::model::{Focus, Model, SubmissionSource};
use crate::app::palette::{
    Palette, PaletteCommand, PaletteEntry, PsqlEdit, PsqlScratchTarget, Purpose,
};
use crate::buffer::MAX_EDITOR_BUFFERS;
use crate::diagnostics::redact_text;
use crate::metacommand::{
    COMMAND_TEMPLATES, DEFAULT_WATCH_INTERVAL_SECS, command_span, watch_suffix,
};
use crate::query::value::sanitize_for_display;

pub(super) fn prepare(model: &mut Model) {
    let source = model.editor_submission(None);
    let target = scratch_target(model);
    let destination = target.tab_label();
    let mut entries = Vec::with_capacity(COMMAND_TEMPLATES.len() + 1);
    if let Some(suffix) = watch_suffix(model.editor.text()) {
        entries.push(PaletteEntry {
            label: r"\watch  Append to editor SQL".to_owned(),
            detail: format!(
                "Current tab | Run to watch this query every {DEFAULT_WATCH_INTERVAL_SECS}s"
            ),
            group: "psql",
            command: PaletteCommand::EditPsql {
                source,
                edit: PsqlEdit::AppendWatch(suffix),
            },
        });
    }
    entries.extend(COMMAND_TEMPLATES.iter().map(|template| PaletteEntry {
        label: format!("{}  {}", template.literal, template.description),
        detail: format!("{destination} | {}", template.syntax),
        group: "psql",
        command: PaletteCommand::EditPsql {
            source,
            edit: PsqlEdit::Prepare(template.literal),
        },
    }));
    let mut palette = Palette::new(entries);
    palette.purpose = Purpose::PreparePsql;
    palette.psql_scratch_target = Some(target);
    model.palette = Some(palette);
}

pub(super) fn review_removal(model: &mut Model) {
    let Some(span) = command_span(model.editor.text()) else {
        model.buffer_notice =
            Some("The editor has no standalone psql command or trailing watch.".to_owned());
        return;
    };
    let directive = &model.editor.text()[span.clone()];
    let directive = sanitize_for_display(&redact_text(directive));
    let detail = crate::ui::widgets::bound_key(model, &Action::Dismiss).map_or_else(
        || "Undo restores the directive.".to_owned(),
        |key| format!("[{key}] Keep  Undo restores."),
    );
    let mut palette = Palette::new(vec![PaletteEntry {
        label: "Remove command".to_owned(),
        detail,
        group: "psql",
        command: PaletteCommand::EditPsql {
            source: model.editor_submission(None),
            edit: PsqlEdit::Remove(span),
        },
    }]);
    palette.purpose = Purpose::RemovePsql;
    palette.context_note = Some(directive);
    model.palette = Some(palette);
}

pub(super) fn apply(
    model: &mut Model,
    source: SubmissionSource,
    edit: PsqlEdit,
    reviewed_target: Option<PsqlScratchTarget>,
) {
    if source != model.editor_submission(None) {
        model.buffer_notice = Some("The editor changed. Open the command picker again.".to_owned());
        return;
    }
    let notice = match edit {
        PsqlEdit::Prepare(literal) => {
            let target = scratch_target(model);
            if reviewed_target != Some(target) {
                model.buffer_notice = Some("Tab target changed. Reopen the picker.".to_owned());
                return;
            }
            if target != PsqlScratchTarget::Current && !new_scratch_tab(model) {
                return;
            }
            edit_editor(model, |editor| editor.replace_range(0..0, literal));
            format!("Prepared {literal}. Edit it or run the buffer.")
        }
        PsqlEdit::AppendWatch(suffix) => {
            let end = model.editor.text().len();
            edit_editor(model, |editor| editor.replace_range(end..end, suffix));
            "Watch added. Run the buffer to start it.".to_owned()
        }
        PsqlEdit::Remove(span) => {
            edit_editor(model, |editor| {
                let caret = editor.cursor();
                let caret = if caret >= span.end {
                    caret - span.len()
                } else {
                    caret.min(span.start)
                };
                editor.replace_range(span, "");
                editor.set_cursor(caret);
            });
            "psql command removed. Undo restores it.".to_owned()
        }
    };
    model.focus = Focus::Editor;
    model.buffer_notice = Some(notice);
}

fn scratch_target(model: &Model) -> PsqlScratchTarget {
    let buffer = model.buffers.active_buffer();
    if model.editor.text().is_empty()
        && buffer.file_path.is_none()
        && buffer.saved_query_name.is_none()
    {
        PsqlScratchTarget::Current
    } else if model.buffers.count() < MAX_EDITOR_BUFFERS {
        PsqlScratchTarget::New
    } else {
        PsqlScratchTarget::AtLimit
    }
}

pub(super) fn new_scratch_tab(model: &mut Model) -> bool {
    if model.buffers.count() >= MAX_EDITOR_BUFFERS {
        model.buffer_notice = Some(format!(
            "Close a tab before opening another. {MAX_EDITOR_BUFFERS} tabs are open."
        ));
        return false;
    }
    let previous = model.buffers.active_buffer().id;
    model.sync_active_buffer_from_editor();
    model.buffers.new_buffer(None, None);
    sync_editor_after_buffer_change(model, previous);
    true
}
