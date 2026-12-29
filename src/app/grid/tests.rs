use super::*;
use crate::query::value::Cell;

fn set(rows: &[&[Option<&str>]]) -> ResultSet {
    let mut result = ResultSet::new(vec!["id".into(), "value".into()], 20);
    for row in rows {
        result.push(
            row.iter()
                .map(|cell| cell.map_or(Cell::Null, |value| Cell::Text(value.to_owned())))
                .collect(),
        );
    }
    result
}

#[test]
fn result_state_defaults_to_truthful_reading_preferences() {
    let state = ResultGridState::new();
    assert!(state.show_types);
    assert!(state.show_quick_stats);
    assert!(!state.freeze_first);
    assert!(state.sort.is_none());
    assert!(state.visible_columns(0).is_empty());
}

#[test]
fn reset_for_result_clears_view_but_keeps_session_preferences() {
    let mut state = ResultGridState::new();
    state.show_types = false;
    state.show_quick_stats = false;
    state.freeze_first = true;
    state.sort = Some(SortSpec {
        column: 1,
        direction: SortDirection::Descending,
    });
    state.hidden_columns.insert(0);
    state.widths.insert(1, 60);
    state.horizontal_start = 4;
    state.note = Some("old result".into());

    state.reset_for_result(&["new".into()]);

    assert_eq!(state.columns_signature, vec!["new"]);
    assert!(!state.show_types);
    assert!(!state.show_quick_stats);
    assert!(state.freeze_first);
    assert!(state.sort.is_none());
    assert!(state.hidden_columns.is_empty());
    assert!(state.widths.is_empty());
    assert_eq!(state.horizontal_start, 0);
    assert!(state.note.is_none());
}

#[test]
fn the_last_visible_column_cannot_be_hidden() {
    let mut state = ResultGridState::new();
    assert!(state.toggle_column(1, 2));
    assert!(!state.toggle_column(0, 2));
    assert_eq!(state.visible_columns(2), vec![0]);
    assert!(
        state
            .note
            .as_deref()
            .is_some_and(|note| note.contains("one result column"))
    );
    assert!(state.toggle_column(1, 2), "restore the hidden neighbour");
    assert_eq!(state.visible_columns(2), vec![0, 1]);
}

#[test]
fn duplicate_labels_are_still_independent_source_columns() {
    let mut state = ResultGridState::new();
    assert!(state.toggle_column(0, 3));
    assert_eq!(state.visible_columns(3), vec![1, 2]);
    assert!(!state.hidden_columns.contains(&1));
    assert!(state.toggle_column(1, 3));
    assert_eq!(state.visible_columns(3), vec![2]);
}

#[test]
fn widths_are_clamped_and_step_from_the_current_display_width() {
    let mut state = ResultGridState::new();
    assert_eq!(state.adjust_width(0, 10, 4), 14);
    assert_eq!(state.adjust_width(0, 14, -100), MIN_COLUMN_WIDTH);
    assert_eq!(state.adjust_width(0, 3, 1000), MAX_COLUMN_WIDTH);
    assert_eq!(state.width_for(0, 12), MAX_COLUMN_WIDTH);
}

#[test]
fn column_width_bounds_and_step_are_the_contract_values() {
    // contracts/grid.md: minimum 4, maximum 80, inclusive, and a keyboard step
    // of 2 cells per press.
    assert_eq!(MIN_COLUMN_WIDTH, 4);
    assert_eq!(MAX_COLUMN_WIDTH, 80);
    assert_eq!(COLUMN_WIDTH_STEP, 2);

    let step = isize::try_from(COLUMN_WIDTH_STEP).expect("a small step");
    let mut state = ResultGridState::new();
    assert_eq!(state.adjust_width(0, 10, step), 12);
    assert_eq!(state.adjust_width(0, 12, -step), 10);
    // An inherited automatic width below the minimum is lifted to the bound
    // before a step is applied.
    assert_eq!(state.adjust_width(1, 1, step), 6);
    assert_eq!(state.adjust_width(2, 1, -step), MIN_COLUMN_WIDTH);
    assert_eq!(
        state.adjust_width(3, MAX_COLUMN_WIDTH, step),
        MAX_COLUMN_WIDTH
    );
}

#[test]
fn automatic_widths_never_go_below_the_minimum() {
    let result = set(&[&[Some("1"), Some("x")]]);
    for index in 0..result.columns.len() {
        assert!(
            automatic_column_width(&result, index) >= MIN_COLUMN_WIDTH,
            "automatic width for column {index} fell below the bound"
        );
    }
}

#[test]
fn sorting_uses_decimal_values_without_floating_point_loss() {
    let result = set(&[
        &[Some("a"), Some("10")],
        &[Some("b"), Some("2")],
        &[Some("c"), Some("9007199254740993")],
        &[Some("d"), Some("9007199254740992")],
    ]);
    let mut state = ResultGridState::new();
    state.toggle_sort(1);
    assert_eq!(
        state.sort_rows(&(0..4).collect::<Vec<_>>(), &result),
        vec![1, 0, 3, 2]
    );
}

