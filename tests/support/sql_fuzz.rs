//! Generated SQL for the editor's rewrites, from a fixed seed and without a
//! dependency. `IGNATIUS_FUZZ_SEED` moves the run to other cases; a failure
//! names the seed of the one case that failed, which reproduces it alone.

#![allow(dead_code)]

use ignatius::query::statement_ops::{self as ops, StatementEdit, StatementOpError};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// The first seed of a run.
pub fn base_seed() -> u64 {
    std::env::var("IGNATIUS_FUZZ_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0)
}

/// Values the server reads as one piece each, and that no rewrite may alter.
pub const ATOMS: &[&str] = &[
    "1",
    "1.5",
    "1e3",
    ".5e-1",
    "5.",
    "1_000.5",
    "0x1F",
    "0o17",
    "0b101",
    "'a;b'",
    "''",
    "'it''s'",
    "'c:\\d'",
    "E'x\\';y'",
    "E'a\\\\'",
    "B'101'",
    "X'1F'",
    "N'n;'",
    "U&'d\\0061t'",
    "'m\nn'",
    "'m\r\nn'",
    "'x' \n 'y;'",
    "E'x' -- c\n'\\';z'",
    "'x' --c\n'y'",
    "B'1' \n '0'",
    "x'a'\r'b'",
    "$$;--$$",
    "$$\r\n  x $$",
    "$t$ $$ ; $t$",
    "$é$;$é$",
    "\"a;b\"",
    "\"A\"\"--b\"",
    "\"q\nq\"",
    "U&\"d\\0061t\"",
    "col$x$",
    "x$$",
    "é",
    "x\u{3000}",
    "\u{a0}",
    "'--'",
    "'/*'",
];

/// Operators, which fuse into another or into a comment when they are joined.
pub const OPERATORS: &[&str] = &[
    "+", "-", "*", "/", "=", "<", ">", "<>", "<=", "!=", "~", "!~~*", "@>", "->>", "#>>", "&&",
    "||", "@-@", "<->", "?|", "%", "^", "@",
];

const TRIVIA: &[&str] = &[
    " ",
    " ",
    " ",
    "\n",
    "\t",
    "\r\n",
    "\r",
    "\x0b",
    "\x0c",
    " -- c;'\"\n",
    " --\r",
    "/* ; ' */",
    "/* /* n */ ; */",
    "\n\n",
    "\n-- own line\n",
];

/// One statement and the pieces it was built from, in order.
pub fn statement(rng: &mut Rng, operators: bool) -> (String, Vec<&'static str>) {
    let mut pieces = Vec::new();
    let mut sql = String::from(rng.pick(&["SELECT", "select"]));
    for index in 0..1 + rng.below(4) {
        sql.push_str(rng.pick(TRIVIA));
        if index > 0 {
            sql.push(',');
            sql.push_str(rng.pick(TRIVIA));
        }
        let atom = rng.pick(ATOMS);
        pieces.push(atom);
        sql.push_str(atom);
        for _ in 0..if operators { rng.below(4) } else { 0 } {
            for piece in [rng.pick(OPERATORS), rng.pick(ATOMS)] {
                sql.push_str(rng.pick(TRIVIA));
                pieces.push(piece);
                sql.push_str(piece);
            }
        }
    }
    (sql, pieces)
}

pub type Rewrite = fn(&str, usize) -> Result<StatementEdit, StatementOpError>;

/// Every rewrite of the statement under the cursor that keeps all of its
/// values. A new one belongs in this list.
pub const REWRITES: &[(&str, Rewrite)] = &[
    ("format", ops::format_statement_at),
    ("minify", ops::minify_statement_at),
    ("strip comments", ops::strip_statement_comments_at),
    ("uppercase", ops::uppercase_statement_keywords_at),
    ("lowercase", ops::lowercase_statement_keywords_at),
    ("duplicate", ops::duplicate_statement_at),
    ("transaction", ops::wrap_statement_in_transaction_at),
    ("do block", ops::wrap_statement_in_do_block_at),
    ("limit", ops::toggle_statement_limit_at),
    ("offset", ops::toggle_statement_offset_at),
    ("fetch first", ops::toggle_statement_fetch_first_at),
    ("distinct", ops::toggle_statement_distinct_at),
    ("explain", ops::toggle_statement_explain_at),
    ("cte", ops::wrap_statement_in_cte_at),
    ("count", ops::wrap_statement_in_count_at),
    ("subquery", ops::wrap_statement_in_subquery_at),
    ("temp table", ops::wrap_statement_in_temp_table_at),
    ("temp table drop", ops::wrap_statement_in_temp_table_drop_at),
    ("temp view", ops::wrap_statement_in_temp_view_at),
    ("json agg", ops::wrap_statement_in_json_agg_at),
    ("json pretty", ops::wrap_statement_in_json_pretty_at),
    ("exists", ops::wrap_statement_in_exists_at),
    ("not exists", ops::wrap_statement_in_not_exists_at),
    ("materialized", ops::wrap_statement_in_materialized_cte_at),
    (
        "not materialized",
        ops::wrap_statement_in_not_materialized_cte_at,
    ),
    ("row number", ops::wrap_statement_in_row_number_at),
    ("row json", ops::wrap_statement_in_row_json_at),
    ("distinct count", ops::wrap_statement_in_distinct_count_at),
    ("distinct rows", ops::wrap_statement_in_distinct_rows_at),
    ("duplicate rows", ops::wrap_statement_in_duplicate_rows_at),
    ("checksum", ops::wrap_statement_in_result_checksum_at),
    ("cursor", ops::wrap_statement_in_declare_cursor_at),
    ("sample", ops::wrap_statement_in_sample_rows_at),
    ("first row", ops::wrap_statement_in_first_row_at),
    ("column nulls", ops::wrap_statement_in_column_nulls_at),
    ("prepare", ops::wrap_statement_in_prepare_at),
    ("explain json", ops::wrap_statement_in_explain_json_at),
    (
        "explain analyze",
        ops::wrap_statement_in_explain_analyze_buffers_at,
    ),
    (
        "explain costs off",
        ops::wrap_statement_in_explain_costs_off_at,
    ),
];

/// The buffer after `edit`.
pub fn applied(sql: &str, edit: &StatementEdit) -> String {
    let mut after = sql.to_owned();
    after.replace_range(edit.range.clone(), &edit.replacement);
    after
}
