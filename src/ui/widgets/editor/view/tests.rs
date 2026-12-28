use super::*;

#[test]
fn display_units_keep_renderer_clusters_and_complete_control_escapes() {
    let line = LineView::new("界e\u{301}👩\u{200d}💻\t\x1b");
    assert_eq!(
        line.units
            .iter()
            .map(|u| u.text.as_ref())
            .collect::<Vec<_>>(),
        ["界", "e\u{301}", "👩\u{200d}💻", "\\t", "\\x1B"]
    );
    assert_eq!(
        line.units.iter().map(|u| u.width).collect::<Vec<_>>(),
        [2, 1, 2, 2, 4]
    );
    assert_eq!(
        line.units.iter().map(|u| u.column).collect::<Vec<_>>(),
        [1, 2, 4, 7, 8]
    );
    assert!(
        line.units
            .iter()
            .all(|u| !u.text.chars().any(char::is_control))
    );
}

#[test]
fn partial_wide_and_escape_units_become_exact_intersection_blanks() {
    let line = LineView::new("界\tX");
    assert_eq!(line.units[0].clipped(1, 3), Some((0, " ".into())));
    assert_eq!(line.units[1].clipped(1, 2), Some((1, " ".into())));
    assert_eq!(line.units[1].clipped(1, 3), Some((1, "\\t".into())));
    assert_eq!(line.column_at(0), 1);
    assert_eq!(line.column_at(1), 1);
    assert_eq!(line.column_at(2), 2);
    assert_eq!(line.column_at(3), 2);
    assert_eq!(line.column_at(5), 4);
}

#[test]
fn interior_scalar_cursor_selects_whole_combining_and_zwj_cluster() {
    for (text, cursor) in [("e\u{301}X", 1), ("👩\u{200d}💻X", "👩".len())] {
        let line = LineView::new(text);
        let view = Viewport::new(&line, cursor, 8);
        assert_eq!(view.offset, 0);
        assert_eq!(view.caret_cell, 0);
        assert_eq!(view.caret_column, 1);
        assert!(!view.blank_caret);
    }
}

#[test]
fn tiny_capacity_zero_width_and_eol_use_source_mapped_blank() {
    for (text, cursor, column) in [("界X", 0, 1), ("\tX", 0, 1), ("\u{301}", 0, 1), ("X", 1, 2)] {
        let line = LineView::new(text);
        let view = Viewport::new(&line, cursor, 1);
        assert!(view.blank_caret);
        assert_eq!(view.caret_cell, 0);
        assert_eq!(view.caret_column, column);
    }
}

#[test]
fn offset_beyond_u16_recomputes_for_home_and_resize() {
    let text = "x".repeat(70_000);
    let line = LineView::new(&text);
    assert_eq!(Viewport::new(&line, text.len(), 10).offset, 69_991);
    assert_eq!(Viewport::new(&line, 0, 10).offset, 0);
    assert_eq!(Viewport::new(&line, 6, 10).offset, 0);
    assert_eq!(Viewport::new(&line, 6, 5).offset, 2);
    assert_eq!(Viewport::new(&line, text.len(), 70_001).offset, 0);
}

#[test]
fn caret_line_tracks_utf8_relative_offset_and_empty_trailing_line() {
    let mut editor = Editor::with_text("界\n\nabc");
    editor.set_cursor("界\n".len());
    assert_eq!(editor.caret_line(), ("", 0));
    editor.set_cursor(editor.text().len());
    assert_eq!(editor.caret_line(), ("abc", 3));
}

#[test]
fn production_projection_retains_only_visible_units_plus_caret() {
    let text = "x".repeat(1_048_576);
    let capacity = 64;
    let line = LineView::project(&text, 0, capacity, Some(text.len() - 1));
    assert!(
        line.units.len() <= capacity + 1,
        "off-screen source units must not all remain allocated: {}",
        line.units.len()
    );
}

#[test]
fn projected_units_keep_whole_provenance_width_and_far_caret() {
    let text = "界\tX".repeat(1000);
    for (offset, capacity) in [(1, 1), (2, 3), (100, 0), (4998, 4)] {
        let line = LineView::project(&text, offset, capacity, Some(text.len() - 1));
        assert!(line.units.len() <= capacity + 1);
        assert_eq!(line.width, 5000);
        assert_eq!(line.end_column, 3001);
        for unit in &line.units {
            assert!(
                unit.source.contains(&(text.len() - 1))
                    || (unit.width > 0
                        && unit.cell < offset + capacity
                        && offset < unit.cell + unit.width)
            );
        }
    }
}

#[test]
fn zero_width_offscreen_units_are_not_retained_unless_they_own_caret() {
    let text = "\u{301}".repeat(70_000);
    let none = LineView::project(&text, 0, 1, None);
    assert!(none.units.is_empty());
    let caret = LineView::project(&text, 0, 1, Some(2));
    assert_eq!(caret.units.len(), 1);
    assert_eq!(caret.units[0].source, 0..text.len());
}

#[test]
fn unchanged_printable_ascii_matches_public_renderer_graphemes() {
    let text = (b' '..=b'~').map(char::from).collect::<String>();
    let span = Span::raw(&text);
    let expected = span.styled_graphemes(Style::default()).collect::<Vec<_>>();
    let actual = LineView::project(&text, 0, usize::MAX, None);
    assert_eq!(actual.units.len(), expected.len());
    for (byte, (unit, grapheme)) in actual.units.iter().zip(expected).enumerate() {
        assert_eq!(unit.text, grapheme.symbol);
        assert_eq!(unit.source, byte..byte + 1);
        assert_eq!((unit.column, unit.cell, unit.width), (byte + 1, byte, 1));
    }
}

