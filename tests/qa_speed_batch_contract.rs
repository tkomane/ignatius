//! Separate QA pass on the speed batch: the same behaviour with less work. What a
//! person may rely on is that undo still brings text back, that the status bar still
//! names the right line and column, that the caret still finds the same statement,
//! and that the log still holds what one level asks for and nothing more.
//!
//! The last one needs `IGNATIUS_TEST_PG_URI` and skips out loud without it.

#![allow(clippy::print_stderr)]

use ignatius::app::editor::{Editor, PASTE_LIMIT_BYTES};
use ignatius::query::statements::{next_statement_start, prev_statement_start};
use ignatius::query::{format_sql, split, statement_at};
use std::process::Command;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "SELECT", "create", "RULE", "do", "function", "BEGIN", "atomic", "case", "END", " ", " ", "\n",
    "\r\n", "\r", "\t", ";", ";", ";;", "(", ")", "'a;b'", "'", "\"q;\"", "\"", "$$", "$t$;$t$",
    "-- c;\n", "--", "/* ; */", "/*", "*/", "é", "日本", "🚀", "\u{a0}", "x", "1", ",",
];

fn soup(rng: &mut Rng, most: usize) -> String {
    (0..=rng.below(most))
        .map(|_| PIECES[rng.below(PIECES.len())])
        .collect()
}

/// Undo takes back, and redo puts back. However far the undo limit lets somebody go
/// back, the way forward must end at the text that they had, because that text is
/// nowhere else.
#[test]
fn redo_brings_back_the_newest_text_however_large_the_buffer() {
    for count in [2, 7, 8, 9] {
        let mut editor = Editor::default();
        for index in 0..count {
            let line = format!("SELECT {index};\n");
            assert!(editor.insert_paste(&line.repeat(PASTE_LIMIT_BYTES / line.len())));
        }
        let newest = editor.text().to_owned();
        let mut undone = 0;
        while editor.can_undo() {
            editor.undo();
            undone += 1;
        }
        let mut redone = 0;
        while editor.can_redo() {
            editor.redo();
            redone += 1;
        }
        assert!(
            editor.text() == newest,
            "{count} pastes: {undone} undone, {redone} redone, {} of {} bytes are back",
            editor.text().len(),
            newest.len()
        );
    }
}

/// The same with typed words, just before and after the undo limit is reached. A way
/// back that is cut short by the limit still leads forward to the last word.
#[test]
fn redo_brings_back_the_last_word_typed_into_half_a_mebibyte() {
    let line = "SELECT 1234567;\n";
    for words in [62, 63, 64, 70] {
        let mut editor = Editor::default();
        assert!(editor.insert_paste(&line.repeat(512 * 1024 / line.len())));
        for word in 0..words {
            for ch in format!("w{word} ").chars() {
                editor.insert(ch);
            }
        }
        let newest = editor.text().to_owned();
        for _ in 0..2 {
            let mut undone = 0;
            while editor.can_undo() {
                editor.undo();
                undone += 1;
            }
            assert!(undone >= 60, "{words} words: only {undone} steps");
            while editor.can_redo() {
                editor.redo();
            }
            assert!(
                editor.text() == newest,
                "{words} words: the text ends in {:?}",
                &editor.text()[editor.text().len() - 8..]
            );
        }
    }
}

/// An ordinary buffer keeps its two hundred steps, and the newest step stays when
/// one text alone is over the limit.
#[test]
fn the_undo_limit_is_felt_only_in_a_large_buffer() {
    let mut small = Editor::with_text("SELECT 1;\n".repeat(10_000));
    for _ in 0..250 {
        small.insert(' ');
        small.insert('x');
    }
    let mut steps = 0;
    while small.can_undo() {
        small.undo();
        steps += 1;
    }
    assert_eq!(steps, 200);

    let huge = "x".repeat(33 * 1024 * 1024);
    let mut editor = Editor::with_text(huge.as_str());
    editor.insert('y');
    editor.undo();
    assert!(editor.text() == huge, "the newest step was not kept");
    editor.redo();
    assert_eq!(editor.text().len(), huge.len() + 1);
}

/// Line and column are kept up to date per edit, so they are compared with a count
/// from the text itself, across every kind of line break, undo and redo included.
#[test]
fn line_and_column_match_the_text_after_any_edit() {
    let mut rng = Rng(0x5eed);
    for run in 0..60 {
        let mut editor = Editor::with_text(soup(&mut rng, 30));
        for step in 0..80 {
            let text = soup(&mut rng, 5);
            let (line, column) = (rng.below(9), rng.below(9));
            let mut ends = [0; 2].map(|_: i32| rng.below(editor.text().len() + 1));
            for end in &mut ends {
                while !editor.text().is_char_boundary(*end) {
                    *end -= 1;
                }
            }
            ends.sort_unstable();
            let change = rng.below(18);
            match change {
                0 => editor.insert(['a', '\n', '\r', '🚀'][rng.below(4)]),
                1 => editor.insert_newline(),
                2 => editor.backspace(),
                3 => editor.delete_forward(),
                4 => editor.delete_word_left(),
                5 => editor.replace_range(ends[0]..ends[1], &text),
                6 => _ = editor.replace_match(ends[0]..ends[1], &text),
                7 => _ = editor.replace_all("\n", &text, true),
                8 => _ = editor.insert_paste(&text),
                9 => _ = editor.toggle_line_comment(),
                10 => _ = editor.duplicate_line(),
                11 => _ = editor.move_line_up(),
                12 => _ = editor.move_line_down(),
                13 => _ = editor.delete_line(),
                14 | 15 => editor.undo(),
                16 => editor.redo(),
                _ => editor.set_position(line, column),
            }
            let before = &editor.text()[..editor.cursor()];
            let last = before.rsplit('\n').next().unwrap_or(before);
            let place = (before.matches('\n').count() + 1, last.chars().count() + 1);
            assert_eq!(
                (editor.position(), editor.line_count()),
                (place, editor.text().matches('\n').count() + 1),
                "run {run}, step {step}, change {change}: {:?}",
                editor.text()
            );
        }
    }
}

