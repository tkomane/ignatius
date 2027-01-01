use super::*;

fn typed(text: &str) -> Editor {
    let mut editor = Editor::default();
    for ch in text.chars() {
        if ch == '\n' {
            editor.insert_newline();
        } else {
            editor.insert(ch);
        }
    }
    editor
}

#[test]
fn completion_replacement_is_one_undoable_edit() {
    let mut editor = Editor::with_text("SELECT ord");
    editor.replace_range(7..10, "\"orders\"");
    assert_eq!(editor.text(), "SELECT \"orders\"");
    assert_eq!(editor.cursor(), "SELECT \"orders\"".len());
    assert!(editor.is_modified());

    editor.undo();
    assert_eq!(editor.text(), "SELECT ord");
    assert_eq!(editor.cursor(), "SELECT ord".len());
    assert!(!editor.can_undo());
}

#[test]
fn completion_replacement_preserves_utf8_boundaries() {
    let mut editor = Editor::with_text("SELECT café");
    let start = "SELECT ".len();
    editor.replace_range(start..editor.text().len(), "\"café\"");
    assert_eq!(editor.text(), "SELECT \"café\"");
    assert_eq!(editor.cursor(), editor.text().len());
}

#[test]
fn formatted_buffer_replacement_is_one_edit_with_cursor_recovery() {
    let source = "select café,total from orders where total>0;";
    let source_cursor = source.find("total>0").expect("token") + "total".len();
    let mut editor = Editor::with_text(source);
    editor.set_cursor(source_cursor);
    let formatted = crate::query::format_sql(source, source_cursor).expect("format");

    editor.replace_range(0..source.len(), &formatted.text);
    editor.set_cursor(formatted.cursor);
    assert!(editor.is_modified());
    assert!(editor.can_undo());
    assert!(editor.text().is_char_boundary(editor.cursor()));

    editor.undo();
    assert_eq!(editor.text(), source);
    assert_eq!(editor.cursor(), source_cursor);
    assert!(!editor.can_undo());
    editor.redo();
    assert_eq!(editor.text(), formatted.text);
    assert_eq!(editor.cursor(), formatted.cursor);
}

#[test]
fn formatted_cursor_fixtures_stay_on_ascii_and_unicode_character_boundaries() {
    for (source, token, inside) in [
        ("select total from orders;", "total", "tot"),
        ("select café from orders;", "café", "ca"),
    ] {
        let source_cursor = source.find(token).expect("token") + inside.len();
        let formatted = crate::query::format_sql(source, source_cursor).expect("format");
        let mut editor = Editor::with_text(source);
        editor.set_cursor(source_cursor);
        editor.replace_range(0..source.len(), &formatted.text);
        editor.set_cursor(formatted.cursor);
        assert!(editor.text().is_char_boundary(editor.cursor()));
        assert!(editor.cursor() <= editor.text().len());
    }
}

#[test]
fn a_noop_format_replacement_does_not_change_revision_or_history() {
    let source = "SELECT 1\nFROM orders;";
    let mut editor = Editor::with_text(source);
    editor.set_cursor(4);
    let revision = editor.revision();
    let cursor = editor.cursor();
    editor.replace_range(0..source.len(), source);
    assert_eq!(editor.revision(), revision);
    assert_eq!(editor.cursor(), cursor);
    assert!(!editor.can_undo());
    assert!(!editor.is_modified());
}

#[test]
fn text_revision_changes_for_edits_but_not_cursor_positioning() {
    let mut editor = Editor::with_text("SELECT café");
    let initial = editor.revision();
    editor.set_cursor("SELECT ".len() + "caf".len());
    assert_eq!(editor.revision(), initial);
    assert!(!editor.is_modified());
    assert!(!editor.can_undo());

    editor.insert('!');
    assert_eq!(editor.revision(), initial + 1);
    editor.undo();
    assert_eq!(editor.revision(), initial + 2);
    editor.redo();
    assert_eq!(editor.revision(), initial + 3);
}

#[test]
fn cursor_setter_clamps_invalid_offsets_without_splitting_utf8() {
    let mut editor = Editor::with_text("café");
    editor.set_cursor(4);
    assert_eq!(
        editor.cursor(),
        3,
        "the caret backs up to a character boundary"
    );
    editor.set_cursor(999);
    assert_eq!(editor.cursor(), editor.text().len());
}

#[test]
fn vertical_movement_keeps_the_column_it_started_from() {
    // The behaviour every editor has and every text field lacks: passing
    // through a short line must not forget where the cursor was.
    let mut editor = Editor::with_text("SELECT customer_id\nFROM x\nWHERE total > 100");
    editor.move_buffer_start();
    for _ in 0..15 {
        editor.move_right();
    }
    assert_eq!(editor.position(), (1, 16));

    editor.move_down();
    assert_eq!(editor.position(), (2, 7), "the short line clamps");
    editor.move_down();
    assert_eq!(
        editor.position(),
        (3, 16),
        "and the column comes back on a line long enough for it"
    );

    editor.move_up();
    editor.move_up();
    assert_eq!(editor.position(), (1, 16));
}

#[test]
fn vertical_movement_stops_at_the_ends_rather_than_doing_nothing() {
    let mut editor = Editor::with_text("one\ntwo");
    editor.move_buffer_start();
    editor.move_right();
    editor.move_up();
    assert_eq!(editor.cursor(), 0, "up on the first line goes to the start");

    editor.move_buffer_end();
    editor.move_left();
    editor.move_down();
    assert_eq!(
        editor.cursor(),
        editor.text().len(),
        "down on the last line goes to the end"
    );
}

#[test]
fn line_and_buffer_keys_land_where_they_say() {
    let mut editor = Editor::with_text("SELECT 1\nFROM orders\nWHERE id = 2");
    editor.move_buffer_start();
    editor.move_down();
    editor.move_line_end();
    assert_eq!(editor.position(), (2, 12));
    editor.move_line_start();
    assert_eq!(editor.position(), (2, 1));
    editor.move_buffer_end();
    assert_eq!(editor.position(), (3, 13));
    editor.move_buffer_start();
    assert_eq!(editor.position(), (1, 1));
}

#[test]
fn word_movement_treats_identifiers_and_punctuation_as_separate_words() {
    let mut editor = Editor::with_text("SELECT orders.customer_id FROM t");
    editor.move_buffer_start();

    editor.move_word_right();
    assert_eq!(editor.position().1, 7, "past SELECT");
    editor.move_word_right();
    assert_eq!(editor.position().1, 14, "past orders");
    editor.move_word_right();
    assert_eq!(editor.position().1, 15, "past the dot on its own");
    editor.move_word_right();
    assert_eq!(editor.position().1, 26, "past customer_id");

    editor.move_word_left();
    assert_eq!(editor.position().1, 15, "back to the start of customer_id");
    editor.move_word_left();
    assert_eq!(editor.position().1, 14);
    editor.move_word_left();
    assert_eq!(editor.position().1, 8, "back to the start of orders");
}

#[test]
fn word_movement_stops_at_the_ends() {
    let mut editor = Editor::with_text("word");
    editor.move_buffer_start();
    editor.move_word_left();
    assert_eq!(editor.cursor(), 0);
    editor.move_buffer_end();
    editor.move_word_right();
    assert_eq!(editor.cursor(), 4);

    let mut empty = Editor::default();
    empty.move_word_left();
    empty.move_word_right();
    empty.move_up();
    empty.move_down();
    assert_eq!(empty.cursor(), 0, "an empty buffer survives every key");
}

#[test]
fn a_new_line_keeps_the_indentation_of_the_one_it_left() {
    let mut editor = typed("SELECT 1\n    FROM orders");
    editor.insert_newline();
    editor.insert('W');
    assert_eq!(
        editor.text(),
        "SELECT 1\n    FROM orders\n    W",
        "indented SQL that loses its indent is SQL people stop indenting"
    );

    // Splitting a line in the middle copies only the indentation before the
    // cursor, so no leading space is invented.
    let mut editor = Editor::with_text("  abc");
    editor.move_buffer_start();
    editor.move_right();
    editor.insert_newline();
    assert_eq!(
        editor.text(),
        " \n  abc",
        "only the indent before the cursor is copied; the rest of the line \
         keeps its own characters"
    );
}