#[test]
fn sorting_keeps_null_last_in_both_directions_and_is_stable_for_equals() {
    let result = set(&[
        &[Some("first"), Some("2")],
        &[Some("second"), Some("2.00")],
        &[Some("empty"), Some("")],
        &[Some("null"), None],
    ]);
    let mut state = ResultGridState::new();
    state.toggle_sort(1);
    assert_eq!(
        state.sort_rows(&(0..4).collect::<Vec<_>>(), &result),
        vec![2, 0, 1, 3]
    );
    state.toggle_sort(1);
    assert_eq!(
        state.sort_rows(&(0..4).collect::<Vec<_>>(), &result),
        vec![0, 1, 2, 3]
    );
}

#[test]
fn sorting_cycles_back_to_server_order() {
    let result = set(&[&[Some("first"), Some("b")], &[Some("second"), Some("a")]]);
    let mut state = ResultGridState::new();
    let source = vec![0, 1];
    state.toggle_sort(1);
    assert_eq!(state.sort_rows(&source, &result), vec![1, 0]);
    state.toggle_sort(1);
    state.toggle_sort(1);
    assert!(state.sort.is_none());
    assert_eq!(state.sort_rows(&source, &result), source);
}

#[test]
fn sort_wording_names_the_column_and_replaces_a_different_columns_sort() {
    let columns = vec!["id".to_owned(), "amount".to_owned()];
    let mut state = ResultGridState::new();
    assert_eq!(
        state.sort_label(&columns),
        None,
        "server order has no sort line"
    );
    state.toggle_sort(1);
    assert_eq!(
        state.sort_label(&columns).as_deref(),
        Some("sorted by amount ascending")
    );
    state.toggle_sort(1);
    assert_eq!(
        state.sort_label(&columns).as_deref(),
        Some("sorted by amount descending")
    );
    state.toggle_sort(1);
    assert_eq!(
        state.sort_label(&columns),
        None,
        "the cycle ends in server order"
    );

    state.toggle_sort(1);
    state.toggle_sort(0);
    assert_eq!(
        state.sort_label(&columns).as_deref(),
        Some("sorted by id ascending"),
        "a different column starts ascending and replaces the previous sort"
    );
    assert_eq!(state.sort.map(|sort| sort.column), Some(0));
}

#[test]
fn viewport_position_label_pins_the_four_shapes() {
    assert_eq!(
        viewport_position_label(120, 160, 1_248, 1_248, 1_248, false, false).as_deref(),
        Some("rows 120-160 of 1,248 retained")
    );
    assert_eq!(
        viewport_position_label(120, 160, 10_000, 10_000, 200_000, true, false).as_deref(),
        Some("rows 120-160 of 10,000 retained, of 200,000 returned")
    );
    assert_eq!(
        viewport_position_label(3, 42, 1_032, 1_248, 1_248, false, true).as_deref(),
        Some("rows 3-42 matching 1,032 of 1,248 retained")
    );
    // A filtered, truncated result keeps both facts rather than hiding one.
    assert_eq!(
        viewport_position_label(3, 42, 1_032, 1_248, 200_000, true, true).as_deref(),
        Some("rows 3-42 matching 1,032 of 1,248 retained, of 200,000 returned")
    );
    // Nothing rendered says nothing; it never invents `rows 0-0`.
    assert_eq!(viewport_position_label(1, 0, 0, 0, 0, false, false), None);
    assert_eq!(viewport_position_label(0, 0, 0, 0, 0, false, false), None);
}

#[test]
fn selected_column_window_stays_reachable_and_can_freeze_the_first() {
    let visible = vec![0, 1, 2, 3, 4, 5];
    let widths = vec![8; 6];
    let window = column_window(&visible, 4, &widths, 25, false, 0);
    assert!(window.contains(&4));
    let frozen = column_window(&visible, 4, &widths, 25, true, 0);
    assert_eq!(frozen[0], 0);
    assert!(frozen.contains(&4));
}

#[test]
fn a_narrow_frozen_window_keeps_both_identity_and_selected_column_known() {
    let window = column_window(&[0, 1, 2], 2, &[20, 20, 20], 5, true, 0);
    assert_eq!(window, vec![0, 2]);
}

#[test]
fn a_horizontal_position_cannot_hide_the_selected_column() {
    let visible = vec![0, 1, 2];
    let widths = vec![8; 3];
    assert_eq!(
        column_window(&visible, 2, &widths, usize::MAX, false, usize::MAX),
        visible,
        "an invalid saved offset falls back to a reachable window"
    );
    assert_eq!(
        column_window(&visible, 2, &widths, 12, true, usize::MAX),
        vec![0, 2],
        "freezing keeps identity and the selected source column visible"
    );
}

#[test]
fn reset_view_keeps_reading_preferences_but_clears_result_shape() {
    let mut state = ResultGridState::new();
    state.show_types = false;
    state.freeze_first = true;
    state.toggle_sort(0);
    state.toggle_column(1, 3);
    let _ = state.adjust_width(2, 10, 4);
    state.horizontal_start = 2;
    state.reset_view();

    assert!(state.sort.is_none());
    assert!(state.hidden_columns.is_empty());
    assert!(state.widths.is_empty());
    assert_eq!(state.horizontal_start, 0);
    assert!(!state.show_types);
    assert!(state.freeze_first);
}

