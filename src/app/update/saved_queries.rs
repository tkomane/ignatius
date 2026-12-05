//! Saved SQL picker, editor identity and recoverable local removal.

use super::{FILE_CHANGED_REVIEW_NOTE, clear_find_replace, edit_editor, guided_commands};
use crate::app::message::Effect;
use crate::app::model::{Focus, Model, SubmissionSource};
use crate::app::palette::{Palette, PaletteCommand, PaletteEntry, Purpose};
use crate::diagnostics::{Diagnostic, DiagnosticKind, redact_text};
use crate::platform::{FileVersion, ReviewedRemoval};
use crate::queries::SavedQuery;
use crate::query::result::Notice;
use crate::query::value::sanitize_for_display;
use std::path::PathBuf;

pub(super) fn open_picker(model: &mut Model, purpose: Purpose) -> Vec<Effect> {
    clear_find_replace(model);
    model.saved_queries_request = model.saved_queries_request.wrapping_add(1);
    let mut palette = Palette::new(Vec::new());
    palette.purpose = purpose;
    palette.loading = true;
    model.palette = Some(palette);
    vec![Effect::ListQueries(model.saved_queries_request)]
}

pub(super) fn finish_listing(
    model: &mut Model,
    request: u64,
    result: Result<Vec<SavedQuery>, Diagnostic>,
) {
    let waiting = model
        .palette
        .as_ref()
        .is_some_and(|palette| palette.loading && palette.purpose.lists_saved_queries());
    if !waiting || model.saved_queries_request != request {
        return;
    }
    let Some(waiting) = model.palette.take() else {
        return;
    };
    match result {
        Ok(queries) => {
            let mut palette = if waiting.purpose == Purpose::RemoveSavedQueries {
                Palette::removable_saved_queries(&queries)
            } else {
                Palette::from_saved_queries(&queries)
            };
            palette.query = waiting.query;
            model.palette = Some(palette);
        }
        Err(error) => model.error = Some(error),
    }
}

pub(super) fn finish_save(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    result: Result<PathBuf, Diagnostic>,
) {
    let path = match result {
        Ok(path) => path,
        Err(error) => {
            model.error = Some(error);
            return;
        }
    };
    if let SubmissionSource::Editor {
        buffer_id,
        revision,
        ..
    } = source
    {
        if model.buffers.active_buffer().id == buffer_id {
            if model.editor.revision() == revision {
                model.editor.mark_saved();
                model.sync_active_buffer_from_editor();
                model.buffers.active_buffer_mut().saved_query_name = Some(name);
            }
        } else if let Some(buffer) = model
            .buffers
            .buffers
            .iter_mut()
            .find(|buffer| buffer.id == buffer_id && buffer.editor.revision() == revision)
        {
            buffer.editor.mark_saved();
            buffer.saved_query_name = Some(name);
        }
    }
    model.notices.push(Notice {
        severity: "SAVED".to_owned(),
        message: path.display().to_string(),
        code: None,
    });
    if model.allows_motion() {
        model.motion.begin_notice_settle();
    }
}

pub(super) fn finish_open(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    result: Result<Option<String>, Diagnostic>,
) {
    if model.editor_submission(None) != source {
        model.buffer_notice =
            Some("The editor changed while opening the query. Open it again.".to_owned());
        return;
    }
    match result {
        Ok(Some(text)) => {
            let active = model.buffers.active_buffer();
            let preserve = model.editor.is_modified()
                || active.file_path.is_some()
                || active.saved_query_name.is_some();
            if preserve && !guided_commands::new_scratch_tab(model) {
                return;
            }
            clear_find_replace(model);
            edit_editor(model, |editor| editor.set_text(text));
            model.buffers.active_buffer_mut().saved_query_name = Some(name);
            model.focus = Focus::Editor;
        }
        Ok(None) => model.buffer_notice = Some("File changed. Reopen.".to_owned()),
        Err(error) => model.error = Some(error),
    }
}

pub(super) fn review_removal(
    model: &mut Model,
    name: String,
    path: PathBuf,
    version: Option<FileVersion>,
) {
    let Some(version) = version else {
        model.error = Some(
            Diagnostic::new(
                DiagnosticKind::Usage,
                "Could not verify the saved query.",
                "reviewing a saved query for removal",
            )
            .next_action("check that the file can be read, then reopen Saved Queries"),
        );
        return;
    };
    let safe_name = sanitize_for_display(&redact_text(&name));
    let leaf = path
        .file_name()
        .and_then(|leaf| leaf.to_str())
        .unwrap_or(&name);
    let relative = name.split_once('/').map_or_else(
        || leaf.to_owned(),
        |(collection, _)| format!("{collection}/{leaf}"),
    );
    let file = sanitize_for_display(&redact_text(&relative));
    let mut palette = Palette::new(vec![
        PaletteEntry {
            label: format!("Keep {safe_name}"),
            detail: file.clone(),
            group: "Keep",
            command: PaletteCommand::KeepSavedQuery,
        },
        PaletteEntry {
            label: format!("Remove {safe_name}"),
            detail: format!("Move {file} to its .removed sibling"),
            group: "Remove",
            command: PaletteCommand::RemoveSavedQuery {
                name,
                path,
                version,
            },
        },
    ]);
    palette.purpose = Purpose::ConfirmSavedRemoval;
    palette.context_note = Some(format!("Selected file  {file}"));
    model.palette = Some(palette);
}

pub(super) fn finish_removal(model: &mut Model, result: Result<ReviewedRemoval, Diagnostic>) {
    match result {
        Ok(ReviewedRemoval::Moved(path)) => {
            let file = sanitize_for_display(&redact_text(&path.display().to_string()));
            model.buffer_notice = Some(format!(
                "Saved query moved to {file}. Rename it back to restore."
            ));
        }
        Ok(ReviewedRemoval::Changed) => {
            model.buffer_notice = Some(FILE_CHANGED_REVIEW_NOTE.to_owned());
        }
        Err(error) => model.error = Some(error),
    }
}