#[test]
fn deleting_forwards_backwards_and_by_word_all_respect_characters() {
    let mut editor = Editor::with_text("SELECT héllo 日本;");
    editor.move_buffer_end();
    editor.delete_word_left();
    assert_eq!(editor.text(), "SELECT héllo 日本");
    editor.delete_word_left();
    assert_eq!(editor.text(), "SELECT héllo ");
    assert!(editor.text().is_char_boundary(editor.cursor()));

    editor.move_buffer_start();
    editor.delete_forward();
    assert_eq!(editor.text(), "ELECT héllo ");
    for _ in 0..50 {
        editor.delete_forward();
    }
    assert!(editor.text().is_empty());
    editor.delete_forward();
    editor.backspace();
    assert!(editor.text().is_empty(), "both ends are no-ops, not panics");
}

#[test]
fn undo_takes_back_a_word_at_a_time_and_redo_puts_it_back() {
    let mut editor = typed("SELECT one two");
    assert_eq!(editor.text(), "SELECT one two");

    editor.undo();
    assert_eq!(editor.text(), "SELECT one ", "a word is one step");
    editor.undo();
    assert_eq!(editor.text(), "SELECT ");
    assert!(editor.can_redo());

    editor.redo();
    assert_eq!(editor.text(), "SELECT one ");
    editor.redo();
    assert_eq!(editor.text(), "SELECT one two");
    assert!(!editor.can_redo());

    // Typing after an undo makes the redo path unreachable, as everywhere.
    editor.undo();
    editor.insert('!');
    assert!(!editor.can_redo());
}

#[test]
fn editing_and_saving_a_recovered_prefix_preserve_its_missing_tail() {
    let mut editor = Editor::with_text("select 1");
    editor.restore_missing_recovery_tail(true);
    editor.replace_range(0..6, "SELECT");
    editor.move_buffer_end();
    editor.insert(';');
    editor.mark_saved();
    assert!(!editor.is_modified());
    assert!(editor.has_missing_recovery_tail());

    editor.set_text("SELECT 2;");
    assert!(!editor.has_missing_recovery_tail());
    editor.undo();
    assert_eq!(editor.text(), "SELECT 1;");
    assert!(editor.has_missing_recovery_tail());
    editor.redo();
    assert_eq!(editor.text(), "SELECT 2;");
    assert!(!editor.has_missing_recovery_tail());
}

#[test]
fn an_identical_complete_source_replaces_only_a_recovered_prefix() {
    let mut editor = Editor::with_text("SELECT 1;");
    editor.set_cursor(3);
    editor.set_text("SELECT 1;");
    assert_eq!(editor.cursor(), 3);
    assert!(!editor.can_undo());

    editor.restore_missing_recovery_tail(true);
    editor.set_text("SELECT 1;");
    assert!(!editor.has_missing_recovery_tail());
    editor.undo();
    assert_eq!(editor.text(), "SELECT 1;");
    assert_eq!(editor.cursor(), 3);
    assert!(editor.has_missing_recovery_tail());
    editor.redo();
    assert_eq!(editor.text(), "SELECT 1;");
    assert!(!editor.has_missing_recovery_tail());
}

#[test]
fn undo_covers_deletions_and_a_replaced_buffer() {
    let mut editor = Editor::with_text("SELECT 1;");
    editor.set_text("DROP TABLE orders;");
    assert_eq!(editor.text(), "DROP TABLE orders;");
    editor.undo();
    assert_eq!(
        editor.text(),
        "SELECT 1;",
        "text arriving from elsewhere is exactly what someone wants back"
    );

    editor.move_buffer_end();
    editor.delete_word_left();
    editor.backspace();
    assert_eq!(editor.text(), "SELECT ");
    editor.undo();
    editor.undo();
    assert_eq!(editor.text(), "SELECT 1;");
}

#[test]
fn undo_on_an_untouched_buffer_does_nothing_at_all() {
    let mut editor = Editor::with_text("SELECT 1");
    assert!(!editor.can_undo());
    editor.undo();
    editor.redo();
    assert_eq!(editor.text(), "SELECT 1");
    assert_eq!(editor.cursor(), 8);
}

#[test]
fn the_history_is_bounded_so_a_long_session_cannot_grow_without_end() {
    let mut editor = Editor::default();
    for index in 0..(HISTORY_LIMIT * 2) {
        // Whitespace ends each run, so every character is its own step.
        editor.insert(char::from_digit((index % 10) as u32, 10).unwrap_or('0'));
        editor.insert(' ');
    }
    assert!(editor.past.len() <= HISTORY_LIMIT);
    // The recent past still works, which is the part anyone reaches for.
    let before = editor.text().to_owned();
    editor.undo();
    assert_ne!(editor.text(), before);
}

#[test]
fn multibyte_text_is_never_split_by_any_movement() {
    let mut editor = typed("SELECT 'héllo 日本';");
    assert_eq!(editor.text(), "SELECT 'héllo 日本';");
    for _ in 0..40 {
        editor.move_left();
        assert!(editor.text().is_char_boundary(editor.cursor()));
    }
    for _ in 0..40 {
        editor.move_right();
        assert!(editor.text().is_char_boundary(editor.cursor()));
    }
    editor.move_buffer_start();
    editor.move_word_right();
    assert!(editor.text().is_char_boundary(editor.cursor()));
}

#[test]
fn a_page_moves_by_a_screenful_and_stops_at_the_end() {
    let mut editor = Editor::with_text("1\n2\n3\n4\n5\n6\n7\n8\n9\n10");
    editor.move_buffer_start();
    editor.move_page_down(4);
    assert_eq!(editor.position().0, 5);
    editor.move_page_up(4);
    assert_eq!(editor.position().0, 1);
    editor.move_page_down(100);
    assert_eq!(editor.position().0, 10, "it stops at the last line");
}

#[test]
fn loading_text_is_not_an_edit_but_typing_is() {
    let mut editor = Editor::with_text("SELECT 1");
    assert!(!editor.is_modified());
    editor.set_text("SELECT 2");
    assert!(!editor.is_modified(), "the buffer matches what it holds");
    editor.insert('!');
    assert!(editor.is_modified());
}

#[test]
fn moving_the_cursor_ends_the_undo_run() {
    // Typing in one place, going somewhere else, and typing there is two
    // changes. Before this was fixed they shared one undo step, so a single
    // undo took back work in a place the cursor was no longer near.
    let mut editor = typed("SELECT");
    editor.move_buffer_start();
    for ch in "x".chars() {
        editor.insert(ch);
    }

    editor.undo();
    assert_eq!(editor.text(), "SELECT", "only the second run comes back");

    editor.undo();
    assert_eq!(editor.text(), "", "and the first run is a step of its own");
}

#[test]
fn every_movement_ends_the_undo_run_not_just_the_arrow_keys() {
    // One test per key, because the run is ended in each method and an
    // added movement that forgets to do it would otherwise go unnoticed.
    type Movement = fn(&mut Editor);
    let movements: Vec<(&str, Movement)> = vec![
        ("left", |e| e.move_left()),
        ("right", |e| e.move_right()),
        ("up", |e| e.move_up()),
        ("down", |e| e.move_down()),
        ("line start", |e| e.move_line_start()),
        ("line end", |e| e.move_line_end()),
        ("buffer start", |e| e.move_buffer_start()),
        ("buffer end", |e| e.move_buffer_end()),
        ("word left", |e| e.move_word_left()),
        ("word right", |e| e.move_word_right()),
        ("page up", |e| e.move_page_up(4)),
        ("page down", |e| e.move_page_down(4)),
    ];

    // No trailing space or newline: a run that ends mid-word is the only one
    // the next insert would coalesce into, so this can actually fail. The
    // first version of this test typed a trailing newline, which starts a
    // fresh undo step by itself, and it passed with the fix taken out.
    let source = "SELECT one\nFROM two\nWHERE three\nAND four";

    for (name, movement) in movements {
        let mut editor = typed(source);
        movement(&mut editor);
        editor.insert('x');
        editor.undo();
        assert_eq!(
            editor.text(),
            source,
            "moving by {name} did not end the undo run, so one undo took back \
             the typing before the move as well"
        );
    }
}