#[test]
fn text_sort_handles_case_and_short_rows_without_panicking() {
    let mut result = ResultSet::new(vec!["id".into(), "label".into()], 20);
    result.push(vec![Cell::Text("one".into()), Cell::Text("b".into())]);
    result.push(vec![Cell::Text("two".into()), Cell::Text("A".into())]);
    result.push(vec![Cell::Text("three".into())]);

    let mut state = ResultGridState::new();
    state.toggle_sort(1);
    assert_eq!(
        state.sort_rows(&[0, 1, 2], &result),
        vec![1, 0, 2],
        "case-folded text comes first and a missing cell is last"
    );
}

/// The first column of `set`, sorted ascending.
fn sorted_ascending(set: &ResultSet) -> Vec<String> {
    let mut state = ResultGridState::new();
    state.toggle_sort(0);
    let rows: Vec<usize> = (0..set.rows.len()).collect();
    state
        .sort_rows(&rows, set)
        .into_iter()
        .map(|row| set.rows[row][0].raw().unwrap_or("[null]").to_owned())
        .collect()
}

#[test]
fn sort_puts_a_fraction_below_one_above_zero_and_infinity_and_nan_where_the_server_does() {
    let mut result = set(&[
        &[Some("0.5")],
        &[Some("NaN")],
        &[Some("0")],
        &[Some("-0.05")],
        &[Some("Infinity")],
        &[Some("0.05")],
        &[Some("-Infinity")],
        &[Some("-2")],
        &[Some("2")],
    ]);
    result.set_column_types(vec![Some("numeric".into()), None]);
    // What `SELECT v FROM t ORDER BY v` gives on PostgreSQL 14 and 18.
    assert_eq!(
        sorted_ascending(&result),
        [
            "-Infinity",
            "-2",
            "-0.05",
            "0",
            "0.05",
            "0.5",
            "2",
            "Infinity",
            "NaN"
        ]
    );
}

#[test]
fn sort_orders_money_values_numerically_across_signs_and_locales() {
    let mut usd = set(&[
        &[Some("$10.00")],
        &[Some("-$5.00")],
        &[Some("$2.00")],
        &[Some("($1.00)")],
        &[Some("$1,234.56")],
        &[Some("$0.00")],
    ]);
    usd.set_column_types(vec![Some("money".into()), None]);
    assert_eq!(
        sorted_ascending(&usd),
        ["-$5.00", "($1.00)", "$0.00", "$2.00", "$10.00", "$1,234.56"]
    );

    let mut eur = set(&[
        &[Some("€1.234,56")],
        &[Some("€2,50")],
        &[Some("-€10,00")],
        &[Some("€10,00")],
    ]);
    eur.set_column_types(vec![Some("money".into()), None]);
    assert_eq!(
        sorted_ascending(&eur),
        ["-€10,00", "€2,50", "€10,00", "€1.234,56"]
    );
}

#[test]
fn sort_orders_interval_values_chronologically() {
    let mut result = set(&[
        &[Some("10 days")],
        &[Some("00:30:00")],
        &[Some("1 year 2 mons 3 days 04:05:06.789")],
        &[Some("-2 days")],
        &[Some("2 days")],
        &[Some("3 days 14:00:00")],
        &[Some("1 mon")],
        &[Some("00:00:00")],
        &[Some("-00:30:00")],
    ]);
    result.set_column_types(vec![Some("interval".into()), None]);
    assert_eq!(
        sorted_ascending(&result),
        [
            "-2 days",
            "-00:30:00",
            "00:00:00",
            "00:30:00",
            "2 days",
            "3 days 14:00:00",
            "10 days",
            "1 mon",
            "1 year 2 mons 3 days 04:05:06.789",
        ]
    );
}

