//! Saved SQL picker, editor identity and recoverable local removal.

use super::{
    FILE_CHANGED_REVIEW_NOTE, asked_before_quitting, clear_find_replace, edit_editor,
    guided_commands, quit,
};
use crate::app::message::Effect;
use crate::app::model::{Focus, Model, NamePrompt, NamePurpose, SavingQuery, SubmissionSource};
use crate::app::palette::{Palette, PaletteCommand, PaletteEntry, Purpose};
use crate::diagnostics::{Diagnostic, DiagnosticKind, redact_text};
use crate::platform::{FileVersion, ReviewedRemoval};
use crate::queries::{SavedQuery, SavedQueryRevision, SavedQueryWrite, SavedQueryWriteIntent};
use crate::query::result::Notice;
use crate::query::value::sanitize_for_display;
use std::path::{Path, PathBuf};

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

pub(super) fn submit_save(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
) -> Vec<Effect> {
    if !current_save_source(model, source) {
        model.name_prompt = None;
        return Vec::new();
    }
    if let Some(hint) = crate::queries::save_name_hint(&name) {
        if let Some(prompt) = &mut model.name_prompt {
            prompt.set_name_error(Some(hint));
        }
        return Vec::new();
    }
    let known = model.buffers.active_buffer().saved_query_revision.clone();
    request_save(model, name, source, SavedQueryWriteIntent::Save(known))
}

pub(super) fn replace(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    target: SavedQueryRevision,
) -> Vec<Effect> {
    if !current_save_source(model, source) {
        return Vec::new();
    }
    request_save(model, name, source, SavedQueryWriteIntent::Replace(target))
}

fn request_save(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    intent: SavedQueryWriteIntent,
) -> Vec<Effect> {
    model.saved_query_write_request = model.saved_query_write_request.wrapping_add(1);
    let request = model.saved_query_write_request;
    let mut prompt = NamePrompt::for_query(name.clone(), source);
    prompt.purpose = NamePurpose::SaveQuery {
        source,
        request: Some(request),
        error: None,
    };
    prompt.note = "Saving query...".to_owned();
    model.name_prompt = Some(prompt);
    model.saving_query = Some(SavingQuery {
        request,
        source,
        then_quit: false,
    });
    vec![Effect::SaveQuery {
        name,
        sql: model.editor.text().to_owned(),
        source,
        request,
        intent,
    }]
}

fn current_save_source(model: &mut Model, source: SubmissionSource) -> bool {
    if model.editor_submission(None) == source {
        true
    } else {
        model.buffer_notice = Some("Reopen Save query. Editor changed.".to_owned());
        false
    }
}

pub(super) fn edit_name(model: &mut Model, name: String, source: SubmissionSource) {
    if current_save_source(model, source) {
        model.name_prompt = Some(NamePrompt::for_query(name, source));
    }
}

pub(super) fn finish_save(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    request: u64,
    result: Result<SavedQueryWrite, Diagnostic>,
) -> Vec<Effect> {
    let then_quit = model
        .saving_query
        .take_if(|saving| saving.request == request)
        .is_some_and(|saving| saving.then_quit);
    let awaiting = model
        .name_prompt
        .as_ref()
        .and_then(NamePrompt::save_request)
        == Some(request);
    if awaiting {
        model.name_prompt = None;
    }
    match result {
        Ok(SavedQueryWrite::Saved { revision, recovery }) => {
            let path = saved_path(&revision.path);
            let current = acknowledge_save(model, name, source, revision);
            let message = if let Some(previous) = recovery {
                format!("{path}. Previous file kept at {}.", saved_path(&previous))
            } else {
                path
            };
            model.buffer_notice = Some(if current {
                format!("Saved to {message}")
            } else {
                format!("Saved an earlier draft to {message}")
            });
            model.notices.push(Notice {
                severity: if current {
                    "SAVED"
                } else {
                    "SAVED EARLIER DRAFT"
                }
                .to_owned(),
                message,
                code: None,
                ..Notice::default()
            });
            if model.allows_motion() {
                model.motion.begin_notice_settle();
            }
            if then_quit && !asked_before_quitting(model) {
                return quit(model);
            }
        }
        Ok(SavedQueryWrite::Review(target)) if awaiting && current_save_source(model, source) => {
            review_replacement(model, name, source, target);
        }
        Ok(SavedQueryWrite::Changed) if awaiting && current_save_source(model, source) => {
            let mut prompt = NamePrompt::for_query(name, source);
            prompt.note = "File changed. Review save again.".to_owned();
            model.name_prompt = Some(prompt);
        }
        Ok(SavedQueryWrite::Review(_) | SavedQueryWrite::Changed) => {}
        Err(error) => model.error = Some(error),
    }
    Vec::new()
}