#[test]
fn a_crlf_and_cr_paste_normalises_to_lf_and_inserts_at_the_caret() {
    let mut editor = Editor::with_text("SELECT ");
    assert!(editor.insert_paste("one\r\ntwo\rthree"));
    assert_eq!(editor.text(), "SELECT one\ntwo\nthree");
    assert_eq!(editor.cursor(), editor.text().len());
    assert!(editor.is_modified());
}

#[test]
fn a_drafted_statement_gets_lines_of_its_own() {
    // `|` is the cursor.
    for (before, after) in [
        ("|", "NEW;"),
        ("SELECT 1;|", "SELECT 1;\nNEW;"),
        ("SELECT| 1;", "SELECT 1;\nNEW;"),
        ("|SELECT 1;", "SELECT 1;\nNEW;"),
        ("SELECT 1 ; |", "SELECT 1 ; \nNEW;"),
        ("SELECT 1;\n|", "SELECT 1;\nNEW;"),
        (
            "SELECT 1;\n\n|\n\nSELECT 2;",
            "SELECT 1;\n\nNEW;\n\nSELECT 2;",
        ),
        ("SELECT 1;| SELECT 2;", "SELECT 1;\nNEW;\n SELECT 2;"),
        ("  | SELECT 1;", "  NEW;\n SELECT 1;"),
        // Inside a statement it waits for the end, also over blank lines.
        (
            "SELECT 1\n|\nFROM t; SELECT 2;",
            "SELECT 1\n\nFROM t;\nNEW;\n SELECT 2;",
        ),
        // Two statements without a `;` between them would be read as one.
        ("SELECT 1|", "SELECT 1;\nNEW;"),
        ("SELECT |1\n", "SELECT 1;\nNEW;\n"),
        ("SELECT 1\n\n|", "SELECT 1;\nNEW;\n\n"),
        ("SELECT 1 -- one|", "SELECT 1 -- one\n;\nNEW;"),
        // A comment stays whole, and where it is.
        ("SELECT 1|; -- one", "SELECT 1; -- one\nNEW;"),
        ("SELECT 1; -- o|ne\n", "SELECT 1; -- one\nNEW;\n"),
        ("-- no|te", "-- note\nNEW;"),
        ("SELECT ';'|;", "SELECT ';';\nNEW;"),
        ("\\dt|", "\\dt\nNEW;"),
        (
            "SELECT 1;|\r\nSELECT 2;\r\n",
            "SELECT 1;\r\nNEW;\r\nSELECT 2;\r\n",
        ),
    ] {
        let cursor = before.find('|').expect("a cursor");
        let text = before.replace('|', "");
        let mut editor = Editor::with_text(&text);
        editor.set_cursor(cursor);
        assert!(editor.insert_statement("NEW;"));
        assert_eq!(editor.text(), after, "from {before:?}");
        assert!(
            editor.text()[..editor.cursor()].ends_with("NEW;"),
            "{before:?}"
        );
        editor.undo();
        assert_eq!((editor.text(), editor.cursor()), (text.as_str(), cursor));
    }
    assert!(!Editor::with_text("SELECT 1").insert_statement(""));
}

#[test]
fn a_paste_is_one_undoable_edit_that_restores_the_prior_text_and_cursor() {
    let mut editor = Editor::with_text("SELECT 1;\nFROM t;");
    editor.set_cursor("SELECT 1;".len());
    let before_text = editor.text().to_owned();
    let before_cursor = editor.cursor();
    let before_revision = editor.revision();

    assert!(editor.insert_paste(" WHERE x\r\n"));

    assert_eq!(editor.revision(), before_revision + 1);
    assert!(editor.can_undo());
    editor.undo();
    assert_eq!(editor.text(), before_text);
    assert_eq!(editor.cursor(), before_cursor);
    assert!(!editor.can_undo());
}

#[test]
fn a_paste_at_the_limit_is_accepted_and_one_byte_more_is_refused() {
    let accepted = "a".repeat(PASTE_LIMIT_BYTES);
    let mut editor = Editor::with_text("SELECT ");
    let revision = editor.revision();
    assert!(editor.insert_paste(&accepted));
    assert_eq!(editor.text().len(), "SELECT ".len() + PASTE_LIMIT_BYTES);
    assert_eq!(editor.revision(), revision + 1);
    assert!(editor.is_modified());

    let refused_text = "b".repeat(PASTE_LIMIT_BYTES + 1);
    let mut refused = Editor::with_text("SELECT ");
    let before_text = refused.text().to_owned();
    let before_revision = refused.revision();
    let before_cursor = refused.cursor();
    assert!(!refused.insert_paste(&refused_text));
    assert_eq!(refused.text(), before_text);
    assert_eq!(refused.revision(), before_revision);
    assert_eq!(refused.cursor(), before_cursor);
    assert!(!refused.can_undo());
    assert!(!refused.is_modified());
}

#[test]
fn an_empty_paste_changes_nothing() {
    let mut editor = Editor::with_text("SELECT 1");
    let before_text = editor.text().to_owned();
    let before_revision = editor.revision();
    let before_cursor = editor.cursor();

    assert!(!editor.insert_paste(""));

    assert_eq!(editor.text(), before_text);
    assert_eq!(editor.revision(), before_revision);
    assert_eq!(editor.cursor(), before_cursor);
    assert!(!editor.can_undo());
    assert!(!editor.is_modified());
}

#[test]
fn find_matches_handles_empty_ascii_unicode_and_case_sensitivity() {
    let editor = Editor::with_text("SELECT café, CAFÉ, İstanbul, aaa FROM orders;");
    assert_eq!(editor.find_matches("", false), (Vec::new(), false));
    assert_eq!(editor.find_matches("", true), (Vec::new(), false));

    let (sensitive, capped) = editor.find_matches("café", true);
    assert!(!capped);
    assert_eq!(sensitive.len(), 1);
    assert_eq!(&editor.text()[sensitive[0].clone()], "café");

    let (insensitive, capped) = editor.find_matches("CAFÉ", false);
    assert!(!capped);
    assert_eq!(insensitive.len(), 2);
    assert_eq!(&editor.text()[insensitive[0].clone()], "café");
    assert_eq!(&editor.text()[insensitive[1].clone()], "CAFÉ");

    // Non-overlapping literal match on "aaa" -> 1 match of "aa".
    let (non_overlap, _) = editor.find_matches("aa", true);
    assert_eq!(non_overlap.len(), 1);
    assert_eq!(&editor.text()[non_overlap[0].clone()], "aa");

    // Multi-byte UTF-8 case folding where lowercase expands byte count ('İ' -> "i\u{307}").
    let (folded, _) = editor.find_matches("i\u{307}stanbul", false);
    assert_eq!(folded.len(), 1);
    assert_eq!(&editor.text()[folded[0].clone()], "İstanbul");
    // Partial prefix of folded character must never match or slice mid-codepoint.
    let (partial, _) = editor.find_matches("i", false);
    assert!(partial.is_empty());
}

#[test]
fn find_matches_caps_at_max_find_matches() {
    let source = "x".repeat(MAX_FIND_MATCHES + 5);
    let editor = Editor::with_text(source);
    let (matches, capped) = editor.find_matches("x", true);
    assert_eq!(matches.len(), MAX_FIND_MATCHES);
    assert!(capped);

    let exact = Editor::with_text("x".repeat(MAX_FIND_MATCHES));
    let (exact_matches, exact_capped) = exact.find_matches("x", true);
    assert_eq!(exact_matches.len(), MAX_FIND_MATCHES);
    assert!(!exact_capped);
}

#[test]
fn replace_match_validates_boundaries_and_records_one_undo_step() {
    let mut editor = Editor::with_text("SELECT café, café;");
    // Invalid byte boundary inside 'é'
    let bad_idx = "SELECT caf".len() + 1;
    assert!(!editor.replace_match(bad_idx..bad_idx + 1, "x"));
    assert!(!editor.can_undo());

    let (matches, _) = editor.find_matches("café", true);
    assert_eq!(matches.len(), 2);
    assert!(editor.replace_match(matches[0].clone(), "thé"));
    assert_eq!(editor.text(), "SELECT thé, café;");
    assert!(editor.text().is_char_boundary(editor.cursor()));
    assert!(editor.can_undo());

    editor.undo();
    assert_eq!(editor.text(), "SELECT café, café;");
    assert!(!editor.can_undo());
}