#[test]
fn qa_money_and_interval_sort_null_empty_literal_null_and_mixed_currencies() {
    let mut mixed = set(&[
        &[None],
        &[Some("NULL")],
        &[Some("€2.00")],
        &[Some("$10.00")],
        &[Some("")],
        &[Some("$2.00")],
        &[Some("€10.00")],
    ]);
    mixed.set_column_types(vec![Some("money".into()), None]);
    let rows: Vec<usize> = (0..mixed.rows.len()).collect();
    let mut asc = ResultGridState::new();
    asc.sort = Some(SortSpec {
        column: 0,
        direction: SortDirection::Ascending,
    });
    let asc_rows: Vec<&str> = asc
        .sort_rows(&rows, &mixed)
        .into_iter()
        .map(|idx| mixed.rows[idx][0].raw().unwrap_or("<sql-null>"))
        .collect();
    assert_eq!(
        asc_rows,
        [
            "",
            "$2.00",
            "$10.00",
            "€2.00",
            "€10.00",
            "NULL",
            "<sql-null>"
        ]
    );

    let mut desc = ResultGridState::new();
    desc.sort = Some(SortSpec {
        column: 0,
        direction: SortDirection::Descending,
    });
    let desc_rows: Vec<&str> = desc
        .sort_rows(&rows, &mixed)
        .into_iter()
        .map(|idx| mixed.rows[idx][0].raw().unwrap_or("<sql-null>"))
        .collect();
    assert_eq!(
        desc_rows,
        [
            "NULL",
            "€10.00",
            "€2.00",
            "$10.00",
            "$2.00",
            "",
            "<sql-null>"
        ]
    );

    let mut intervals = set(&[
        &[None],
        &[Some("NULL")],
        &[Some("1-2 3 04:05:06")],
        &[Some("2 days")],
        &[Some("")],
        &[Some("-1 day")],
    ]);
    intervals.set_column_types(vec![Some("interval".into()), None]);
    let irows: Vec<usize> = (0..intervals.rows.len()).collect();
    let interval_asc: Vec<&str> = asc
        .sort_rows(&irows, &intervals)
        .into_iter()
        .map(|idx| intervals.rows[idx][0].raw().unwrap_or("<sql-null>"))
        .collect();
    assert_eq!(
        interval_asc,
        [
            "",
            "-1 day",
            "2 days",
            "1-2 3 04:05:06",
            "NULL",
            "<sql-null>"
        ]
    );
}

#[test]
fn qa_parse_row_jump_boundary_and_overflow_inputs() {
    assert_eq!(parse_row_jump("1,000", 1000).unwrap(), 999);
    assert_eq!(parse_row_jump("#1,420", 2000).unwrap(), 1419);
    for invalid in ["", "#", "00,123", "-1", "0"] {
        assert!(parse_row_jump(invalid, 1000).is_err(), "{invalid}");
    }
    for out_of_range in [
        "1,234",
        "99999999999999999999999999999",
        "1,000,000,000,000,000,000,000",
    ] {
        assert!(
            parse_row_jump(out_of_range, 1000)
                .unwrap_err()
                .contains("out of range"),
            "{out_of_range}"
        );
    }
    assert!(
        parse_row_jump("1,234", 0)
            .unwrap_err()
            .contains("no visible rows")
    );
}

#[test]
fn a_column_with_numbers_and_words_has_one_order_whatever_the_order_of_arrival() {
    let values = ["10", "5a", "9", "Infinity", "", "apple", "2"];
    let expected = ["", "2", "9", "10", "5a", "apple", "Infinity"];
    for shift in 0..values.len() {
        let mut result = ResultSet::new(vec!["v".into()], 20);
        for index in 0..values.len() {
            result.push(vec![Cell::Text(
                values[(index + shift) % values.len()].into(),
            )]);
        }
        result.set_column_types(vec![Some("text".into())]);
        assert_eq!(sorted_ascending(&result), expected, "starting at {shift}");
    }
}

#[test]
fn sorting_many_numbers_and_words_does_not_panic() {
    // The standard sort may panic when a comparison has no single order.
    let mut result = ResultSet::new(vec!["v".into()], 5_000);
    let mut seed = 7_u32;
    for _ in 0..5_000 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let number = (seed >> 16) % 500;
        result.push(vec![Cell::Text(if seed & 0x8000 == 0 {
            format!("{number}")
        } else {
            format!("{number}a")
        })]);
    }
    assert_eq!(sorted_ascending(&result).len(), 5_000);
}

#[test]
fn column_quick_stats_computes_numeric_aggregates_only_when_every_non_null_is_finite_f64() {
    let result = set(&[
        &[Some("1"), Some(" 10 ")],
        &[Some("2"), None],
        &[Some("3"), Some("20.5")],
        &[Some("4"), Some("10")],
    ]);
    let stats = ColumnQuickStats::compute(&result, &[0, 1, 2, 3], 1);
    assert_eq!(stats.total_rows, 4);
    assert_eq!(stats.non_null, 3);
    assert_eq!(stats.null_count, 1);
    assert_eq!(stats.distinct, 3);
    assert!(!stats.distinct_capped);
    let num = stats.numeric.expect("all non-null values are finite f64");
    assert!((num.min - 10.0).abs() < 1e-9);
    assert!((num.max - 20.5).abs() < 1e-9);
    assert!((num.sum - 40.5).abs() < 1e-9);
    assert!((num.avg - 13.5).abs() < 1e-9);

    // Filtering to only a subset of visible rows recomputes strictly over those rows.
    let filtered = ColumnQuickStats::compute(&result, &[1, 2], 1);
    assert_eq!(filtered.total_rows, 2);
    assert_eq!(filtered.non_null, 1);
    assert_eq!(filtered.null_count, 1);
    assert_eq!(filtered.distinct, 1);
    let filtered_num = filtered.numeric.expect("single finite row");
    assert!((filtered_num.min - 20.5).abs() < 1e-9);
    assert!((filtered_num.avg - 20.5).abs() < 1e-9);
}

