//! QA contract: the calmer screens stay true, whole and clickable.
//!
//! The footer names the state of the connection, setup says what `Esc` really does, a
//! review shows every word before it can be approved, a click takes the cell under it at
//! any width of the row numbers, and the faster lists give the rows of the plain ones.

use ignatius::app::model::{ConnectingStep, ConnectionState};
use ignatius::app::result_filter::filter_rows;
use ignatius::app::setup::{SetupSnapshot, SetupState, SetupStep};
use ignatius::app::tree::{MetadataPayload, Node, NodeKind, ObjectTree, TreeRow};
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::config::{Density, GlyphMode, ThemeChoice, ThemeSelection};
use ignatius::connection::Environment;
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary, SchemaSummary};
use ignatius::postgres::{SessionInfo, TlsState};
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::value::Cell;
use ignatius::ui::theme::ColorDepth;
use ignatius::ui::widgets::{Region, region_at};
use ignatius::ui::{GlyphTier, Glyphs, Keymap, Presentation, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

const THEMES: [ThemeChoice; 7] = [
    ThemeChoice::Dark,
    ThemeChoice::Light,
    ThemeChoice::HighContrast,
    ThemeChoice::FieldIndustrial,
    ThemeChoice::Material,
    ThemeChoice::Atelier,
    ThemeChoice::Paper,
];

const DEPTHS: [ColorDepth; 4] = [
    ColorDepth::TrueColor,
    ColorDepth::Indexed256,
    ColorDepth::Basic16,
    ColorDepth::None,
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % limit
    }
}

fn plain() -> Presentation {
    look(ThemeChoice::Atelier, ColorDepth::None, GlyphTier::Ascii)
}

fn look(theme: ThemeChoice, depth: ColorDepth, tier: GlyphTier) -> Presentation {
    Presentation::new(
        Theme::new(theme, depth != ColorDepth::None).with_depth(depth),
        Glyphs::new(tier),
        true,
    )
}

fn area(model: &Model) -> Rect {
    Rect::new(0, 0, model.size.0, model.size.1)
}

fn paint(model: &Model) -> Buffer {
    let mut buffer = Buffer::empty(area(model));
    ignatius::ui::layout::render(model, &Keymap::new(), area(model), &mut buffer);
    buffer
}