#[test]
fn replace_all_is_one_atomic_undo_step_and_keeps_valid_char_boundary() {
    let source = "SELECT café, CAFÉ FROM café_orders;";
    let mut editor = Editor::with_text(source);
    let caret_inside = source.find("CAFÉ").expect("CAFÉ") + "CAF".len();
    editor.set_cursor(caret_inside);

    let replaced = editor.replace_all("café", "tea", false);
    assert_eq!(replaced, 3);
    assert_eq!(editor.text(), "SELECT tea, tea FROM tea_orders;");
    assert!(editor.text().is_char_boundary(editor.cursor()));
    assert!(editor.cursor() <= editor.text().len());

    editor.undo();
    assert_eq!(editor.text(), source);
    assert_eq!(editor.cursor(), caret_inside);
    assert!(!editor.can_undo());
}

#[test]
fn toggle_line_comment_preserves_indentation_utf8_cursor_and_undo_boundary() {
    let mut editor = Editor::with_text("  SELECT café");
    editor.set_cursor("  SE".len());
    let rev0 = editor.revision();

    assert!(editor.toggle_line_comment());
    assert_eq!(editor.text(), "  -- SELECT café");
    assert_eq!(editor.cursor(), "  -- SE".len());
    assert_eq!(editor.revision(), rev0 + 1);
    assert!(editor.is_modified());
    assert!(editor.text().is_char_boundary(editor.cursor()));

    // Toggling again removes "-- ".
    assert!(editor.toggle_line_comment());
    assert_eq!(editor.text(), "  SELECT café");
    assert_eq!(editor.cursor(), "  SE".len());
    assert_eq!(editor.revision(), rev0 + 2);

    // Also uncomments tight "--" comments without trailing space.
    let mut tight = Editor::with_text("  --SELECT 1");
    tight.set_cursor("  --SEL".len());
    assert!(tight.toggle_line_comment());
    assert_eq!(tight.text(), "  SELECT 1");
    assert_eq!(tight.cursor(), "  SEL".len());

    // Empty and whitespace-only lines toggle cleanly.
    let mut empty = Editor::default();
    assert!(empty.toggle_line_comment());
    assert_eq!(empty.text(), "-- ");
    assert_eq!(empty.cursor(), 3);
    assert!(empty.toggle_line_comment());
    assert_eq!(empty.text(), "");
    assert_eq!(empty.cursor(), 0);

    // Ends any prior coalesced typing run and records one undo step.
    let mut run = typed("SELECT");
    assert!(run.toggle_line_comment());
    assert_eq!(run.text(), "-- SELECT");
    run.insert('x');
    run.undo();
    assert_eq!(
        run.text(),
        "-- SELECT",
        "typing after toggle is its own step"
    );
    run.undo();
    assert_eq!(run.text(), "SELECT", "toggle itself is one undo step");
    run.redo();
    assert_eq!(run.text(), "-- SELECT");
}

#[test]
fn duplicate_line_duplicates_below_with_matching_column_as_one_undo_step() {
    let mut editor = typed("SELECT café\nWHERE id = 1");
    editor.set_position(1, 10); // right after 'f' in "café"
    let rev = editor.revision();

    assert!(editor.duplicate_line());
    assert_eq!(editor.text(), "SELECT café\nSELECT café\nWHERE id = 1");
    assert_eq!(editor.position(), (2, 10));
    assert_eq!(editor.revision(), rev + 1);
    assert!(editor.text().is_char_boundary(editor.cursor()));

    // Single undo takes back only the duplication, restoring line 1 caret.
    editor.undo();
    assert_eq!(editor.text(), "SELECT café\nWHERE id = 1");
    assert_eq!(editor.position(), (1, 10));

    // Empty buffer duplicates to a second empty line.
    let mut empty = Editor::default();
    assert!(empty.duplicate_line());
    assert_eq!(empty.text(), "\n");
    assert_eq!(empty.position(), (2, 1));
}

#[test]
fn move_line_up_and_down_swap_lines_preserve_column_and_noop_at_bounds() {
    let mut editor = Editor::with_text("one\ntwo café\nthree");
    editor.set_position(2, 7); // on 'f' in "café"
    let rev0 = editor.revision();

    assert!(editor.move_line_up());
    assert_eq!(editor.text(), "two café\none\nthree");
    assert_eq!(editor.position(), (1, 7));
    assert_eq!(editor.revision(), rev0 + 1);
    assert!(editor.text().is_char_boundary(editor.cursor()));

    // Already on first line: clean no-op without touching revision or undo stack.
    let first_rev = editor.revision();
    let first_cursor = editor.cursor();
    assert!(!editor.move_line_up());
    assert_eq!(editor.revision(), first_rev);
    assert_eq!(editor.cursor(), first_cursor);

    // Move back down twice to reach the last line.
    assert!(editor.move_line_down());
    assert_eq!(editor.text(), "one\ntwo café\nthree");
    assert_eq!(editor.position(), (2, 7));
    assert!(editor.move_line_down());
    assert_eq!(editor.text(), "one\nthree\ntwo café");
    assert_eq!(editor.position(), (3, 7));

    // Already on last line: clean no-op.
    let last_rev = editor.revision();
    let last_cursor = editor.cursor();
    assert!(!editor.move_line_down());
    assert_eq!(editor.revision(), last_rev);
    assert_eq!(editor.cursor(), last_cursor);

    // Each move is one undoable edit.
    editor.undo();
    assert_eq!(editor.text(), "one\ntwo café\nthree");
    assert_eq!(editor.position(), (2, 7));
    editor.undo();
    assert_eq!(editor.text(), "two café\none\nthree");
    editor.undo();
    assert_eq!(editor.text(), "one\ntwo café\nthree");
    assert!(!editor.can_undo());
}

#[test]
fn move_line_up_and_down_keep_crlf_and_unterminated_end() {
    let source = "left\r\nright";
    let original_caret = "left\r\nrig".len();
    let swapped = "right\r\nleft";
    let swapped_caret = "rig".len();
    let mut editor = Editor::with_text(source);
    editor.set_cursor(original_caret);
    let revision = editor.revision();

    assert!(editor.move_line_up());
    assert_eq!((editor.text(), editor.cursor()), (swapped, swapped_caret));
    assert_eq!(editor.revision(), revision + 1);
    assert!(editor.is_modified());

    editor.undo();
    assert_eq!((editor.text(), editor.cursor()), (source, original_caret));
    assert!(!editor.can_undo());
    editor.redo();
    assert_eq!((editor.text(), editor.cursor()), (swapped, swapped_caret));

    assert!(editor.move_line_down());
    assert_eq!((editor.text(), editor.cursor()), (source, original_caret));
    editor.undo();
    assert_eq!((editor.text(), editor.cursor()), (swapped, swapped_caret));
    editor.redo();
    assert_eq!((editor.text(), editor.cursor()), (source, original_caret));
}

#[test]
fn move_line_keeps_mixed_separator_slots_and_the_utf8_caret() {
    let mut editor = Editor::with_text("top\r\ncafé\r noir\nshort\r\nend");
    editor.set_cursor("top\r\ncafé".len());

    assert!(editor.move_line_down());
    assert_eq!(editor.text(), "top\r\nshort\ncafé\r noir\r\nend");
    assert_eq!(editor.cursor(), "top\r\nshort\ncafé".len());
    assert_eq!(editor.position(), (3, 5));
}