#[test]
fn column_quick_stats_refuses_partial_or_non_finite_numeric_values() {
    // Mixed numeric + text never silently skips non-numeric cells.
    let mixed = set(&[
        &[Some("1"), Some("10")],
        &[Some("2"), Some("n/a")],
        &[Some("3"), Some("20")],
    ]);
    let mixed_stats = ColumnQuickStats::compute(&mixed, &[0, 1, 2], 1);
    assert_eq!(mixed_stats.non_null, 3);
    assert_eq!(mixed_stats.distinct, 3);
    assert!(mixed_stats.numeric.is_none());

    // Empty string is non-NULL text, not NULL and not numeric.
    let with_empty = set(&[&[Some("1"), Some("10")], &[Some("2"), Some("")]]);
    let empty_stats = ColumnQuickStats::compute(&with_empty, &[0, 1], 1);
    assert_eq!(empty_stats.non_null, 2);
    assert_eq!(empty_stats.null_count, 0);
    assert!(empty_stats.numeric.is_none());

    // NaN / Infinity are rejected as non-finite.
    let non_finite = set(&[&[Some("1"), Some("NaN")], &[Some("2"), Some("10")]]);
    assert!(
        ColumnQuickStats::compute(&non_finite, &[0, 1], 1)
            .numeric
            .is_none()
    );
    let inf = set(&[&[Some("1"), Some("inf")]]);
    assert!(ColumnQuickStats::compute(&inf, &[0], 1).numeric.is_none());

    // All-NULL column has no numeric aggregates.
    let all_null = set(&[&[Some("1"), None], &[Some("2"), None]]);
    let null_stats = ColumnQuickStats::compute(&all_null, &[0, 1], 1);
    assert_eq!(null_stats.non_null, 0);
    assert_eq!(null_stats.null_count, 2);
    assert_eq!(null_stats.distinct, 0);
    assert!(null_stats.numeric.is_none());
}

#[test]
fn column_quick_stats_caps_distinct_at_max_and_marks_capped() {
    let mut result = ResultSet::new(vec!["v".into()], MAX_QUICK_STATS_DISTINCT + 100);
    for i in 0..=MAX_QUICK_STATS_DISTINCT {
        result.push(vec![Cell::Text(format!("val-{i}"))]);
    }
    let visible: Vec<usize> = (0..result.rows.len()).collect();
    let stats = ColumnQuickStats::compute(&result, &visible, 0);
    assert_eq!(stats.total_rows, MAX_QUICK_STATS_DISTINCT + 1);
    assert_eq!(stats.non_null, MAX_QUICK_STATS_DISTINCT + 1);
    assert_eq!(stats.distinct, MAX_QUICK_STATS_DISTINCT);
    assert!(stats.distinct_capped);
}

#[test]
fn frozen_first_column_still_shows_adjacent_columns_when_col_zero_selected() {
    let visible = vec![0, 1, 2];
    let widths = vec![8; 3];
    assert_eq!(
        column_window(&visible, 0, &widths, 50, true, 0),
        vec![0, 1, 2]
    );
    // Narrow budget where even column 1 cannot fit alongside frozen column 0.
    assert_eq!(
        column_window(&visible, 0, &[20, 20, 20], 10, true, 0),
        vec![0]
    );
}

#[test]
fn parse_row_jump_accepts_grouped_digits_and_hash_and_rejects_invalid_bounds() {
    assert_eq!(parse_row_jump("1", 10).unwrap(), 0);
    assert_eq!(parse_row_jump(" #42 ", 100).unwrap(), 41);
    assert_eq!(parse_row_jump("1,420", 2000).unwrap(), 1419);
    assert_eq!(parse_row_jump("1,234,567", 2_000_000).unwrap(), 1_234_566);

    for malformed in [
        "1,2,3", "12,34", "1234,567", "1,234,56", "0,123", "1,,2", ",5", "5,",
    ] {
        assert!(
            parse_row_jump(malformed, 500_000)
                .unwrap_err()
                .contains("Invalid row number"),
            "{malformed}"
        );
    }

    assert!(
        parse_row_jump("0", 10)
            .unwrap_err()
            .contains("1 or greater")
    );
    assert!(
        parse_row_jump("11", 10)
            .unwrap_err()
            .contains("out of range")
    );
    assert!(
        parse_row_jump("-3", 10)
            .unwrap_err()
            .contains("Invalid row number")
    );
    assert!(
        parse_row_jump("1,,2", 500)
            .unwrap_err()
            .contains("Invalid row number")
    );
    assert!(
        parse_row_jump(",5", 500)
            .unwrap_err()
            .contains("Invalid row number")
    );
    assert!(
        parse_row_jump("5,", 500)
            .unwrap_err()
            .contains("Invalid row number")
    );
    assert!(
        parse_row_jump("abc", 10)
            .unwrap_err()
            .contains("Invalid row number")
    );
    assert!(
        parse_row_jump("", 10)
            .unwrap_err()
            .contains("Invalid row number")
    );
    assert!(
        parse_row_jump("1", 0)
            .unwrap_err()
            .contains("no visible rows")
    );
}