#[test]
fn real_controls_del_and_literal_escapes_preserve_sanitizer_boundaries() {
    let controls = (0u8..=31)
        .chain(std::iter::once(127))
        .map(char::from)
        .collect::<String>();
    let actual = LineView::project(&controls, 0, usize::MAX, None);
    assert_eq!(actual.units.len(), 33);
    for (byte, unit) in actual.units.iter().enumerate() {
        assert_eq!(unit.source, byte..byte + 1);
        assert_eq!(unit.text, sanitize_for_display(&controls[byte..byte + 1]));
        assert!(unit.width > 1);
    }
    let literal = r"\t\x7F\u{009B}";
    let actual = LineView::project(literal, 0, usize::MAX, None);
    assert_eq!(actual.units.len(), literal.len());
    assert!(actual.units.iter().all(|unit| unit.width == 1));
    assert_eq!(
        actual
            .units
            .iter()
            .map(|unit| unit.text.as_ref())
            .collect::<String>(),
        literal
    );
}

#[test]
fn for_source_held_clamps_offset_to_keep_caret_visible() {
    let text = "x".repeat(100);
    // Caret at cell 55, capacity 30 => follow = 26, valid held range = 26..=55.
    assert_eq!(
        Viewport::for_source_held(&text, 55, 30, Some(50)).offset,
        50
    );
    assert_eq!(
        Viewport::for_source_held(&text, 55, 30, Some(20)).offset,
        26
    );
    assert_eq!(
        Viewport::for_source_held(&text, 55, 30, Some(70)).offset,
        55
    );
    assert_eq!(Viewport::for_source_held(&text, 55, 30, None).offset, 26);
    // Zero capacity always ignores the hold and reports follow.
    assert_eq!(Viewport::for_source_held(&text, 55, 0, Some(50)).offset, 56);
    // End-of-line blank caret stays visible inside held offset.
    assert_eq!(
        Viewport::for_source_held(&text, 100, 30, Some(75)).offset,
        75
    );
    assert_eq!(
        Viewport::for_source_held(&text, 100, 30, Some(120)).offset,
        100
    );
}

#[test]
fn hold_after_click_keeps_visible_offset_and_releases_offscreen_short_line() {
    let wide = "x".repeat(100);
    // Visible window is cells 50..80.
    assert_eq!(Viewport::hold_after_click(&wide, 50, 30, 50), Some(50));
    assert_eq!(Viewport::hold_after_click(&wide, 55, 30, 50), Some(50));
    assert_eq!(Viewport::hold_after_click(&wide, 78, 30, 50), Some(50));
    // Rightmost visible cell already equals follow (50), so no hold is needed.
    assert_eq!(Viewport::hold_after_click(&wide, 79, 30, 50), None);
    // Clicking past EOL on a 65-char line whose end (65) is inside 50..80 stays still.
    let medium = "m".repeat(65);
    assert_eq!(Viewport::hold_after_click(&medium, 65, 30, 50), Some(50));
    // Clicking past EOL on a 10-char line ended strictly left of 50 releases the hold.
    let short = "s".repeat(10);
    assert_eq!(Viewport::hold_after_click(&short, 10, 30, 50), None);
    // Clicking the visible right half of a wide char at cell 49 shifts only 1 cell.
    let with_wide = format!("{}界{}", "a".repeat(49), "b".repeat(40));
    assert_eq!(Viewport::hold_after_click(&with_wide, 49, 30, 50), Some(49));
    // Clicking the visible tail of a 4-cell escaped control at cell 47 shifts only 3 cells.
    let with_esc = format!("{}\x1b{}", "a".repeat(47), "b".repeat(40));
    assert_eq!(Viewport::hold_after_click(&with_esc, 47, 30, 50), Some(47));
    // Zero capacity never holds.
    assert_eq!(Viewport::hold_after_click(&wide, 55, 0, 50), None);
}

#[test]
fn qa_hold_after_click_handles_empty_line_and_wide_unit_at_right_edge_and_crlf() {
    // Empty line while scrolled right releases the hold immediately.
    assert_eq!(Viewport::hold_after_click("", 0, 30, 50), None);
    // Single-column capacity never holds an offset past the caret.
    assert_eq!(Viewport::hold_after_click("abcdef", 2, 1, 4), None);
    // A line whose end lands exactly at old_offset (cell 50 == old_offset 50) keeps the hold.
    let exact_edge = "e".repeat(50);
    assert_eq!(
        Viewport::hold_after_click(&exact_edge, 50, 30, 50),
        Some(50)
    );
    // A 2-cell CJK character straddling the right edge (cells 79..81 in 50..80) advances follow to 51.
    let right_wide = format!("{}界b", "a".repeat(79));
    assert_eq!(Viewport::hold_after_click(&right_wide, 79, 30, 50), None);
    assert_eq!(
        Viewport::for_source_held(&right_wide, 79, 30, Some(50)).offset,
        51
    );
    // Control byte inside line uses sanitized width consistently without panic.
    let with_ctrl = format!("{}x\u{0007}yz", "a".repeat(52));
    assert_eq!(Viewport::hold_after_click(&with_ctrl, 54, 30, 50), Some(50));
}
