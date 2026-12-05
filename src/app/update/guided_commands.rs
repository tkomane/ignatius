//! Preview and apply local edits for the psql commands the client understands.

use super::{edit_editor, quit, sync_editor_after_buffer_change};
use crate::app::model::{Focus, Model, NamePrompt, NamePurpose, SubmissionSource};
use crate::app::palette::{
    Palette, PaletteCommand, PaletteEntry, PsqlEdit, PsqlEditBlock, PsqlScratchTarget, Purpose,
    ambiguous_watch_notice,
};
use crate::app::{Action, Effect};
use crate::buffer::MAX_EDITOR_BUFFERS;
use crate::diagnostics::redact_text;
use crate::metacommand::{
    COMMAND_TEMPLATES, DEFAULT_WATCH_INTERVAL_SECS, editable_argument, removable_command_span,
    watch_suffix,
};
use crate::query::value::sanitize_for_display;
use std::ops::Range;

pub(super) fn prepare(model: &mut Model) {
    let source = model.editor_submission(None);
    let target = PsqlScratchTarget::for_editor(model);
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
    let Some(span) = removable_command_span(model.editor.text()) else {
        model.buffer_notice = Some(
            ambiguous_watch_notice(model)
                .unwrap_or("The editor has no standalone psql command or trailing watch.")
                .to_owned(),
        );
        return;
    };
    let directive = &model.editor.text()[span.clone()];
    let directive = sanitize_for_display(&redact_text(directive));
    let mut palette = Palette::new(vec![PaletteEntry {
        label: "Remove command".to_owned(),
        detail: "Undo restores.".to_owned(),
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

pub(super) fn open_arguments(model: &mut Model) {
    if !crate::ui::layout::usable_terminal_size(model.size.0, model.size.1) {
        return;
    }
    let Some(argument) = editable_argument(model.editor.text()) else {
        model.buffer_notice = Some(
            ambiguous_watch_notice(model)
                .unwrap_or("No editable psql argument in the draft.")
                .to_owned(),
        );
        return;
    };
    model.name_prompt = Some(NamePrompt::for_psql_argument(
        &argument,
        model.editor_submission(None),
    ));
    model.focus = Focus::Editor;
}

pub(super) fn open_prepare_arguments(model: &mut Model) {
    let Some(palette) = model.palette.as_ref() else {
        return;
    };
    let Some(entry) = palette.selected_entry() else {
        return;
    };
    if !palette.prepare_arguments_available(model, &entry) {
        return;
    }
    let Some(summary) = palette.psql_prepare_summary(&entry) else {
        return;
    };
    let PaletteCommand::EditPsql { source, edit } = entry.command else {
        return;
    };
    let Some(argument) = edit.prepared_argument() else {
        return;
    };
    let mut prompt = NamePrompt::for_psql_argument(&argument, source);
    prompt.subject = summary;
    prompt.prepare_picker = model.palette.take().map(Box::new);
    model.name_prompt = Some(prompt);
}

pub(super) fn input_argument(prompt: &mut NamePrompt, text: &str) {
    let NamePurpose::EditPsqlArguments { error, .. } = &mut prompt.purpose else {
        return;
    };
    if text.is_empty() {
        return;
    }
    if text
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        *error = Some("Use one line without controls");
        return;
    }
    *error = None;
    prompt.insert_field_text(text);
}

pub(super) fn argument_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if matches!(action, Action::Dismiss | Action::Cancel) {
        if let Some(picker) = model
            .name_prompt
            .take()
            .and_then(|prompt| prompt.prepare_picker)
        {
            model.palette = Some(*picker);
        }
        return Vec::new();
    }
    if action == Action::Quit {
        return quit(model);
    }
    if !crate::ui::layout::usable_terminal_size(model.size.0, model.size.1) {
        return Vec::new();
    }
    let Some(prompt) = model.name_prompt.as_mut() else {
        return Vec::new();
    };
    match action {
        Action::Insert(ch) => input_argument(prompt, ch.encode_utf8(&mut [0; 4])),
        Action::Backspace | Action::DeleteForward => {
            if prompt.delete_from_field(action == Action::Backspace)
                && let NamePurpose::EditPsqlArguments { error, .. } = &mut prompt.purpose
            {
                *error = None;
            }
        }
        Action::Activate | Action::RunBuffer if prompt.can_confirm() => apply_argument(model),
        _ => prompt.move_field_caret(&action),
    }
    Vec::new()
}

fn apply_argument(model: &mut Model) {
    let Some(prompt) = model.name_prompt.as_ref() else {
        return;
    };
    let NamePurpose::EditPsqlArguments { source, .. } = prompt.purpose else {
        return;
    };
    if let Some(palette) = &prompt.prepare_picker {
        if let Some(PaletteCommand::EditPsql { edit, .. }) =
            palette.selected_entry().map(|entry| entry.command)
        {
            stage_prepared_argument(model, source, edit, palette.psql_scratch_target);
        }
        return;
    }
    let argument = (source == model.editor_submission(None))
        .then(|| editable_argument(model.editor.text()))
        .flatten();
    let Some(argument) = argument else {
        model.name_prompt = None;
        model.buffer_notice = Some("Editor changed. Reopen Edit psql arguments.".to_owned());
        return;
    };
    let replacement = match argument.replacement(&prompt.typed) {
        Ok(replacement) => replacement,
        Err(message) => {
            show_argument_error(model, message);
            return;
        }
    };
    let changed = replacement != argument.value;
    let range = argument.range;
    model.name_prompt = None;
    if changed {
        replace_directive_range(model, range, &replacement);
        model.buffer_notice = Some("Argument updated.".to_owned());
    }
}

fn stage_prepared_argument(
    model: &mut Model,
    source: SubmissionSource,
    edit: PsqlEdit,
    reviewed_target: Option<PsqlScratchTarget>,
) {
    if let Err(block) = edit.check(model, source, reviewed_target) {
        model.name_prompt = None;
        model.buffer_notice = Some(block.notice());
        return;
    }
    let (Some(prompt), Some(text)) = (model.name_prompt.as_ref(), edit.prepared_text()) else {
        return;
    };
    let Some(argument) = editable_argument(text) else {
        return;
    };
    let replacement = match argument.replacement(&prompt.typed) {
        Ok(replacement) => replacement,
        Err(message) => {
            show_argument_error(model, message);
            return;
        }
    };
    let mut staged = text.to_owned();
    staged.replace_range(argument.range, &replacement);
    model.name_prompt = None;
    apply_reviewed(model, edit, reviewed_target, Some(&staged));
}

fn show_argument_error(model: &mut Model, message: &'static str) {
    if let Some(prompt) = &mut model.name_prompt
        && let NamePurpose::EditPsqlArguments { error, .. } = &mut prompt.purpose
    {
        *error = Some(message);
    }
}

fn replace_directive_range(model: &mut Model, range: Range<usize>, replacement: &str) {
    edit_editor(model, |editor| {
        let caret = editor.cursor();
        let replacement_end = range.start + replacement.len();
        let caret = if caret >= range.end {
            replacement_end + (caret - range.end)
        } else if caret >= range.start {
            replacement_end
        } else {
            caret
        };
        editor.replace_range(range, replacement);
        editor.set_cursor(caret);
    });
}

pub(super) fn apply(
    model: &mut Model,
    source: SubmissionSource,
    edit: PsqlEdit,
    reviewed_target: Option<PsqlScratchTarget>,
) {
    if let Err(block) = edit.check(model, source, reviewed_target) {
        model.buffer_notice = Some(block.notice());
        return;
    }
    apply_reviewed(model, edit, reviewed_target, None);
}

fn apply_reviewed(
    model: &mut Model,
    edit: PsqlEdit,
    reviewed_target: Option<PsqlScratchTarget>,
    staged_text: Option<&str>,
) {
    let notice = match edit {
        PsqlEdit::Prepare(literal) => {
            if reviewed_target == Some(PsqlScratchTarget::New) && !new_scratch_tab(model) {
                return;
            }
            let text = staged_text.unwrap_or(literal);
            edit_editor(model, |editor| editor.replace_range(0..0, text));
            if model.connection.is_usable() {
                format!("Prepared {literal}. Edit it or run the buffer.")
            } else {
                format!("Prepared {literal}.")
            }
        }
        PsqlEdit::AppendWatch(suffix) => {
            let end = model.editor.text().len();
            let text = staged_text.unwrap_or(suffix);
            edit_editor(model, |editor| editor.replace_range(end..end, text));
            if model.connection.is_usable() {
                "Watch added. Run the buffer to start it.".to_owned()
            } else {
                "Watch added.".to_owned()
            }
        }
        PsqlEdit::Remove(span) => {
            replace_directive_range(model, span, "");
            "psql command removed. Undo restores it.".to_owned()
        }
    };
    model.focus = Focus::Editor;
    model.buffer_notice = Some(notice);
}

pub(super) fn new_scratch_tab(model: &mut Model) -> bool {
    if model.buffers.count() >= MAX_EDITOR_BUFFERS {
        model.buffer_notice = Some(PsqlEditBlock::AtLimit.notice());
        return false;
    }
    let previous = model.buffers.active_buffer().id;
    model.sync_active_buffer_from_editor();
    model.buffers.new_buffer(None, None);
    sync_editor_after_buffer_change(model, previous);
    true
}
