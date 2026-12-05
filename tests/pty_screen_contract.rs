#[path = "support/pty_screen.rs"]
mod pty_screen;

use pty_screen::rendered_screen;

#[test]
fn right_margin_waits_for_printed_text_through_style_changes() {
    assert_eq!(rendered_screen("ABCD", 4, 2, true), ["ABCD", "    "]);
    assert_eq!(
        rendered_screen("ABCD\x1b[31mE\x1b[0mFGHI", 4, 2, true),
        ["EFGH", "I   "],
    );
    assert_eq!(rendered_screen("ABCDE", 4, 2, false), ["ABCE", "    "]);
}

#[test]
fn explicit_cursor_moves_cancel_wrap_and_erase_preserves_editor_prefix() {
    let output = concat!(
        "HEADER",                // right margin
        "\x1b[2;1H 1 |\\h",      // exact editor row, also at the margin
        "\x1b[1Estatus",         // CNL resets column and does not wrap again
        "\x1b[1F\x1b[4G\x1b[2X", // CPL, CHA and ECH
        "\x1b[4G|\\h",
        "\x1b[1d\x1b[4G\x1b[K", // omitted EL clears only the suffix
    );
    assert_eq!(
        rendered_screen(output, 6, 3, true),
        ["HEA   ", " 1 |\\h", "status"]
    );
    assert_eq!(
        rendered_screen("abcdef\x1b[3G\x1b[3X@", 6, 1, true),
        ["ab@  f"],
    );
    assert_eq!(
        rendered_screen("abcdEFGH\x1b[2;2H\x1b[J", 4, 2, true),
        ["abcd", "E   "],
    );
    assert_eq!(
        rendered_screen("abcdEFGH\x1b[2;2H\x1b[1J", 4, 2, true),
        ["    ", "  GH"],
    );
}

#[test]
fn wrapping_mode_and_cursor_controls_follow_the_transcript() {
    assert_eq!(rendered_screen("abc\rD", 3, 2, true), ["Dbc", "   "]);
    assert_eq!(rendered_screen("abc\nD", 3, 2, true), ["abc", "  D"]);
    assert_eq!(rendered_screen("abc\x1b[2dD", 3, 2, true), ["abc", "  D"]);
    assert_eq!(
        rendered_screen("abc\x1b[?7lD\x1b[?25;7hEF", 3, 2, true),
        ["abE", "F  "],
    );
    assert_eq!(
        rendered_screen("\x1b(Bcur\x08X\x1b]0;title\x07", 4, 1, false),
        ["cuX "],
    );
}