#[test]
fn move_line_can_swap_with_the_empty_line_after_final_crlf() {
    let mut editor = Editor::with_text("left\r\n");
    let initial = editor.clone();
    assert_eq!(editor.position(), (2, 1));
    assert!(!editor.move_line_down());
    assert_eq!(editor, initial);

    editor.set_position(1, 3);
    assert!(editor.move_line_down());
    assert_eq!(editor.text(), "\r\nleft");
    assert_eq!(editor.cursor(), "\r\nle".len());
    editor.undo();
    assert_eq!(editor.text(), "left\r\n");
    assert_eq!(editor.position(), (1, 3));

    editor.move_buffer_end();
    assert!(editor.move_line_up());
    assert_eq!(editor.text(), "\r\nleft");
    assert_eq!(editor.cursor(), 0);
}

#[test]
fn moving_lines_preserves_literal_cr_and_refuses_a_conflicting_lf_slot() {
    for source in ["upper\nlower\r", "upper\r\r\nlower\n"] {
        for (line, move_line) in [
            (1, Editor::move_line_down as fn(&mut Editor) -> bool),
            (2, Editor::move_line_up),
        ] {
            let mut editor = Editor::with_text(source);
            editor.set_position(line, 2);
            let before = editor.clone();
            assert!(!move_line(&mut editor));
            assert_eq!(editor, before);
        }
    }

    let source = "upper\r\r\nlower\r\n";
    let mut editor = Editor::with_text(source);
    editor.set_position(2, 2);
    assert!(editor.move_line_up());
    assert_eq!(editor.text(), "lower\r\nupper\r\r\n");
    assert_eq!(editor.line_text(2), "upper\r");
    assert!(editor.move_line_down());
    assert_eq!(editor.text(), source);
}

#[test]
fn crlf_is_one_caret_boundary_even_when_restoring_an_old_offset() {
    let source = "café\r\nx\r\nwide 😊";
    let mut editor = Editor::with_text(source);
    let first_end = "café".len();
    let second_start = "café\r\n".len();
    let revision = editor.revision();

    editor.set_cursor(first_end + 1);
    assert_eq!((editor.cursor(), editor.position()), (first_end, (1, 5)));
    assert_eq!(editor.caret_line(), ("café", first_end));
    editor.move_right();
    assert_eq!((editor.cursor(), editor.position()), (second_start, (2, 1)));
    editor.move_left();
    assert_eq!(editor.cursor(), first_end);
    editor.move_line_start();
    editor.move_line_end();
    assert_eq!(editor.cursor(), first_end);
    editor.set_position(1, 100);
    assert_eq!(editor.cursor(), first_end);
    assert_eq!(editor.text(), source);
    assert_eq!(editor.revision(), revision);
    assert!(!editor.can_undo());
}

#[test]
fn crlf_vertical_movement_and_jumps_stop_at_visible_line_ends() {
    let mut editor = Editor::with_text("abcdef\r\nx\r\nabcdef\n  \r\n");
    editor.set_position(1, 6);

    editor.move_down();
    assert_eq!(editor.position(), (2, 2));
    assert_eq!(editor.caret_line(), ("x", 1));
    editor.move_down();
    assert_eq!(editor.position(), (3, 6));
    editor.move_up();
    editor.move_up();
    assert_eq!(editor.position(), (1, 6));

    assert!(editor.jump_to_line(4));
    assert_eq!(editor.position(), (4, 3));
    assert_eq!(editor.caret_line(), ("  ", 2));
    editor.move_down();
    assert_eq!(editor.position(), (5, 1));
    assert_eq!(editor.caret_line(), ("", 0));
    assert_eq!(editor.line_text(0), "");
    assert_eq!(editor.line_text(2), "x");
    assert_eq!(editor.line_text(5), "");
    assert_eq!(editor.line_text(6), "");
}

#[test]
fn deleting_across_crlf_joins_lines_and_undo_restores_both_bytes() {
    let source = "café\r\n + 1";
    let first_end = "café".len();
    for (cursor, delete) in [
        (first_end, Editor::delete_forward as fn(&mut Editor)),
        (first_end + 2, Editor::backspace),
    ] {
        let mut editor = Editor::with_text(source);
        editor.set_cursor(cursor);
        delete(&mut editor);
        assert_eq!((editor.text(), editor.cursor()), ("café + 1", first_end));
        editor.undo();
        assert_eq!((editor.text(), editor.cursor()), (source, cursor));
        editor.redo();
        assert_eq!((editor.text(), editor.cursor()), ("café + 1", first_end));
    }
}

#[test]
fn an_exact_edit_that_forms_crlf_leaves_the_caret_before_it() {
    let mut editor = Editor::with_text("x\r!\ny");
    editor.set_cursor(2);
    editor.delete_forward();
    assert_eq!((editor.text(), editor.cursor()), ("x\r\ny", 1));
    editor.undo();
    assert_eq!((editor.text(), editor.cursor()), ("x\r!\ny", 2));

    let mut editor = Editor::with_text("x\ny");
    editor.set_cursor(1);
    editor.replace_range(1..1, "\r");
    assert_eq!((editor.text(), editor.cursor()), ("x\r\ny", 1));
    editor.undo();
    assert_eq!((editor.text(), editor.cursor()), ("x\ny", 1));
}

#[test]
fn enter_and_duplicate_reuse_the_line_ending_in_a_mixed_draft() {
    let source = "header\n  café\r\nlast";
    let mut editor = Editor::with_text(source);
    editor.set_position(2, 7);
    editor.insert_newline();
    assert_eq!(editor.text(), "header\n  café\r\n  \r\nlast");
    assert_eq!(editor.position(), (3, 3));
    editor.undo();
    assert_eq!(editor.text(), source);
    assert_eq!(editor.position(), (2, 7));

    editor.set_position(3, 2);
    assert!(editor.duplicate_line());
    assert_eq!(editor.text(), "header\n  café\r\nlast\r\nlast");
    assert_eq!(editor.position(), (4, 2));
    editor.undo();
    assert_eq!(editor.text(), source);
    assert_eq!(editor.position(), (3, 2));

    editor.move_buffer_end();
    editor.insert_newline();
    assert_eq!(editor.text(), "header\n  café\r\nlast\r\n");
    assert_eq!(editor.position(), (4, 1));
}

#[test]
fn newly_inserted_line_breaks_keep_a_literal_cr_in_the_line_body() {
    let mut editor = Editor::with_text("café\r");
    assert!(editor.duplicate_line());
    assert_eq!(editor.text(), "café\r\r\ncafé\r");
    assert_eq!(editor.line_text(1), "café\r");
    assert_eq!(editor.caret_line(), ("café\r", "café\r".len()));
    editor.undo();

    editor.insert_newline();
    assert_eq!(editor.text(), "café\r\r\n");
    assert_eq!(editor.line_text(1), "café\r");
    assert_eq!(editor.position(), (2, 1));
}

#[test]
fn commenting_an_indented_empty_crlf_line_keeps_the_separator_intact() {
    let source = "SELECT 1;\r\n  \r\nSELECT 2;\n";
    let commented = "SELECT 1;\r\n  -- \r\nSELECT 2;\n";
    let mut editor = Editor::with_text(source);
    editor.set_position(2, 3);
    assert!(editor.toggle_line_comment());
    assert_eq!(editor.text(), commented);
    assert_eq!(editor.position(), (2, 6));
    assert!(editor.toggle_line_comment());
    assert_eq!(editor.text(), source);
    assert_eq!(editor.position(), (2, 3));
    editor.undo();
    assert_eq!(editor.text(), commented);
    assert_eq!(editor.position(), (2, 6));
    editor.undo();
    assert_eq!(editor.text(), source);
    assert_eq!(editor.position(), (2, 3));
}