#[test]
fn column_jump_preview_sanitizes_collapses_and_truncates() {
    assert_eq!(column_jump_preview(None), None);
    assert_eq!(
        column_jump_preview(Some(&Cell::Null)),
        Some("NULL".to_owned())
    );
    let empty = Cell::Text("   ".into());
    assert_eq!(column_jump_preview(Some(&empty)), None);

    let multiline = Cell::Text("hello\x1b[31m   world\nnext".into());
    let preview = column_jump_preview(Some(&multiline)).expect("sanitized preview");
    assert!(preview.contains("hello"));
    assert!(preview.contains("world"));
    assert!(preview.contains("next"));
    assert!(!preview.contains("   "));
    assert!(!preview.contains('\x1b'));
    assert!(!preview.contains('\n'));

    let long = Cell::Text("a".repeat(MAX_COLUMN_JUMP_PREVIEW_WIDTH + 20));
    let preview = column_jump_preview(Some(&long)).expect("long preview");
    assert!(display_width(&preview) <= MAX_COLUMN_JUMP_PREVIEW_WIDTH);
    assert_ne!(preview, "a".repeat(MAX_COLUMN_JUMP_PREVIEW_WIDTH + 20));
}

#[test]
fn show_all_columns_restores_hidden_columns_and_preserves_other_view_settings() {
    let mut grid = ResultGridState::new();
    grid.freeze_first = true;
    grid.sort = Some(SortSpec {
        column: 1,
        direction: SortDirection::Descending,
    });
    grid.widths.insert(1, 24);
    assert!(grid.toggle_column(0, 3));
    assert!(grid.toggle_column(2, 3));
    assert_eq!(grid.visible_columns(3), vec![1]);

    assert_eq!(grid.show_all_columns(), 2);
    assert!(grid.hidden_columns.is_empty());
    assert!(grid.note.is_none());
    assert_eq!(grid.visible_columns(3), vec![0, 1, 2]);
    assert!(grid.freeze_first);
    assert!(grid.sort.is_some());
    assert_eq!(grid.widths.get(&1), Some(&24));

    assert_eq!(grid.show_all_columns(), 0);
    assert!(
        grid.note
            .as_deref()
            .is_some_and(|note| note.contains("already shown"))
    );
}

#[test]
fn column_quick_stats_render_summary_formats_numeric_filtered_and_sanitized_headers() {
    let result = set(&[
        &[Some("1"), Some("10")],
        &[Some("2"), None],
        &[Some("3"), Some("20.5")],
    ]);
    let stats = ColumnQuickStats::compute(&result, &[0, 2], 1);
    let summary = stats
        .render_summary("amount\n\x1b[31mbad", result.rows.len(), true)
        .expect("bounded summary renders cleanly");
    assert!(!summary.contains('\x1b'));
    assert!(summary.contains("column: amount\\n\\x1B[31mbad"));
    assert!(summary.contains("rows: 2 visible of 3 retained"));
    assert!(summary.contains("non_null: 2"));
    assert!(summary.contains("nulls: 0"));
    assert!(summary.contains("distinct: 2"));
    assert!(summary.contains("min: 10\nmax: 20.5\nsum: 30.5\navg: 15.25"));

    let text_col = ColumnQuickStats::compute(&set(&[&[Some("a"), Some("ok")]]), &[0], 1);
    let text_summary = text_col
        .render_summary("status", 1, false)
        .expect("non-numeric summary");
    assert!(text_summary.contains("rows: 1\nnon_null: 1"));
    assert!(!text_summary.contains("min:"));
}

#[test]
fn automatic_column_width_caps_at_max_when_header_or_early_row_hits_limit() {
    let long_header = "h".repeat(MAX_COLUMN_WIDTH + 10);
    let mut header_set = ResultSet::new(vec![long_header], 10);
    header_set.push(vec![Cell::Text("tiny".into())]);
    assert_eq!(automatic_column_width(&header_set, 0), MAX_COLUMN_WIDTH);

    let mut row_set = ResultSet::new(vec!["col".into()], 10);
    row_set.push(vec![Cell::Text("x".repeat(MAX_COLUMN_WIDTH))]);
    row_set.push(vec![Cell::Text("z".repeat(MAX_COLUMN_WIDTH + 50))]);
    assert_eq!(automatic_column_width(&row_set, 0), MAX_COLUMN_WIDTH);
}

#[test]
fn schwartzian_text_sort_matches_unicode_and_ascii_folding_including_kelvin_sign() {
    // U+212A (KELVIN SIGN) lowercases to ASCII 'k', so ASCII-vs-Unicode
    // comparison must fold identically to full Unicode lowercasing.
    let mut result = ResultSet::new(vec!["v".into()], 20);
    result.push(vec![Cell::Text("mango".into())]);
    result.push(vec![Cell::Text("\u{212a}ilo".into())]);
    result.push(vec![Cell::Text("Kite".into())]);
    result.push(vec![Cell::Text("alpha".into())]);
    result.push(vec![Cell::Text("éclair".into())]);
    result.push(vec![Cell::Text("".into())]);
    result.push(vec![Cell::Null]);

    let mut state = ResultGridState::new();
    state.toggle_sort(0);
    let asc = state.sort_rows(&(0..7).collect::<Vec<_>>(), &result);
    assert_eq!(asc, vec![5, 3, 1, 2, 0, 4, 6]);

    state.toggle_sort(0);
    let desc = state.sort_rows(&(0..7).collect::<Vec<_>>(), &result);
    assert_eq!(desc, vec![4, 0, 2, 1, 3, 5, 6]);
}