fn acknowledge_save(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    saved: SavedQueryRevision,
) -> bool {
    let SubmissionSource::Editor {
        buffer_id,
        revision,
        ..
    } = source
    else {
        return false;
    };
    if model.buffers.active_buffer().id == buffer_id {
        if model.editor.revision() != revision {
            return false;
        }
        model.editor.mark_saved();
        model.sync_active_buffer_from_editor();
        let buffer = model.buffers.active_buffer_mut();
        buffer.saved_query_name = Some(name);
        buffer.saved_query_revision = Some(saved);
        true
    } else if let Some(buffer) = model
        .buffers
        .buffers
        .iter_mut()
        .find(|buffer| buffer.id == buffer_id && buffer.editor.revision() == revision)
    {
        buffer.editor.mark_saved();
        buffer.saved_query_name = Some(name);
        buffer.saved_query_revision = Some(saved);
        true
    } else {
        false
    }
}

fn saved_path(path: &Path) -> String {
    sanitize_for_display(&redact_text(&path.display().to_string()))
}

fn review_replacement(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    target: SavedQueryRevision,
) {
    let mut choices = vec![PaletteEntry {
        label: "Edit name".to_owned(),
        detail: String::new(),
        group: "Save",
        command: PaletteCommand::EditSavedQueryName {
            name: name.clone(),
            source,
        },
    }];
    let note = if let Some(file) = reviewable_filename(&name, &target.path) {
        choices.push(PaletteEntry {
            label: "Replace file".to_owned(),
            detail: String::new(),
            group: "Save",
            command: PaletteCommand::ReplaceSavedQuery {
                name,
                source,
                target,
            },
        });
        format!("Selected file  {file}")
    } else {
        "Filename hidden by redaction.".to_owned()
    };
    let mut palette = Palette::new(choices);
    palette.purpose = Purpose::ConfirmSavedReplacement;
    palette.context_note = Some(note);
    model.palette = Some(palette);
}

pub(super) fn finish_open(
    model: &mut Model,
    name: String,
    source: SubmissionSource,
    revision: SavedQueryRevision,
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
            let buffer = model.buffers.active_buffer_mut();
            buffer.saved_query_name = Some(name);
            buffer.saved_query_revision = Some(revision);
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
    let mut choices = Vec::new();
    let note = if let Some(file) = reviewable_filename(&name, &path) {
        let safe_name = sanitize_for_display(&redact_text(&name));
        choices.push(PaletteEntry {
            label: format!("Keep {safe_name}"),
            detail: file.clone(),
            group: "Keep",
            command: PaletteCommand::KeepSavedQuery,
        });
        choices.push(PaletteEntry {
            label: format!("Remove {safe_name}"),
            detail: format!("Move {file} to its .removed sibling"),
            group: "Remove",
            command: PaletteCommand::RemoveSavedQuery {
                name,
                path,
                version,
            },
        });
        format!("Selected file  {file}")
    } else {
        choices.push(PaletteEntry {
            label: "Keep".to_owned(),
            detail: String::new(),
            group: "",
            command: PaletteCommand::KeepSavedQuery,
        });
        "Filename hidden by redaction.".to_owned()
    };
    let mut palette = Palette::new(choices);
    palette.purpose = Purpose::ConfirmSavedRemoval;
    palette.context_note = Some(note);
    model.palette = Some(palette);
}

fn reviewable_filename(name: &str, path: &Path) -> Option<String> {
    let leaf = path
        .file_name()
        .and_then(|leaf| leaf.to_str())
        .unwrap_or(name);
    let file = name.split_once('/').map_or_else(
        || leaf.to_owned(),
        |(collection, _)| format!("{collection}/{leaf}"),
    );
    (redact_text(&file) == file).then(|| sanitize_for_display(&file))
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