/// The caret stops the search early. It must find what a reading of the whole buffer
/// finds, unterminated quotes and bodies with semicolons included.
#[test]
fn the_statement_at_the_caret_is_the_one_that_a_full_reading_finds() {
    let mut rng = Rng(0xcafe);
    for _ in 0..800 {
        let sql = soup(&mut rng, 24);
        let all = split(&sql);
        for at in 0..=sql.len() + 1 {
            let expected = all
                .iter()
                .find(|s| (s.start..=s.end).contains(&at))
                .or_else(|| all.iter().rfind(|s| s.end <= at))
                .or_else(|| all.first());
            assert_eq!(statement_at(&sql, at).as_ref(), expected, "{sql:?} at {at}");
            let mut starts = all.iter().map(|s| s.start);
            assert_eq!(
                (
                    prev_statement_start(&sql, at),
                    next_statement_start(&sql, at)
                ),
                (
                    starts.clone().rfind(|&start| start < at),
                    starts.find(|&start| start > at)
                ),
                "{sql:?} at {at}"
            );
        }
    }
}

/// Input and the layout that main gave it at cb2a5a09, word for word.
const FORMATTED: &[(&str, &str)] = &[
    (
        "select a, -1, 'from where' from t LEFT outer JOIN u on t.id=u.id and u.x between 1 and 2 or u.y where not exists (select 1 from v) and a in (1,2) group by a having count(*)>1 order by a limit 5",
        "select a,\n  -1,\n  'from where'\nfrom t\nLEFT outer\nJOIN u\non t.id = u.id\n  and u.x between 1 and 2\n  or u.y\nwhere not exists (\n  select 1\n  from v\n)\n  and a in (1, 2)\ngroup by a\nhaving count(*) > 1\norder by a\nlimit 5",
    ),
    (
        "insert into t (a,b) VALUES (1,-2),(3,'x') RETURNING id, characteristics",
        "insert into t(a, b)\nVALUES (1, -2),\n  (3, 'x')\nRETURNING id,\n  characteristics",
    ),
    (
        "update t set a = - 1, b=$1 where id=:id;\ndelete from \"Select\" where c = $$and or$$",
        "update t\nset a = -1,\n  b = $1\nwhere id = :id;\ndelete\nfrom \"Select\"\nwhere c = $$and or$$",
    ),
    (
        "with x as (select 1 union all select 2) select x.a::text, sélect from x inner join y using (id) -- and\nwhere a or b",
        "with x as(\n  select 1\n  union all\n  select 2\n)\nselect x.a::text,\n  sélect\nfrom x\ninner join y using(id) -- and\nwhere a\n  or b",
    ),
    (
        "select f(a,(select max(b) from t where c and d)), case when a then -1 else +2 end from t cross join u intersect select 1 returning_more",
        "select f(a, (\n  select max(b)\n  from t\n  where c\n    and d\n)),\n  case when a then -1 else +2 end\nfrom t\ncross join u\nintersect\nselect 1 returning_more",
    ),
];

#[test]
fn formatting_is_what_it_was() {
    for (sql, expected) in FORMATTED {
        let once = format_sql(sql, 0).expect("formats").text;
        assert_eq!(once, *expected, "{sql:?}");
        assert_eq!(format_sql(&once, 0).expect("formats").text, once);
    }
}

/// `IGNATIUS_LOG` takes one level. Anything else, the list form of other programs
/// included, is refused in words and writes no file.
#[test]
fn the_log_holds_one_level_and_refuses_a_list_of_targets() {
    let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
        .ok()
        .filter(|uri| !uri.is_empty())
    else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return;
    };
    let logged = |level: &str| {
        let root = tempfile::tempdir().expect("temp dir");
        let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
            .env("IGNATIUS_CONFIG_DIR", root.path().join("config"))
            .env("IGNATIUS_DATA_DIR", root.path().join("data"))
            .env("PGPASSFILE", root.path().join("absent"))
            .env("IGNATIUS_LOG", level)
            .args(["query", &uri, "-c", "SELECT 'qa-speed-value'"])
            .output()
            .expect("run ignatius");
        assert!(output.status.success(), "{level}");
        let log = std::fs::read_to_string(root.path().join("data/logs/ignatius.log")).ok();
        let refused = String::from_utf8_lossy(&output.stderr).contains("no log is written");
        (log, refused)
    };
    for (level, writes) in [
        ("off", false),
        ("error", false),
        ("debug", true),
        ("trace", true),
    ] {
        let (log, refused) = logged(level);
        let log = log.expect("a log file");
        assert!(!refused, "{level}");
        assert_eq!(!log.is_empty(), writes, "{level}: {log}");
        assert!(log.lines().all(|line| line.contains(" ignatius")), "{log}");
        assert!(
            !log.contains("qa-speed-value") && !log.contains('\x1b'),
            "{log}"
        );
    }
    for list in ["ignatius=debug", "debug,tokio_postgres=trace"] {
        assert_eq!(logged(list), (None, true), "{list}");
    }
}
