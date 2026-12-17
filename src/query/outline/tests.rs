use super::*;

#[test]
fn empty_and_comment_only_buffers_produce_empty_outline() {
    assert!(extract_outline("").items.is_empty());
    assert!(
        extract_outline("   \n\t  -- just a note\n/* block */\n;\n;")
            .items
            .is_empty()
    );
}

#[test]
fn extracts_statements_preserving_dollar_quotes_lines_and_impacts() {
    let sql = concat!(
        "-- @name: Seed helpers\n",
        "CREATE FUNCTION f() RETURNS void AS $$\n",
        "BEGIN\n",
        "  PERFORM 1; PERFORM 2;\n",
        "END;\n",
        "$$ LANGUAGE plpgsql;\n\n",
        "-- @name: Active users\n",
        "SELECT id, email FROM users WHERE active = true;\n",
        "INSERT INTO audit(msg) VALUES ('x');\n",
        "DROP TABLE obsolete_cache;\n",
    );

    let outline = extract_outline(sql);
    assert!(!outline.exceeded_max_bytes);
    assert!(!outline.truncated);
    assert_eq!(outline.total_statements, 4);
    assert_eq!(outline.items.len(), 4);

    assert_eq!(outline.items[0].index, 1);
    assert_eq!(outline.items[0].name.as_deref(), Some("Seed helpers"));
    assert_eq!(outline.items[0].impact, Impact::Structural);
    assert_eq!(outline.items[0].start_line, 1);
    assert_eq!(outline.items[0].end_line, 6);

    assert_eq!(outline.items[1].index, 2);
    assert_eq!(outline.items[1].name.as_deref(), Some("Active users"));
    assert_eq!(outline.items[1].impact, Impact::Read);
    assert_eq!(outline.items[1].start_line, 8);
    assert_eq!(outline.items[1].end_line, 9);
    assert!(outline.items[1].summary.starts_with("SELECT id, email"));

    assert_eq!(outline.items[2].impact, Impact::Write);
    assert_eq!(outline.items[2].name, None);

    assert_eq!(outline.items[3].impact, Impact::Destructive);
    assert_eq!(outline.items[3].name, None);
}

#[test]
fn active_item_index_tracks_cursor_and_gaps() {
    let sql = "SELECT 1;\n\nSELECT 2;\nSELECT 3;";
    let outline = extract_outline(sql);
    assert_eq!(outline.items.len(), 3);

    assert_eq!(active_item_index(&outline, 0), Some(0));
    assert_eq!(
        active_item_index(&outline, outline.items[1].start_offset + 2),
        Some(1)
    );
    // Gap immediately after statement 1 picks statement 1.
    assert_eq!(
        active_item_index(&outline, outline.items[0].end_offset + 1),
        Some(0)
    );
    // Past EOF picks the final statement.
    assert_eq!(active_item_index(&outline, sql.len() + 20), Some(2));
}

#[test]
fn enforces_statement_count_cap() {
    let mut sql = String::new();
    for i in 0..505 {
        sql.push_str(&format!("SELECT {i};\n"));
    }

    let outline = extract_outline(&sql);
    assert!(!outline.exceeded_max_bytes);
    assert!(outline.truncated);
    assert_eq!(outline.total_statements, 505);
    assert_eq!(outline.items.len(), MAX_OUTLINE_STATEMENTS);
    assert_eq!(outline.items.last().map(|item| item.index), Some(500));
}

#[test]
fn enforces_one_mib_byte_cap() {
    let oversized = "SELECT 1;\n".repeat((MAX_OUTLINE_BYTES / 10) + 16);
    assert!(oversized.len() > MAX_OUTLINE_BYTES);

    let outline = extract_outline(&oversized);
    assert!(outline.exceeded_max_bytes);
    assert!(outline.items.is_empty());
    assert_eq!(outline.total_statements, 0);
}

#[test]
fn preview_bounds_respect_line_limit_and_multibyte_utf8_boundaries() {
    let long_literal = "SELECT '".to_owned() + &"é".repeat(1500) + "';";
    let outline = extract_outline(&long_literal);
    assert_eq!(outline.items.len(), 1);
    let total_preview_bytes: usize = outline.items[0].preview_lines.iter().map(String::len).sum();
    assert!(total_preview_bytes <= MAX_OUTLINE_PREVIEW_BYTES + 32);

    let many_lines = (1..=40)
        .map(|n| format!("  {n} AS c{n},"))
        .collect::<Vec<_>>()
        .join("\n");
    let multi_line_sql = format!("SELECT\n{many_lines}\n  99 AS last_col;");
    let outline = extract_outline(&multi_line_sql);
    assert!(outline.items[0].preview_lines.len() <= MAX_OUTLINE_PREVIEW_LINES);
}

#[test]
fn a_leading_comment_ended_by_a_carriage_return_is_read_alone() {
    let outline = extract_outline("-- @name: probe\rSELECT 1");
    assert_eq!(outline.items[0].name.as_deref(), Some("probe"));
    assert_eq!(outline.items[0].summary, "SELECT 1");
}