#[test]
fn jump_to_line_clamps_targets_first_non_ws_and_leaves_history_untouched() {
    let mut editor = Editor::with_text("SELECT 1\n   FROM café\n    \nWHERE id = 2");
    editor.move_buffer_start();
    editor.move_right();
    let rev = editor.revision();

    // Line 0 is a clean no-op.
    assert!(!editor.jump_to_line(0));
    assert_eq!(editor.cursor(), 1);
    assert_eq!(editor.revision(), rev);
    assert!(!editor.is_modified());
    assert!(!editor.can_undo());

    // Line 2 lands on 'F' after leading spaces.
    assert!(editor.jump_to_line(2));
    assert_eq!(editor.position(), (2, 4));
    assert_eq!(editor.revision(), rev);
    assert!(!editor.is_modified());
    assert!(!editor.can_undo());

    // Whitespace-only line 3 lands on line end.
    assert!(editor.jump_to_line(3));
    assert_eq!(editor.position(), (3, 5));

    // Out-of-bounds line clamps to the last line.
    assert!(editor.jump_to_line(999));
    assert_eq!(editor.position(), (4, 1));

    // Jumping clears goal_column and ends any active undo run.
    let mut run = typed("abc\ndef");
    run.move_up(); // sets goal_column = Some(3)
    assert!(run.jump_to_line(1));
    assert_eq!(run.position(), (1, 1));
    run.move_down();
    assert_eq!(
        run.position(),
        (2, 1),
        "goal_column was cleared by jump_to_line"
    );
    run.insert('x');
    run.undo();
    assert_eq!(run.text(), "abc\ndef", "jump ended prior undo run");
}

#[test]
fn delete_line_handles_lf_crlf_multibyte_undo_and_empty_buffer() {
    let mut empty = Editor::default();
    let rev = empty.revision();
    assert!(!empty.delete_line());
    assert_eq!(empty.revision(), rev);
    assert!(!empty.is_modified());
    assert!(!empty.can_undo());

    // Middle line deletion preserves CRLF separators and clamps UTF-8 column.
    let mut crlf = Editor::with_text("first\r\ncafé!!\r\nend");
    crlf.set_position(2, 6); // end of "café!!"
    assert!(crlf.delete_line());
    assert_eq!(crlf.text(), "first\r\nend");
    assert_eq!(crlf.position(), (2, 4));
    crlf.undo();
    assert_eq!(crlf.text(), "first\r\ncafé!!\r\nend");
    assert_eq!(crlf.position(), (2, 6));

    // Deleting the last line strips the preceding line break cleanly.
    let mut last = Editor::with_text("one\r\ntwo");
    last.set_position(2, 2);
    assert!(last.delete_line());
    assert_eq!(last.text(), "one");
    assert_eq!(last.position(), (1, 2));

    // Deleting the sole line leaves an empty buffer with cursor 0.
    let mut sole = Editor::with_text("SELECT 1;");
    assert!(sole.delete_line());
    assert_eq!(sole.text(), "");
    assert_eq!(sole.cursor(), 0);
}

#[test]
fn undo_byte_budget_caps_history_and_always_keeps_most_recent_snapshot() {
    // 1 MiB base buffer; 35 distinct undo steps would exceed the 32 MiB cap.
    let chunk = "SELECT 1;\n".repeat(1024 * 1024 / 10);
    let mut editor = Editor::with_text(chunk);
    for step in 0..35u8 {
        editor.insert(char::from(b'a' + (step % 26)));
        editor.insert(' ');
    }
    let expected_bytes: usize = editor.past.iter().map(|snap| snap.text.len()).sum();
    assert_eq!(editor.past_bytes, expected_bytes);
    assert!(
        editor.past_bytes <= HISTORY_MAX_BYTES,
        "undo byte budget exceeded: {} > {HISTORY_MAX_BYTES}",
        editor.past_bytes
    );
    assert!(
        editor.past.len() < 35,
        "oldest snapshots should have been evicted to stay within budget"
    );
    assert!(editor.can_undo());

    // Undo and redo stay consistent and keep byte accounting exact.
    let latest = editor.text().to_owned();
    editor.undo();
    assert_ne!(editor.text(), latest);
    assert_eq!(
        editor.past_bytes,
        editor
            .past
            .iter()
            .map(|snap| snap.text.len())
            .sum::<usize>()
    );
    editor.redo();
    assert_eq!(editor.text(), latest);

    // Even when a single snapshot exceeds HISTORY_MAX_BYTES, the most recent
    // snapshot is retained so undo still works on oversized buffers.
    let oversized = Snapshot {
        text: Arc::from("x".repeat(HISTORY_MAX_BYTES + 1)),
        cursor: 0,
        missing_recovery_tail: false,
        replaced_draft: false,
    };
    let mut stack = VecDeque::new();
    let mut bytes = 0;
    push_history(&mut stack, &mut bytes, oversized.clone());
    assert_eq!(stack.len(), 1);
    assert_eq!(bytes, HISTORY_MAX_BYTES + 1);

    let newer = Snapshot {
        text: Arc::from("y".repeat(HISTORY_MAX_BYTES + 2)),
        cursor: 1,
        missing_recovery_tail: false,
        replaced_draft: false,
    };
    push_history(&mut stack, &mut bytes, newer);
    assert_eq!(stack.len(), 1);
    assert_eq!(bytes, HISTORY_MAX_BYTES + 2);
    assert_eq!(stack[0].cursor, 1);
}

#[test]
fn arc_snapshots_share_storage_across_editor_clones_without_aliasing_edits() {
    let mut editor = Editor::with_text("SELECT 1 FROM orders;");
    editor.insert(' ');
    editor.insert('a');
    editor.insert(' ');
    editor.insert('b');
    assert!(editor.past.len() >= 2);

    let mut cloned = editor.clone();
    assert_eq!(editor.past.len(), cloned.past.len());
    for (orig, copy) in editor.past.iter().zip(cloned.past.iter()) {
        assert!(
            Arc::ptr_eq(&orig.text, &copy.text),
            "Editor::clone must share snapshot Arc<str> buffers instead of deep copying"
        );
    }

    // Mutating and undoing in the clone never alters the original editor.
    let original_text = editor.text().to_owned();
    cloned.undo();
    cloned.insert('Z');
    assert_eq!(editor.text(), original_text);
    assert_ne!(cloned.text(), original_text);

    editor.undo();
    assert_eq!(editor.text(), "SELECT 1 FROM orders; a ");
    editor.redo();
    assert_eq!(editor.text(), original_text);
}

#[test]
fn line_starts_stays_exact_across_ascii_crlf_multibyte_utf8_and_all_edits() {
    fn assert_line_index_invariants(editor: &Editor, context: &str) {
        let text = editor.text();
        let expected_starts = compute_line_starts(text);
        assert_eq!(
            editor.line_starts, expected_starts,
            "line_starts: {context}"
        );
        assert_eq!(
            editor.line_count(),
            text.matches('\n').count() + 1,
            "line_count: {context}"
        );

        let before = &text[..editor.cursor()];
        let expected_line = before.matches('\n').count() + 1;
        let expected_col = before
            .rsplit_once('\n')
            .map_or(before, |(_, last)| last)
            .chars()
            .count()
            + 1;
        assert_eq!(
            editor.position(),
            (expected_line, expected_col),
            "position: {context}"
        );

        for one_based in 0..=(editor.line_count() + 2) {
            let expected_start = if one_based <= 1 {
                0
            } else {
                text.match_indices('\n')
                    .nth(one_based - 2)
                    .map_or(text.len(), |(idx, _)| idx + 1)
            };
            assert_eq!(
                editor.start_of_line(one_based),
                expected_start,
                "start_of_line({one_based}): {context}"
            );
        }
    }

    let mut editor = Editor::default();
    assert_line_index_invariants(&editor, "default");

    editor = Editor::with_text("SELECT 'café'\r\nFROM 日本語\nWHERE emoji = '🚀'\r\n");
    assert_line_index_invariants(&editor, "with_text mixed CRLF/LF/UTF-8");

    editor.set_position(2, 6);
    assert_line_index_invariants(&editor, "set_position");

    editor.insert('é');
    assert_line_index_invariants(&editor, "insert multibyte in middle");

    editor.insert('\n');
    assert_line_index_invariants(&editor, "insert raw newline in middle");

    editor.insert_newline();
    assert_line_index_invariants(&editor, "insert_newline");

    editor.backspace();
    assert_line_index_invariants(&editor, "backspace");

    editor.delete_forward();
    assert_line_index_invariants(&editor, "delete_forward");

    editor.delete_word_left();
    assert_line_index_invariants(&editor, "delete_word_left");

    assert!(editor.insert_paste("line1\r\nline2\rline3"));
    assert_line_index_invariants(&editor, "insert_paste");

    assert!(editor.toggle_line_comment());
    assert_line_index_invariants(&editor, "toggle_line_comment add");
    assert!(editor.toggle_line_comment());
    assert_line_index_invariants(&editor, "toggle_line_comment remove");

    assert!(editor.duplicate_line());
    assert_line_index_invariants(&editor, "duplicate_line");

    assert!(editor.move_line_up());
    assert_line_index_invariants(&editor, "move_line_up");

    assert!(editor.move_line_down());
    assert_line_index_invariants(&editor, "move_line_down");

    let (matches, _) = editor.find_matches("line", true);
    assert!(!matches.is_empty());
    assert!(editor.replace_match(matches[0].clone(), "row\nitem"));
    assert_line_index_invariants(&editor, "replace_match with newline");

    let replaced = editor.replace_all("line", "x\ny", true);
    assert!(replaced > 0);
    assert_line_index_invariants(&editor, "replace_all with newlines");

    assert!(editor.delete_line());
    assert_line_index_invariants(&editor, "delete_line middle");

    editor.move_buffer_end();
    assert!(editor.delete_line());
    assert_line_index_invariants(&editor, "delete_line last");

    editor.undo();
    assert_line_index_invariants(&editor, "undo");
    editor.redo();
    assert_line_index_invariants(&editor, "redo");

    editor.set_text("solo\rline");
    assert_line_index_invariants(&editor, "set_text with lone CR");

    editor.replace_range(0..4, "a\nb\nc");
    assert_line_index_invariants(&editor, "replace_range adding lines");

    editor.replace_range(1..4, "");
    assert_line_index_invariants(&editor, "replace_range removing lines");
}