fn lines(model: &Model) -> Vec<String> {
    let buffer = paint(model);
    (0..model.size.1)
        .map(|y| (0..model.size.0).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

fn session(environment: Environment) -> Box<SessionInfo> {
    Box::new(SessionInfo {
        target: "qa@localhost/orders".into(),
        database: "orders".into(),
        user: "qa".into(),
        server_version: "18.7".into(),
        backend_pid: "123".into(),
        search_path: "public".into(),
        read_only: false,
        tls: TlsState::Disabled,
        environment,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    })
}

// ---------------------------------------------------------------- the footer

#[test]
fn the_footer_names_the_connection_at_every_width_with_and_without_a_notice() {
    let failed = || {
        ConnectionState::Failed(Box::new(Diagnostic::new(
            DiagnosticKind::Connection,
            "connection refused",
            "connecting",
        )))
    };
    let connecting = || ConnectionState::Connecting {
        step: ConnectingStep::LoadingCatalogue,
        target: "qa@localhost/orders".into(),
    };
    let states = [
        (
            ConnectionState::Disconnected,
            "Disconnected",
            "Disconnected",
        ),
        (connecting(), "Connecting", "Connecting"),
        (failed(), "Connection failed", "Failed"),
        (
            ConnectionState::Lost {
                info: session(Environment::Local),
            },
            "Connection lost",
            "Offline",
        ),
        (
            ConnectionState::Connected(session(Environment::Local)),
            "Ready",
            "Ready",
        ),
    ];
    for (state, long, short) in states {
        let usable = state.is_usable();
        for presentation in [
            plain(),
            look(
                ThemeChoice::Atelier,
                ColorDepth::TrueColor,
                GlyphTier::Unicode,
            ),
        ] {
            for width in [40, 50, 51, 80, 120] {
                for notice in [None, Some("Saved.")] {
                    let mut model = Model::new(100);
                    model.presentation = presentation.clone();
                    model.connection = state.clone();
                    if long == "Connection lost" {
                        // What a loss leaves behind, as `Message::ConnectionLost` does.
                        model.transaction = TransactionState::Unknown;
                    }
                    model.size = (width, 24);
                    model.buffer_notice = notice.map(Into::into);
                    let footer = lines(&model).pop().expect("a footer");
                    // `Transaction state unknown` leaves 40 columns no room for the long form.
                    let crowded = long == "Connection lost" && width == 40;
                    // One column past the short form, its facts still cut a notice.
                    let cut = long == "Connection lost" && width == 51;
                    let expected = if crowded || (notice.is_some() && width <= 50) {
                        short
                    } else {
                        long
                    };
                    let place = format!("{width} {notice:?}: {footer:?}");
                    assert!(footer.contains(expected), "{expected} at {place}");
                    assert_eq!(footer.contains("Ready"), usable, "{place}");
                    assert_eq!(footer.contains("Autocommit"), usable, "{place}");
                    if let Some(notice) = notice.filter(|_| !crowded && !cut) {
                        assert!(footer.contains(notice), "{place}");
                    }
                }
            }
        }
    }
}

// --------------------------------------------------------------------- setup

/// `Esc` on the first run writes a file with the default preferences. Wherever the card
/// names that key it says so, and in one wording for all steps of a width.
#[test]
fn first_run_setup_says_in_one_wording_that_esc_writes_the_defaults() {
    let presentation = plain();
    let snapshot = SetupSnapshot {
        glyph_mode: GlyphMode::Auto,
        glyphs: presentation.glyphs,
        theme_selection: ThemeSelection::Atelier,
        theme: presentation.theme.clone(),
        density: Density::Comfortable,
        mouse: true,
        reduced_motion: true,
    };
    let mut wrong = Vec::new();
    for width in [40, 50, 51, 56, 60, 64, 66, 80, 120] {
        let mut wordings = BTreeSet::new();
        for step in SetupStep::ALL {
            let mut model = Model::new(100);
            model.presentation = presentation.clone();
            model.size = (width, 24);
            let mut setup = SetupState::new(
                true,
                "/tmp/ignatius-qa/config.toml".into(),
                true,
                false,
                None,
                snapshot.clone(),
            );
            setup.go_to_step(step);
            model.setup = Some(setup);
            let screen = lines(&model);
            // The last line is the footer of the workbench, which only says `Skip`.
            let card = screen[..screen.len() - 1].join("\n");
            // The smallest card has no room for the key on the first three steps.
            let Some((_, after)) = card.split_once("Esc ") else {
                continue;
            };
            let wording = after.trim_start().split("  ").next().unwrap_or_default();
            if !wording.contains("rite") && !wording.contains("Save") {
                wrong.push(format!("{width} columns, {step:?}: Esc {wording}"));
            }
            wordings.insert(wording.to_owned());
        }
        if wordings.len() != 1 {
            wrong.push(format!("{width} columns: {wordings:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "Esc writes a file and the card says:\n{}",
        wrong.join("\n")
    );
}

// ------------------------------------------------------------------- reviews

#[test]
fn a_review_at_the_smallest_size_shows_every_word_before_it_can_be_approved() {
    let long = "x".repeat(75);
    let sql = format!(
        "UPDATE orders SET note = '{long}' WHERE customer_reference = 'quarterly' \
         AND delivered_somewhere = 'Johannesburg' AND \u{540d}\u{524d} = '\u{6771}\u{4eac}';"
    );
    for (width, height) in [(40, 8), (41, 9), (60, 12), (120, 40)] {
        let mut model = Model::new(100);
        model.presentation = plain();
        model.connection = ConnectionState::Connected(session(Environment::Production));
        model.editor.set_text(&sql);
        update(&mut model, Message::Resized(width, height));
        assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
        assert!(model.pending_run.is_some(), "no review opened");

        // One row at a time, so that the first body row of each screen joins to the text.
        let body = |model: &Model| -> Vec<String> {
            let screen = lines(model);
            let rail = screen
                .iter()
                .position(|line| line.contains("scroll"))
                .expect("the keys of the review");
            let top = screen
                .iter()
                .position(|line| line.contains("Confirm"))
                .expect("the title of the review");
            // The box can stand inside the borders of the panes behind it.
            let title = screen[top].find("Confirm").expect("the title");
            let left = screen[top][..title].rfind('+').expect("a corner") + 1;
            let right = title + screen[top][title..].find('+').expect("a corner");
            screen[top + 1..rail]
                .iter()
                .map(|line| {
                    let inside: String = line.chars().skip(left).take(right - left).collect();
                    assert!(inside.starts_with(' ') && inside.ends_with(' '), "{line:?}");
                    inside[1..].trim_end().to_owned()
                })
                .collect()
        };
        let mut rows = Vec::new();
        for _ in 0..200 {
            let shown = body(&model);
            let screen = lines(&model).join("\n");
            let mut trial = model.clone();
            let sent = !update(&mut trial, Message::Action(Action::Activate)).is_empty();
            let blocked = screen.contains("blocked");
            assert_ne!(sent, blocked, "{width}x{height}:\n{screen}");
            if sent {
                rows.extend(shown);
                break;
            }
            assert!(screen.contains("Esc"), "{screen}");
            let mut next = model.clone();
            next.review_scroll += 1;
            rows.push(shown[0].clone());
            model = next;
        }
        let bare = |text: &str| -> String { text.split_whitespace().collect() };
        let whole = bare(&rows.concat());
        assert!(
            whole.contains(&bare(&sql)),
            "{width}x{height} lost text:\n{}",
            rows.join("\n")
        );
        for word in [
            "customer_reference",
            "delivered_somewhere",
            "'Johannesburg'",
        ] {
            assert!(
                rows.iter().any(|row| row.contains(word)),
                "{width}x{height} cut {word}:\n{}",
                rows.join("\n")
            );
        }
    }
}

// ------------------------------------------------------------------ the grid

fn with_result(set: ResultSet) -> Model {
    let mut model = Model::new(200);
    model.presentation = plain();
    model.connection = ConnectionState::Connected(session(Environment::Local));
    model.focus = Focus::Results;
    model.last_execution = Some(Execution {
        notice_report: NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            rows_affected: Some(set.rows.len() as u64),
            result_set: Some(set),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    });
    model
}

#[test]
fn every_visible_cell_takes_its_own_click_from_one_to_six_digits_of_rows() {
    for count in [9usize, 10, 99, 100, 1_000, 10_000, 100_000] {
        // Each question about a place reads the whole result to measure its columns. In a
        // large one, a name of the greatest width ends that at once, and two lines do.
        let large = count > 1_000;
        let name = if large { "a".repeat(80) } else { "a".into() };
        let mut set = ResultSet::new(vec![name, "b".into()], count);
        for row in 0..count {
            assert!(set.push(vec![
                Cell::Text(format!("a{row}.")),
                Cell::Text(format!("b{row}.")),
            ]));
        }
        let mut model = with_result(set);
        model.result_grid.show_quick_stats = !large;
        for width in [40, 80, 120] {
            model.size = (width, 24);
            model.selected_row = count - 1;
            let mut taken = 0;
            let mut read = 0;
            for (y, line) in (0u16..).zip(lines(&model)) {
                // The first column: a number, a space and the value.
                let Some(at) = line
                    .find(" a")
                    .filter(|at| line[at + 2..].starts_with(|next: char| next.is_ascii_digit()))
                else {
                    continue;
                };
                read += 1;
                if large && read > 2 {
                    break;
                }
                let digits = |text: &str| -> String {
                    text.chars().take_while(char::is_ascii_digit).collect()
                };
                let row: usize = digits(&line[at + 2..]).parse().expect("a row");
                let number = line[..at].rsplit([' ', '|']).next().expect("a number");
                let place = format!("{count} rows, {width} wide, line {y}: {line:?}");
                assert_eq!(number, (row + 1).to_string(), "{place}");
                let region = |x: usize| region_at(&model, area(&model), x as u16, y);
                assert!(
                    !matches!(region(at), Some(Region::ResultsCell { .. })),
                    "{place}: the space after the number belongs to no value"
                );
                for (column, start) in [(0, Some(at + 1)), (1, line.find(&format!("b{row}.")))] {
                    let Some(start) = start else { continue };
                    let length = format!("a{row}.").len();
                    for x in start..start + length {
                        assert_eq!(
                            region(x),
                            Some(Region::ResultsCell { row, column }),
                            "{place}, cell {x}"
                        );
                        taken += 1;
                    }
                }
            }
            assert!(taken > 0, "{count} rows, {width} wide: nothing to click");
        }
    }
}

#[test]
fn the_summary_under_a_column_is_a_whole_beginning_of_the_full_one() {
    let mut set = ResultSet::new(vec!["amount".into()], 50);
    for row in 1..=14 {
        assert!(set.push(vec![Cell::Text((row * 12_345).to_string())]));
    }
    let mut model = with_result(set);
    model.sidebar_visible = false;
    let summary = |model: &Model| -> Vec<String> {
        let line = lines(model)
            .into_iter()
            .find(|line| line.contains("amount: "))
            .expect("the summary");
        let (_, values) = line.split_once("amount: ").expect("values");
        values
            .trim_end_matches(['|', ' '])
            .split(" | ")
            .map(|part| part.trim().to_owned())
            .filter(|part| !part.is_empty())
            .collect()
    };
    model.size = (200, 30);
    let full = summary(&model);
    assert!(full.iter().any(|part| part == "sum 1296225"), "{full:?}");
    for width in 40..200 {
        model.size = (width, 30);
        let shown = summary(&model);
        assert!(!shown.is_empty(), "{width}");
        assert!(full.starts_with(&shown), "{width}: {shown:?}");
    }
}

// ------------------------------------------------------------------- filters

#[test]
fn a_filter_matches_what_full_lowercasing_matches() {
    const PIECES: [&str; 18] = [
        "a", "A", "k", "K", "\u{212a}", "\u{130}", "i\u{307}", "\u{df}", "\u{1e9e}", "SS",
        "\u{3a3}", "\u{3c2}", "\u{3c3}", "\u{e9}", "\u{c9}", "7", "_", "Z",
    ];
    let mut dice = Dice(3);
    let mut text = |limit: usize| -> String {
        (0..dice.below(limit))
            .map(|_| PIECES[dice.below(PIECES.len())])
            .collect()
    };
    for _ in 0..250 {
        let mut set = ResultSet::new(vec!["v".into()], 20);
        let mut values = Vec::new();
        for index in 0..20 {
            let value = (index % 9 != 8).then(|| text(6));
            assert!(set.push(vec![value.clone().map_or(Cell::Null, Cell::Text)]));
            values.push(value);
        }
        let needle = text(3) + "a";
        let folded = needle.to_lowercase();
        type Rule = fn(&str, &str) -> bool;
        let rules: [(&str, bool, Rule); 6] = [
            ("", false, |value, needle| value.contains(needle)),
            ("!", true, |value, needle| !value.contains(needle)),
            ("v:=", false, |value, needle| value == needle),
            ("v:!=", true, |value, needle| value != needle),
            ("v:^", false, |value, needle| value.starts_with(needle)),
            ("v:$", false, |value, needle| value.ends_with(needle)),
        ];
        for (operator, null_matches, rule) in rules {
            let expected: Vec<usize> = (0..20)
                .filter(|&row| {
                    values[row]
                        .as_ref()
                        .map_or(null_matches, |value| rule(&value.to_lowercase(), &folded))
                })
                .collect();
            let filter = format!("{operator}{needle}");
            assert_eq!(filter_rows(&set, &filter), expected, "{filter}: {values:?}");
        }
    }
}

// ------------------------------------------------------------------ the tree

/// The rows by their plain definition, without a memory of earlier rows.
fn rows_by_definition(tree: &ObjectTree) -> Vec<TreeRow> {
    fn walk(node: &Node, path: &[usize], filter: &str, rows: &mut Vec<TreeRow>) {
        let mut below = Vec::new();
        if node.expanded || !filter.is_empty() {
            for (index, child) in node.children.iter().enumerate() {
                walk(child, &[path, &[index]].concat(), filter, &mut below);
            }
        }
        // A message names nothing in the database, so a filter never finds one.
        let found = filter.is_empty()
            || !matches!(node.kind, NodeKind::Message(_))
                && node.label().to_ascii_lowercase().contains(filter);
        if found || !below.is_empty() {
            rows.push(TreeRow {
                depth: path.len() - 1,
                label: node.label(),
                detail: node.detail(),
                row_kind: node.row_kind(),
                expandable: node.is_expandable(),
                expanded: node.expanded,
                loading: node.pending.is_some(),
                path: path.to_vec(),
            });
            rows.append(&mut below);
        }
    }
    let filter = tree.filter.trim().to_ascii_lowercase();
    let mut rows = Vec::new();
    for (index, node) in tree.roots.iter().enumerate() {
        walk(node, &[index], &filter, &mut rows);
    }
    rows
}

fn schemas(dice: &mut Dice) -> Vec<SchemaSummary> {
    (0..1 + dice.below(4))
        .map(|index| SchemaSummary {
            name: ["public", "Sales", "caf\u{c9}", "audit"][index].into(),
            usable: dice.below(5) > 0,
            counts: BTreeMap::from([
                (ObjectKind::Table, dice.below(3) as i64),
                (ObjectKind::View, dice.below(12) as i64),
            ]),
        })
        .collect()
}

fn payload(tree: &ObjectTree, path: &[usize], dice: &mut Dice) -> MetadataPayload {
    if matches!(
        tree.node(path).map(|node| &node.kind),
        Some(NodeKind::Object(_))
    ) {
        return MetadataPayload::Relation {
            columns: (0..dice.below(4))
                .map(|index| ColumnInfo {
                    name: format!("col_{index}"),
                    data_type: ["text", "int4"][dice.below(2)].into(),
                    nullable: dice.below(2) == 0,
                    primary_key: index == 0,
                    default: None,
                    requires_default_on_insert: false,
                })
                .collect(),
            indexes: Vec::new(),
        };
    }
    MetadataPayload::Objects(
        (0..dice.below(5))
            .map(|index| ObjectSummary {
                kind: ObjectKind::Table,
                schema: "public".into(),
                name: format!("Orders_{}", index + dice.below(2)),
                readable: dice.below(4) > 0,
                detail: [None, Some("9 rows".into())][dice.below(2)].clone(),
            })
            .collect(),
    )
}

#[test]
fn the_tree_never_draws_old_rows_whatever_changes_it() {
    for seed in 0..60 {
        let mut dice = Dice(seed);
        let mut tree = ObjectTree::default();
        tree.set_schemas(schemas(&mut dice));
        let mut waiting = Vec::new();
        for step in 0..120 {
            let choice = dice.below(16);
            match choice {
                0..=4 => waiting.extend(tree.expand_selected()),
                5 | 6 if !waiting.is_empty() => {
                    // Answers can come late, twice over a reload, or for a node that is gone.
                    let (request, path, _) = waiting.remove(dice.below(waiting.len()));
                    let answer = payload(&tree, &path, &mut dice);
                    tree.apply(request, &path, answer);
                }
                7 if !waiting.is_empty() => {
                    let (request, path, _) = waiting.remove(0);
                    tree.apply_failure(request, &path, "permission denied for table");
                }
                8 => tree.collapse_selected(),
                9 if dice.below(4) == 0 => {
                    tree.collapse_all();
                }
                10 => {
                    tree.filter = [
                        "",
                        "or",
                        "ORD",
                        "s (",
                        "caf\u{c9}",
                        "\u{e9}",
                        " col ",
                        "zzz",
                    ][dice.below(8)]
                    .into();
                }
                11 => {
                    tree.clear_filter();
                }
                // A reload, also the one after a schema was dropped.
                12 if dice.below(3) == 0 => tree.set_schemas(schemas(&mut dice)),
                13 if dice.below(6) == 0 => tree.reset_for_connection(),
                14 => {
                    let path = tree.selected_row().map(|row| row.path);
                    if let Some(path) = path {
                        tree.expand_schema(&path);
                    }
                }
                15 => waiting.extend(tree.load_for_filter()),
                _ => tree.move_selection(dice.below(9) as isize - 4),
            }
            let expected = rows_by_definition(&tree);
            assert_eq!(tree.rows(), expected, "seed {seed}, step {step}, {choice}");
            assert_eq!(
                tree.selected_row(),
                expected
                    .get(tree.selected.min(expected.len().saturating_sub(1)))
                    .cloned(),
                "seed {seed}, step {step}, {choice}"
            );
        }
    }
}

#[test]
fn the_resting_row_of_the_tree_differs_from_its_neighbours_in_every_theme_and_depth() {
    let mut same = Vec::new();
    for theme in THEMES {
        for depth in DEPTHS {
            let mut model = Model::new(100);
            model.presentation = look(theme, depth, GlyphTier::Ascii);
            model.size = (120, 36);
            model.connection = ConnectionState::Connected(session(Environment::Local));
            model.focus = Focus::Editor;
            model.tree.set_schemas(
                ["alpha", "bravo", "charlie"]
                    .map(|name| SchemaSummary {
                        name: name.into(),
                        usable: true,
                        counts: BTreeMap::from([(ObjectKind::Table, 2)]),
                    })
                    .to_vec(),
            );
            model.tree.selected = 1;
            let buffer = paint(&model);
            let look_of = |name: &str| {
                (0..36u16).find_map(|y| {
                    let line: String = (0..30).map(|x| buffer[(x, y)].symbol()).collect();
                    let index =
                        (0..30u16).find_map(|x| match region_at(&model, area(&model), x, y) {
                            Some(Region::SidebarRow { index }) => Some(index),
                            _ => None,
                        })?;
                    let x = line.find(name)? as u16;
                    let cell = &buffer[(x, y)];
                    Some((index, cell.bg, cell.modifier.contains(Modifier::UNDERLINED)))
                })
            };
            let (chosen, resting_bg, resting_line) = look_of("bravo").expect("the chosen row");
            let (_, other_bg, other_line) = look_of("charlie").expect("another row");
            assert_eq!(chosen, 1);
            if (resting_bg, resting_line) == (other_bg, other_line) {
                same.push(format!("{theme:?} {depth:?}"));
            }
        }
    }
    assert!(same.is_empty(), "the chosen row does not show: {same:?}");
}

/// Ink alone does not mark the open buffer: it needs brackets or a surface of its own.
#[test]
fn the_open_buffer_tab_is_marked_and_clickable_in_every_theme_and_depth() {
    let mut unmarked = Vec::new();
    for theme in THEMES {
        for depth in DEPTHS {
            for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
                let mut model = Model::new(100);
                model.presentation = look(theme, depth, tier);
                model.size = (120, 36);
                model.sidebar_visible = false;
                model.focus = Focus::Editor;
                model.buffers.new_buffer(Some("bravo".into()), None);
                model.buffers.new_buffer(Some("charlie".into()), None);
                model.buffers.switch_to(1);
                let buffer = paint(&model);
                let place = |index: usize, name: &str| {
                    area(&model)
                        .positions()
                        .find(|at| {
                            let text: String = (at.x..model.size.0)
                                .take(name.len())
                                .map(|x| buffer[(x, at.y)].symbol())
                                .collect();
                            text == name
                                && region_at(&model, area(&model), at.x, at.y)
                                    == Some(Region::EditorTab { index })
                        })
                        .unwrap_or_else(|| panic!("no tab {name}: {theme:?} {depth:?} {tier:?}"))
                };
                let open = place(1, "2: bravo");
                let other = place(2, "3: charlie");
                let mark = |at: ratatui::layout::Position| {
                    (
                        buffer[(at.x - 1, at.y)].symbol() == "[",
                        buffer[(at.x, at.y)].bg,
                        buffer[(at.x, at.y)].modifier.contains(Modifier::REVERSED),
                    )
                };
                if mark(open) == mark(other) {
                    unmarked.push(format!("{theme:?} {depth:?} {tier:?}"));
                }
            }
        }
    }
    assert!(
        unmarked.is_empty(),
        "the open tab has no mark: {unmarked:?}"
    );
}