#[test]
fn qa_schwartzian_sort_preserves_tie_breakers_mixed_types_and_null_last_in_both_directions() {
    let mut result = ResultSet::new(vec!["v".into()], 20);
    result.push(vec![Cell::Text("10".into())]);
    result.push(vec![Cell::Null]);
    result.push(vec![Cell::Text("2".into())]);
    result.push(vec![Cell::Text("abc".into())]);
    result.push(vec![Cell::Text("ABC".into())]);
    result.push(vec![Cell::Text("".into())]);
    result.push(vec![Cell::Null]);
    result.push(vec![Cell::Text("2.0".into())]);

    let mut state = ResultGridState::new();
    state.toggle_sort(0);
    let asc = state.sort_rows(&(0..8).collect::<Vec<_>>(), &result);
    // Empty first, then numbers (2/2.0 tied by source index, then 10), then text (ABC < abc), then NULLs in index order.
    assert_eq!(asc, vec![5, 2, 7, 0, 4, 3, 1, 6]);

    state.toggle_sort(0);
    let desc = state.sort_rows(&(0..8).collect::<Vec<_>>(), &result);
    // Reversed non-NULL values, NULLs remain last in stable source-index order.
    assert_eq!(desc, vec![3, 4, 0, 2, 7, 5, 1, 6]);
}

/// The comparison that the prepared sort keys replaced, kept as the definition of the order.
fn order_by_definition(
    left: usize,
    right: usize,
    set: &ResultSet,
    direction: SortDirection,
) -> Ordering {
    let cell = |row: usize| set.rows.get(row).and_then(|row| row.first());
    let raw = |row| cell(row).and_then(Cell::raw).unwrap_or_default();
    let display = |row| cell(row).map(Cell::display).unwrap_or_default();
    let null = |row| cell(row).is_none_or(Cell::is_null);
    let numeric = set
        .column_type(0)
        .is_none_or(crate::analytics::is_numeric_pg_type);
    let number = |text| {
        if numeric {
            NumberKey::parse(text)
        } else {
            NumberKey::parse_finite(text)
        }
    };
    if null(left) || null(right) {
        return null(left).cmp(&null(right)).then(left.cmp(&right));
    }
    let values = match (number(raw(left)), number(raw(right))) {
        _ if raw(left).is_empty() || raw(right).is_empty() => {
            raw(right).is_empty().cmp(&raw(left).is_empty())
        }
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => display(left)
            .to_lowercase()
            .cmp(&display(right).to_lowercase())
            .then_with(|| display(left).cmp(&display(right))),
    };
    match direction {
        SortDirection::Ascending => values,
        SortDirection::Descending => values.reverse(),
    }
    .then(left.cmp(&right))
}

#[test]
fn prepared_sort_keys_give_the_order_of_the_plain_comparison() {
    const VALUES: [&str; 40] = [
        "",
        " ",
        "NaN",
        "nan",
        "Infinity",
        "-Infinity",
        "inf",
        "0",
        "-0",
        "0.0",
        "2",
        "2.00",
        "10",
        "1e3",
        "1000",
        "-5",
        "+5",
        " 7",
        "7 ",
        "9007199254740993",
        "9007199254740992",
        "abc",
        "ABC",
        "aBc",
        "ab",
        "Zeta",
        "zeta",
        "\u{212a}ilo",
        "kilo",
        "KILO",
        "\u{c9}t\u{e9}",
        "\u{e9}t\u{e9}",
        "\u{130}",
        "i\u{307}",
        "\u{3a3}\u{391}\u{3a3}",
        "\u{3c3}\u{3b1}\u{3c2}",
        "10 apples",
        "a\nb",
        "a\u{1b}[31mb",
        "\u{1f600}",
    ];
    let mut seed = 7u64;
    let mut below = |limit: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % limit
    };
    for round in 0..300 {
        let mut result = ResultSet::new(vec!["v".into()], 100);
        if round % 3 > 0 {
            let label = ["text", "numeric"][round % 3 - 1];
            assert!(result.set_column_types(vec![Some(label.into())]));
        }
        for _ in 0..below(60) {
            let value = below(VALUES.len() + 4);
            let cell = VALUES
                .get(value)
                .map_or(Cell::Null, |text| Cell::Text((*text).into()));
            assert!(result.push(vec![cell]));
        }
        // A filter hands over some of the rows, in any order.
        let mut rows: Vec<usize> = (0..result.rows.len()).filter(|_| below(5) > 0).collect();
        if below(2) == 0 {
            rows.reverse();
        }
        for direction in [SortDirection::Ascending, SortDirection::Descending] {
            let mut state = ResultGridState::new();
            state.sort = Some(SortSpec {
                column: 0,
                direction,
            });
            let mut expected = rows.clone();
            expected.sort_by(|left, right| order_by_definition(*left, *right, &result, direction));
            assert_eq!(
                state.sort_rows(&rows, &result),
                expected,
                "round {round}, {direction:?}: {:?}",
                result.rows
            );
        }
    }
}