#[test]
fn qa_line_starts_and_history_bytes_survive_deterministic_mutation_fuzz() {
    fn assert_invariants(editor: &Editor, step: usize, op: &str) {
        let text = editor.text();
        assert_eq!(
            editor.line_starts,
            compute_line_starts(text),
            "step {step} ({op}): line_starts mismatch"
        );
        assert_eq!(editor.line_starts.first(), Some(&0), "step {step} ({op})");
        assert!(
            editor.line_starts.windows(2).all(|w| w[0] < w[1]),
            "step {step} ({op}): line_starts must be strictly increasing"
        );
        assert_eq!(
            editor.line_count(),
            text.matches('\n').count() + 1,
            "step {step} ({op}): line_count mismatch"
        );
        let before = &text[..editor.cursor()];
        let expected_line = before.matches('\n').count() + 1;
        let expected_col = before
            .rsplit_once('\n')
            .map_or(before, |(_, last)| last)
            .chars()
            .count()
            + 1;
        assert_eq!(
            editor.position(),
            (expected_line, expected_col),
            "step {step} ({op}): position mismatch"
        );
        assert_eq!(
            editor.line_start(),
            before.rfind('\n').map_or(0, |idx| idx + 1),
            "step {step} ({op}): line_start mismatch"
        );
        assert_eq!(
            editor.line_feed_after(editor.cursor()),
            text[editor.cursor()..]
                .find('\n')
                .map_or(text.len(), |idx| editor.cursor() + idx),
            "step {step} ({op}): line_feed_after mismatch"
        );
        assert_eq!(
            editor.past_bytes,
            editor.past.iter().map(|s| s.text.len()).sum::<usize>(),
            "step {step} ({op}): past_bytes drift"
        );
        if editor.past.len() > 1 {
            assert!(editor.past_bytes <= HISTORY_MAX_BYTES, "step {step} ({op})");
        }
        assert!(editor.past.len() <= HISTORY_LIMIT, "step {step} ({op})");
        assert!(editor.future.len() <= HISTORY_LIMIT, "step {step} ({op})");
    }

    let mut editor = Editor::with_text("α\r\nbeta\ngamma\r\nδ\rε\n");
    let mut seed: u64 = 0x5EED_CAFE_1234_5678;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };

    for step in 0..300 {
        let choice = next() % 18;
        let op = match choice {
            0 => {
                let ch = ['a', '\n', 'é', '🚀', '\r', ' '][next() % 6];
                editor.insert(ch);
                "insert"
            }
            1 => {
                editor.insert_newline();
                "insert_newline"
            }
            2 => {
                editor.backspace();
                "backspace"
            }
            3 => {
                editor.delete_forward();
                "delete_forward"
            }
            4 => {
                editor.delete_word_left();
                "delete_word_left"
            }
            5 => {
                let paste = ["x\r\ny", "z\rw", "\r", "\n\n", "λ\nµ"][next() % 5];
                let _ = editor.insert_paste(paste);
                "insert_paste"
            }
            6 => {
                let _ = editor.toggle_line_comment();
                "toggle_line_comment"
            }
            7 => {
                let _ = editor.duplicate_line();
                "duplicate_line"
            }
            8 => {
                let _ = editor.move_line_up();
                "move_line_up"
            }
            9 => {
                let _ = editor.move_line_down();
                "move_line_down"
            }
            10 => {
                let _ = editor.delete_line();
                "delete_line"
            }
            11 => {
                let _ = editor.replace_all("a", "b\nc", false);
                "replace_all_expand"
            }
            12 => {
                let _ = editor.replace_all("b\nc", "a", true);
                "replace_all_collapse"
            }
            13 => {
                editor.undo();
                "undo"
            }
            14 => {
                editor.redo();
                "redo"
            }
            15 => {
                let offset = next() % (editor.text().len() + 1);
                editor.set_cursor(offset);
                "set_cursor"
            }
            16 => {
                let line = next() % (editor.line_count() + 2);
                let _ = editor.jump_to_line(line);
                "jump_to_line"
            }
            _ => {
                let len = editor.text().len();
                let start = editor.clamp_to_boundary(next() % (len + 1));
                let end = editor.clamp_to_boundary(next() % (len + 1));
                let (lo, hi) = if start <= end {
                    (start, end)
                } else {
                    (end, start)
                };
                if editor.text().is_char_boundary(lo) && editor.text().is_char_boundary(hi) {
                    editor.replace_range(lo..hi, ["", "\n", "q\r\nr", "Ω"][next() % 4]);
                }
                "replace_range"
            }
        };
        assert_invariants(&editor, step, op);
    }
}

#[test]
fn qa_history_byte_budget_exact_boundary_and_branch_clear_keeps_bytes_exact() {
    let mut stack = VecDeque::new();
    let mut bytes = 0usize;
    let half = HISTORY_MAX_BYTES / 2;
    let snap = |ch: &str, len: usize| Snapshot {
        text: Arc::from(ch.repeat(len)),
        cursor: 0,
        missing_recovery_tail: false,
        replaced_draft: false,
    };

    // Exactly HISTORY_MAX_BYTES retains both snapshots without eviction.
    push_history(&mut stack, &mut bytes, snap("a", half));
    push_history(&mut stack, &mut bytes, snap("b", HISTORY_MAX_BYTES - half));
    assert_eq!(stack.len(), 2);
    assert_eq!(bytes, HISTORY_MAX_BYTES);

    // Adding 1 byte evicts the oldest snapshot while keeping the newest.
    push_history(&mut stack, &mut bytes, snap("c", 1));
    assert_eq!(stack.len(), 2);
    assert_eq!(bytes, (HISTORY_MAX_BYTES - half) + 1);
    assert!(stack[0].text.starts_with('b'));
    assert_eq!(stack[1].text.as_ref(), "c");

    // A change after an undo ends the way forward.
    let mut editor = Editor::with_text("SELECT 1;");
    editor.insert(' ');
    editor.insert('a');
    editor.insert(' ');
    editor.insert('b');
    editor.undo();
    assert_eq!(editor.future.len(), 1);
    editor.insert('c');
    assert_eq!(editor.future.len(), 0);
}

#[test]
fn qa_move_line_refusal_and_replace_all_noop_preserve_line_starts() {
    let mut editor = Editor::with_text("a\rb\nc");
    editor.set_position(2, 1);
    assert_eq!(editor.line_starts, vec![0, 4]);
    // Moving line 2 ("b\r") above line 1 ("a") across a lone LF would join CR to LF; must refuse cleanly.
    let mut cr_editor = Editor::with_text("a\nb\r");
    let before_starts = cr_editor.line_starts.clone();
    cr_editor.set_position(2, 1);
    assert!(!cr_editor.move_line_up());
    assert_eq!(cr_editor.line_starts, before_starts);

    // No-op replace_all leaves line_starts and history untouched.
    let rev = editor.revision();
    assert_eq!(editor.replace_all("nonexistent", "x\ny", true), 0);
    assert_eq!(editor.revision(), rev);
    assert_eq!(editor.line_starts, compute_line_starts(editor.text()));
}

