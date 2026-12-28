//! What the editor's rewrites may never do, over generated SQL.
//!
//! A rewrite changes layout or adds words around a statement. It never splits,
//! joins or alters a piece the server reads: the statement that runs must hold
//! what was typed. The pieces come from the generator, not from the client's own
//! lexer, so the two cannot be wrong together.

#[path = "support/sql_fuzz.rs"]
mod sql_fuzz;

use ignatius::query::completion::complete;
use ignatius::query::highlight::{matching_delimiter, tokens};
use ignatius::query::statement_ops::toggle_statement_comment_at;
use ignatius::query::{classify_sql, discover_parameters, format_sql, split};
use sql_fuzz::{REWRITES, Rng, applied, base_seed, statement};

/// Characters that run into the next one when nothing stands between them.
fn fuses(left: char, right: char) -> bool {
    let word = |c: char| c.is_alphanumeric() || !c.is_ascii() || "_$'\".".contains(c);
    let operator = |c: char| "~!@#^&|`?+-*/%<>=".contains(c);
    (word(left) && word(right)) || (operator(left) && operator(right))
}

/// Why `after` does not hold `pieces` whole, in order and apart.
fn lost<'a>(after: &str, pieces: &[&'a str]) -> Option<&'a str> {
    let mut from = 0;
    let mut before: Option<char> = None;
    for piece in pieces {
        let Some(at) = after[from..].find(piece) else {
            return Some(piece);
        };
        let joined = at == 0
            && before
                .zip(piece.chars().next())
                .is_some_and(|(left, right)| fuses(left, right));
        if joined {
            return Some(piece);
        }
        from += at + piece.len();
        before = piece.chars().last();
    }
    None
}

#[test]
fn a_rewrite_keeps_every_piece_of_the_statement() {
    let mut made = vec![0usize; REWRITES.len()];
    for seed in base_seed()..base_seed() + 4_000 {
        let mut rng = Rng(seed);
        let operators = rng.below(2) == 0;
        let (sql, pieces) = statement(&mut rng, operators);
        for (index, (name, rewrite)) in REWRITES.iter().enumerate() {
            let Ok(edit) = rewrite(&sql, 0) else { continue };
            made[index] += 1;
            let after = applied(&sql, &edit);
            assert!(
                after.is_char_boundary(edit.cursor),
                "{name}, seed {seed}: the caret splits a character in {after:?}"
            );
            if let Some(piece) = lost(&after, &pieces) {
                panic!("{name}, seed {seed}: {piece:?} of {sql:?} is not whole in {after:?}");
            }
        }
    }
    for ((name, _), made) in REWRITES.iter().zip(made) {
        assert!(made > 100, "{name} was tried only {made} times");
    }
}

/// Text that opens and closes nothing in particular.
const DEBRIS: &[&str] = &[
    "'",
    "\"",
    "$$",
    "$a$",
    "$",
    "/*",
    "*/",
    "--",
    "(",
    ")",
    "[",
    "]",
    ";",
    ",",
    ".",
    "..",
    ":",
    "::",
    ":n",
    "\\",
    "e'",
    "E",
    "u&",
    "U&'",
    "B'",
    "0x",
    "1e",
    "1e+",
    " ",
    "\n",
    "\r",
    "\x0b",
    "é",
    "😀",
    "\u{a0}",
    "\u{3000}",
    "\0",
    "SELECT",
    "FROM",
    "WHERE",
    "JOIN",
    "ON",
    "AS",
    "WITH",
    "UPDATE",
    "SET",
    "INSERT INTO",
    "DELETE",
    "EXPLAIN",
    "(ANALYZE",
    "UNION",
    "ALL",
    "LIMIT",
    "OFFSET",
    "FOR",
    "IF",
    "NOT",
    "EXISTS",
    "CREATE",
    "DROP",
    "ALTER",
    "TABLE",
    "INDEX",
    "ADD",
    "CHECK",
    "BEGIN",
    "ATOMIC",
    "END",
    "t",
    "a",
    "1",
];

#[test]
fn no_text_makes_reading_or_rewriting_sql_panic() {
    for seed in base_seed()..base_seed() + 3_000 {
        let mut rng = Rng(seed);
        let sql: String = (0..rng.below(30)).map(|_| rng.pick(DEBRIS)).collect();
        let mut cursor = rng.below(sql.len() + 1);
        while !sql.is_char_boundary(cursor) {
            cursor -= 1;
        }
        let run = || {
            let _ = split(&sql);
            let _ = classify_sql(&sql);
            let _ = discover_parameters(&sql);
            let _ = format_sql(&sql, cursor);
            let _ = tokens(&sql);
            let _ = matching_delimiter(&sql, cursor);
            let _ = complete(&sql, cursor, None);
            for (_, rewrite) in REWRITES {
                if let Ok(edit) = rewrite(&sql, cursor) {
                    let after = applied(&sql, &edit);
                    assert!(after.is_char_boundary(edit.cursor), "caret in {after:?}");
                }
            }
        };
        assert!(
            std::panic::catch_unwind(run).is_ok(),
            "seed {seed}, cursor {cursor}: {sql:?}"
        );
    }
}

#[test]
fn a_commented_out_statement_leaves_nothing_to_run() {
    for seed in base_seed()..base_seed() + 2_000 {
        let (sql, _) = statement(&mut Rng(seed), false);
        let edit = toggle_statement_comment_at(&sql, 0).expect("there is a line to comment");
        let after = applied(&sql, &edit);
        assert!(
            split(&after).is_empty(),
            "seed {seed}: {sql:?} became {after:?}"
        );
    }
}

#[test]
fn a_rewrite_keeps_every_named_parameter() {
    const BEFORE: &[&str] = &["=", "<>", "(", ",", "+", "-", " ", "\n", "/**/", "||"];
    for seed in base_seed()..base_seed() + 1_000 {
        let mut rng = Rng(seed);
        let mut sql = String::from("SELECT a");
        for name in [":a", ":_b2", ":Name"] {
            sql.push_str(rng.pick(BEFORE));
            sql.push_str(name);
        }
        let typed = discover_parameters(&sql).expect("few names");
        for (name, rewrite) in REWRITES {
            // A DO block quotes the statement, and nothing in quotes is a name.
            if *name == "do block" {
                continue;
            }
            let Ok(edit) = rewrite(&sql, 0) else { continue };
            let after = applied(&sql, &edit);
            let kept = discover_parameters(&after).expect("few names");
            assert_eq!(
                typed.names(),
                kept.names(),
                "{name}, seed {seed}: {sql:?} became {after:?}"
            );
        }
    }
}