/// Asks twice, so that the second answer is a kept one, and compares both with
/// what a grid that has kept nothing works out.
fn assert_facts_are_current(step: &str, grid: &ResultGridState, set: &ResultSet, filter: &str) {
    let fresh_rows = grid.sort_rows(&crate::app::result_filter::filter_rows(set, filter), set);
    let fresh_widths: Vec<_> = (0..set.columns.len())
        .map(|index| automatic_column_width(set, index))
        .collect();
    for _ in 0..2 {
        let rows = grid.shown_rows(set, filter);
        assert_eq!(*rows, fresh_rows, "{step}");
        assert_eq!(*grid.automatic_widths(set), fresh_widths, "{step}");
        assert_eq!(*grid.numeric_columns(set), column_alignment(set), "{step}");
        for column in 0..=set.columns.len() {
            assert_eq!(
                grid.quick_stats(set, &rows, column),
                ColumnQuickStats::compute(set, &fresh_rows, column),
                "{step}, column {column}"
            );
        }
    }
}

#[test]
fn kept_facts_follow_every_input() {
    let mut grid = ResultGridState::new();
    let mut result = set(&[
        &[Some("10"), Some("ten")],
        &[Some("9"), Some("nine")],
        &[None, Some("none")],
    ]);
    let mut filter = String::new();
    let check = assert_facts_are_current;
    check("a new result", &grid, &result, &filter);

    grid.toggle_sort(0);
    check("a sort", &grid, &result, &filter);
    grid.toggle_sort(0);
    check("the other direction", &grid, &result, &filter);
    grid.toggle_sort(1);
    check("another column", &grid, &result, &filter);
    for typed in ["n", "ni", "n", "id:9", "id:null", "zzz", " ", ""] {
        filter = typed.to_owned();
        check(typed, &grid, &result, &filter);
    }
    filter = "id:>9".to_owned();
    grid.toggle_column(1, 2);
    check("a hidden column", &grid, &result, &filter);
    grid.widths.insert(0, 30);
    check("a chosen width", &grid, &result, &filter);

    assert!(result.push(vec![
        Cell::Text("11".into()),
        Cell::Text("a longer value".into())
    ]));
    check("a fetched row", &grid, &result, &filter);
    result.rows[0][0] = Cell::Text("8".to_owned());
    check("a cell changed in place", &grid, &result, &filter);
    result.rows[1][0] = Cell::Text("not a number".to_owned());
    check(
        "a column that is no longer numeric",
        &grid,
        &result,
        &filter,
    );
    result.rows.pop();
    result.rows.swap(0, 1);
    check("fewer rows in another order", &grid, &result, &filter);
    result.column_types = vec![Some("text".to_owned()), Some("text".to_owned())];
    check("other types, so another sort", &grid, &result, &filter);
    result.rows[0][0] = Cell::Text("-$3.00".to_owned());
    result.rows[1][0] = Cell::Text("$1,200.00".to_owned());
    result.rows[2][0] = Cell::Text("2 days".to_owned());
    grid.sort = Some(SortSpec {
        column: 0,
        direction: SortDirection::Ascending,
    });
    for name in ["money", "interval", "integer", "text", "money"] {
        result.column_types[0] = Some(name.to_owned());
        check(name, &grid, &result, "");
    }
    result.columns[0] = "number".to_owned();
    check(
        "a renamed column, so another filter",
        &grid,
        &result,
        &filter,
    );

    // A refresh of the same shape can be allocated where the last result was.
    for run in 0..20 {
        result = set(&[&[Some(&run.to_string()), Some("same")], &[Some("5"), None]]);
        check("a refresh", &grid, &result, &filter);
    }
    check(
        "a result without data",
        &grid,
        &ResultSet::unavailable(2, 20),
        &filter,
    );
    check("no columns", &grid, &ResultSet::new(Vec::new(), 0), &filter);
    check("back again", &grid, &result, &filter);
    grid.reset_view();
    check("a reset view", &grid, &result, &filter);
}

#[test]
fn facts_are_worked_out_once() {
    let mut grid = ResultGridState::new();
    let result = set(&[&[Some("2"), None], &[Some("1"), None]]);
    let rows = grid.shown_rows(&result, "");
    assert!(Arc::ptr_eq(&rows, &grid.shown_rows(&result, "")));
    let widths = grid.automatic_widths(&result);
    grid.toggle_sort(0);
    let sorted = grid.shown_rows(&result, "");
    assert_eq!(*sorted, [1, 0]);
    assert!(!Arc::ptr_eq(&rows, &sorted));
    assert!(
        Arc::ptr_eq(&widths, &grid.automatic_widths(&result)),
        "a sort leaves the widths alone"
    );
    // What is kept is no part of what a grid is.
    assert_eq!(grid, grid.clone());
}