/// Undo and redo never drop a step, so what they may hold together is what undo alone
/// held at its limit, with the text on screen in place of the oldest one.
#[test]
fn qa_moving_steps_between_the_stacks_never_grows_the_history() {
    let held = |stack: &VecDeque<Snapshot>| stack.iter().map(|s| s.text.len()).sum::<usize>();
    let mut editor = Editor::default();
    for index in 0..12 {
        let line = format!("SELECT {index};\n");
        assert!(editor.insert_paste(&line.repeat(PASTE_LIMIT_BYTES / line.len())));
    }
    let (steps, all) = (editor.past.len(), held(&editor.past) + editor.text().len());
    assert!(held(&editor.past) <= HISTORY_MAX_BYTES);
    for _ in 0..2 {
        while editor.can_undo() {
            editor.undo();
            assert_eq!(editor.past_bytes, held(&editor.past));
            let now = held(&editor.past) + held(&editor.future) + editor.text().len();
            assert_eq!(now, all);
        }
        assert_eq!((editor.past_bytes, editor.future.len()), (0, steps));
        while editor.can_redo() {
            editor.redo();
            assert_eq!(editor.past_bytes, held(&editor.past));
        }
        assert_eq!(editor.past.len(), steps);
    }

    // A new change after every step came back, and one made half way.
    editor.insert('x');
    assert_eq!(editor.past_bytes, held(&editor.past));
    assert!(editor.past_bytes <= HISTORY_MAX_BYTES);
    editor.undo();
    editor.undo();
    editor.insert('y');
    assert!(editor.future.is_empty());
    assert_eq!(editor.past_bytes, held(&editor.past));
    assert!(editor.past_bytes <= HISTORY_MAX_BYTES);
}

#[test]
fn text_that_is_back_to_where_it_started_is_not_unsaved() {
    let mut editor = Editor::with_text("SELECT 1;");
    assert!(!editor.has_unsaved_text());
    editor.insert('x');
    assert!(editor.has_unsaved_text());
    editor.undo();
    assert!(!editor.has_unsaved_text(), "after undo");
    editor.insert('x');
    editor.backspace();
    assert!(!editor.has_unsaved_text(), "after backspace");

    // A save moves the point to come back to.
    editor.insert('x');
    editor.mark_saved();
    editor.backspace();
    assert!(editor.has_unsaved_text(), "the file holds the x");
    editor.insert('x');
    assert!(!editor.has_unsaved_text());

    // The same length is not the same text.
    editor.set_text("SELECT 2;");
    editor.backspace();
    editor.insert(',');
    assert!(editor.has_unsaved_text());

    // What a crash left behind was never saved, whatever is typed after it.
    let mut editor = Editor::with_text("SELECT 3;");
    editor.restore_modified(true);
    editor.insert('x');
    editor.undo();
    assert!(editor.has_unsaved_text());
}

#[test]
fn replace_text_keeps_the_saved_baseline_and_supports_undo() {
    // Replacing an empty buffer counts as unsaved; undo returns to empty.
    let mut editor = Editor::default();
    editor.replace_text("CREATE TABLE orders (id int);");
    assert!(editor.is_modified());
    assert!(editor.has_unsaved_text());
    editor.undo();
    assert_eq!(editor.text(), "");
    assert!(!editor.has_unsaved_text());

    // Replacing saved text counts as unsaved; undo returns to the saved baseline.
    let mut editor = Editor::with_text("SELECT 1;");
    editor.replace_text("CREATE TABLE orders (id int);");
    assert!(editor.is_modified());
    assert!(editor.has_unsaved_text());
    editor.undo();
    assert_eq!(editor.text(), "SELECT 1;");
    assert!(!editor.has_unsaved_text());

    // Replacing an unsaved draft keeps both the replacement and the undone draft unsaved.
    let mut editor = Editor::default();
    editor.insert('x');
    assert!(editor.has_unsaved_text());
    editor.replace_text("CREATE TABLE orders (id int);");
    assert!(editor.is_modified());
    assert!(editor.has_unsaved_text());
    editor.undo();
    assert_eq!(editor.text(), "x");
    assert!(editor.has_unsaved_text());

    // Identical replacement is a no-op without changing revision or history.
    let mut editor = Editor::with_text("SELECT 1;");
    let revision = editor.revision();
    editor.replace_text("SELECT 1;");
    assert_eq!(editor.revision(), revision);
    assert!(!editor.is_modified());
    assert!(!editor.can_undo());

    // Saving after replacement moves the baseline to the new text.
    editor.replace_text("SELECT 2;");
    assert!(editor.has_unsaved_text());
    editor.mark_saved();
    assert!(!editor.has_unsaved_text());

    // Crash-recovered drafts keep an unknown baseline across replace_text and undo.
    let mut editor = Editor::with_text("SELECT 3;");
    editor.restore_modified(true);
    editor.replace_text("SELECT 4;");
    assert!(editor.has_unsaved_text());
    editor.undo();
    assert_eq!(editor.text(), "SELECT 3;");
    assert!(editor.has_unsaved_text());
}

/// Compares what the editor keeps with a reading of the text it holds now.
fn assert_reading_is_current(step: &str, editor: &Editor) {
    let text = editor.text();
    assert_eq!(editor.syntax(), tokens(text), "{step}: {text:?}");
    assert_eq!(
        editor.statement_range(),
        crate::query::statements::statement_range_at(text, editor.cursor()),
        "{step}: {text:?}"
    );
    let mut start = 0;
    for (index, line) in text.split('\n').enumerate() {
        let end = start + line.len();
        assert_eq!(
            editor.line_bounds(index + 1),
            (start, end),
            "{step}: {text:?}"
        );
        start = end + 1;
    }
}

#[test]
fn the_kept_reading_follows_every_edit() {
    type Edit = fn(&mut Editor);
    let edits: [(&str, Edit); 21] = [
        ("insert", |e| e.insert('\'')),
        ("newline", Editor::insert_newline),
        ("backspace", Editor::backspace),
        ("delete", Editor::delete_forward),
        ("delete word", Editor::delete_word_left),
        ("set text", |e| {
            e.set_text("SELECT 1;\r\nSELECT 'a;b' -- c\n;x")
        }),
        ("replace range", |e| e.replace_range(0..6, "TABLE")),
        ("literal", |e| e.insert_literal("/* 1;")),
        ("replace match", |e| {
            e.replace_match(0..1, "(");
        }),
        ("replace all", |e| {
            e.replace_all("1", "$$;$$;", true);
        }),
        ("paste", |e| {
            e.insert_paste("\"a;\nb\"; ");
        }),
        ("comment", |e| {
            e.toggle_line_comment();
        }),
        ("duplicate line", |e| {
            e.duplicate_line();
        }),
        ("line up", |e| {
            e.move_line_up();
        }),
        ("line down", |e| {
            e.move_line_down();
        }),
        ("delete line", |e| {
            e.delete_line();
        }),
        ("undo", Editor::undo),
        ("redo", Editor::redo),
        ("left", Editor::move_left),
        ("start", Editor::move_buffer_start),
        ("up", Editor::move_up),
    ];
    let mut editor = Editor::with_text("SELECT 1;\nSELECT 'two';\n\nSELECT 3");
    assert_reading_is_current("with text", &editor);
    let mut next = 1usize;
    for _ in 0..3000 {
        // A fixed walk through the edits in ever other orders.
        next = next.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let (name, edit) = edits[(next >> 16) % edits.len()];
        edit(&mut editor);
        assert_reading_is_current(name, &editor);
        assert_reading_is_current("a copy", &editor.clone());
        if editor.text().len() > 400 {
            editor.set_text("SELECT 1; SELECT 2");
        }
    }
}
