//! QA contract: what is drawn is what a click takes, wherever the lists stand.
//!
//! Long seeded sessions mix clicks, double clicks, the wheel, keys, sizes, sorts,
//! filters, hidden, wide and pinned columns, new results and tree reloads. After
//! each step the screen is read back and compared with what a click there would
//! take. The steps are the same on every run, and nothing depends on time.

use ignatius::app::grid::MAX_COLUMN_WIDTH;
use ignatius::app::message::{Direction, Effect, MouseButton, MouseKind, MouseModifiers};
use ignatius::app::tree::MetadataPayload;
use ignatius::app::{Action, Focus, Message, Model, update};
use ignatius::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary, SchemaSummary};
use ignatius::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use ignatius::query::value::Cell;
use ignatius::ui::Keymap;
use ignatius::ui::widgets::{Region, region_at};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::collections::BTreeMap;
use std::time::Duration;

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

/// A value that says where it came from: result, row and column.
fn label(row: usize, column: usize) -> String {
    format!("r{row:03}c{column:02}.")
}

fn execution(job: u64, rows: usize, columns: usize) -> Execution {
    let mut set = ResultSet::new((0..columns).map(|c| format!("name_{c}")).collect(), rows);
    for row in 0..rows {
        let cells = (0..columns)
            .map(|column| {
                // Every third column is wider than the others.
                let tail = "x".repeat(if column % 3 == 1 { 20 } else { 0 });
                Cell::Text(label(row, column) + &tail)
            })
            .collect();
        assert!(set.push(cells));
    }
    Execution {
        notice_report: NoticeReport::default(),
        job: JobId(job),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(rows as u64),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    }
}

fn schemas() -> Vec<SchemaSummary> {
    (0..3)
        .map(|index| SchemaSummary {
            name: format!("schema_{index}"),
            usable: true,
            counts: BTreeMap::from([(ObjectKind::Table, 25)]),
        })
        .collect()
}

/// Sends a message and answers what the tree asks for, as the server would.
fn send(model: &mut Model, message: Message) {
    for effect in update(model, message) {
        if let Effect::LoadMetadata { request, path, .. } = effect {
            let payload =
                if model.tree.node(&path).is_some_and(|node| {
                    matches!(node.kind, ignatius::app::tree::NodeKind::Object(_))
                }) {
                    MetadataPayload::Relation {
                        columns: (0..4)
                            .map(|index| ColumnInfo {
                                name: format!("column_{index}"),
                                data_type: "text".into(),
                                nullable: true,
                                primary_key: false,
                                default: None,
                                requires_default_on_insert: false,
                            })
                            .collect(),
                        indexes: Vec::new(),
                    }
                } else {
                    MetadataPayload::Objects(
                        (0..25)
                            .map(|index| ObjectSummary {
                                kind: ObjectKind::Table,
                                schema: "schema_0".into(),
                                name: format!("table_{index:02}"),
                                readable: true,
                                detail: None,
                            })
                            .collect(),
                    )
                };
            send(
                model,
                Message::MetadataLoaded {
                    request,
                    path,
                    payload: Box::new(Ok(payload)),
                },
            );
        }
    }
}

fn key(model: &mut Model, action: Action) {
    send(model, Message::Action(action));
}

fn mouse(model: &mut Model, kind: MouseKind, x: u16, y: u16) {
    send(
        model,
        Message::Mouse {
            kind,
            column: x,
            row: y,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
}

fn click(model: &mut Model, x: u16, y: u16) {
    mouse(model, MouseKind::Down(MouseButton::Left), x, y);
    mouse(model, MouseKind::Up(MouseButton::Left), x, y);
}

fn area(model: &Model) -> Rect {
    Rect::new(0, 0, model.size.0, model.size.1)
}

/// The rows and cells of the two lists that a click can take, found by trying
/// places on the screen in the order that `dice` gives.
fn list_place(model: &Model, dice: &mut Dice) -> Option<(u16, u16, Region)> {
    let area = area(model);
    (0..200).find_map(|_| {
        let x = dice.below(usize::from(area.width)) as u16;
        let y = dice.below(usize::from(area.height)) as u16;
        let region = region_at(model, area, x, y)?;
        matches!(
            region,
            Region::SidebarRow { .. } | Region::ResultsCell { .. }
        )
        .then_some((x, y, region))
    })
}

/// Compares every value and every tree row that is drawn with what a click on it
/// takes, and requires the selected row to be among the drawn ones.
fn check(model: &Model, step: &str) {
    let area = area(model);
    let mut buf = Buffer::empty(area);
    ignatius::ui::layout::render(model, &Keymap::new(), area, &mut buf);
    let rows = model.displayed_rows();
    let tree = model.tree.rows();
    let (mut selected_row, mut selected_object) = (None, None);
    // Every column is compared on the first line of values, one on each other line.
    let mut first_line = None;
    for y in 0..area.height {
        let line: Vec<&str> = (0..area.width).map(|x| buf[(x, y)].symbol()).collect();
        // The second cell of a line belongs to the tree where the tree is drawn.
        if let Some(Region::SidebarRow { index }) = region_at(model, area, 1, y) {
            *selected_object.get_or_insert(false) |= index == model.tree.selected;
        }
        let mut values_seen = false;
        for x in 0..area.width {
            if values_seen || !matches!(line[usize::from(x)], "r" | "t") {
                continue;
            }
            let here: String = line[usize::from(x)..].concat();
            let byte = |index: usize| here.as_bytes().get(index).copied().unwrap_or(b' ');
            if byte(0) == b'r' && byte(1).is_ascii_digit() && byte(4) == b'c' {
                let Some(Region::ResultsCell { row, column }) = region_at(model, area, x, y) else {
                    continue;
                };
                *selected_row.get_or_insert(false) |= row == model.selected_row;
                let expected = label(rows[row], column);
                values_seen = *first_line.get_or_insert(y) != y;
                let shown = here.find(['…', ' ']).unwrap_or(9).min(expected.len());
                assert!(
                    here.starts_with(&expected[..shown]),
                    "{step}: {x},{y} takes {expected} and shows {here:.20}"
                );
            } else if here.starts_with("table_") && byte(6).is_ascii_digit() {
                let Some(Region::SidebarRow { index }) = region_at(model, area, x, y) else {
                    continue;
                };
                let name = &tree[index].label;
                let shown = here.find(['…', ' ']).unwrap_or(8).min(name.len());
                assert!(
                    here.starts_with(&name[..shown]),
                    "{step}: {x},{y} takes {name} and shows {here:.20}"
                );
            }
        }
    }
    assert_ne!(selected_row, Some(false), "{step}: the result row is gone");
    assert_ne!(selected_object, Some(false), "{step}: the object is gone");
}

/// One step of a session. The text names it when an assertion fails.
fn random_step(model: &mut Model, dice: &mut Dice) -> String {
    let mut choice = dice.below(24);
    let place = (choice <= 8).then(|| list_place(model, dice)).flatten();
    if place.is_none() && choice <= 8 {
        choice = 9;
    }
    match (choice, place) {
        (0..=6, Some((x, y, region))) => {
            model.mouse.last_click = None;
            let step = format!("a click at {x},{y} on {region:?}");
            click(model, x, y);
            assert_eq!(
                region_at(model, area(model), x, y),
                Some(region.clone()),
                "{step} moved the list, size {:?}",
                model.size
            );
            match region {
                Region::ResultsCell { row, column } => {
                    assert_eq!((model.selected_row, model.selected_column), (row, column));
                    assert_eq!(model.focus, Focus::Results);
                    let taken = model.selected_source_row();
                    if dice.below(2) == 0 {
                        click(model, x, y);
                        assert!(model.inspector.is_some(), "{step} twice opened nothing");
                        assert_eq!(model.selected_source_row(), taken);
                        assert_eq!(model.selected_column, column);
                        key(model, Action::Dismiss);
                    }
                }
                Region::SidebarRow { index } => assert_eq!(model.tree.selected, index),
                _ => unreachable!("only list rows are clicked"),
            }
            step
        }
        (7 | 8, Some((x, y, _))) => {
            let kind = [MouseKind::ScrollDown, MouseKind::ScrollUp][dice.below(2)];
            for _ in 0..=dice.below(6) {
                mouse(model, kind, x, y);
            }
            format!("{kind:?} at {x},{y}")
        }
        (9..=12, _) => {
            let direction = [
                Direction::Up,
                Direction::Down,
                Direction::Left,
                Direction::Right,
            ][dice.below(4)];
            for _ in 0..=dice.below(5) {
                key(model, Action::Move(direction));
            }
            format!("keys {direction:?}")
        }
        (13 | 14, _) => {
            let direction = [Direction::Up, Direction::Down][dice.below(2)];
            key(model, Action::MovePage(direction));
            format!("page {direction:?}")
        }
        (15, _) => {
            let action = [Action::MoveBufferStart, Action::MoveBufferEnd][dice.below(2)].clone();
            let step = format!("{action:?}");
            key(model, action);
            step
        }
        (16 | 17, _) => {
            let size = (30 + dice.below(130) as u16, 8 + dice.below(40) as u16);
            send(model, Message::Resized(size.0, size.1));
            format!("size {size:?}")
        }
        (18, _) => {
            let column = dice.below(8);
            model.result_grid.toggle_column(column, 8);
            if !model
                .result_grid
                .visible_columns(8)
                .contains(&model.selected_column)
            {
                model.selected_column = model.result_grid.visible_columns(8)[0];
            }
            format!("hide or show column {column}")
        }
        (19, _) => {
            let grid = &mut model.result_grid;
            match dice.below(5) {
                0 => grid.freeze_first = !grid.freeze_first,
                1 => grid.show_types = !grid.show_types,
                2 => grid.show_quick_stats = !grid.show_quick_stats,
                3 => {
                    let width = 4 + dice.below(MAX_COLUMN_WIDTH);
                    grid.widths.insert(dice.below(8), width);
                }
                _ => grid.note = [None, Some("A note.".into())][dice.below(2)].clone(),
            }
            "a grid setting".into()
        }
        (20, _) => {
            let area = area(model);
            let header = area.positions().find(|at| {
                matches!(
                    region_at(model, area, at.x, at.y),
                    Some(Region::ResultsHeaderCell { .. })
                )
            });
            if let Some(at) = header {
                click(model, at.x, at.y);
            }
            "a sort".into()
        }
        (21, _) => {
            if model.result_filter.is_empty() {
                model.focus = Focus::Results;
                model.result_filtering = true;
                for character in format!("r0{}", dice.below(6)).chars() {
                    key(model, Action::Insert(character));
                }
                key(model, Action::Activate);
            } else {
                model.result_filtering = true;
                key(model, Action::Dismiss);
            }
            format!("the filter {:?}", model.result_filter)
        }
        (22, _) => {
            if dice.below(2) == 0 {
                let rows = 1 + dice.below(80);
                model.last_execution = Some(execution(2, rows, 8));
                model.selected_row = 0;
                model.result_filter.clear();
                format!("a new result of {rows} rows")
            } else {
                send(model, Message::SchemasLoaded(Box::new(Ok(schemas()))));
                "a reload of the tree".into()
            }
        }
        _ => {
            model.focus = [Focus::Objects, Focus::Results, Focus::Editor][dice.below(3)];
            format!("focus {:?}", model.focus)
        }
    }
}

#[test]
fn what_is_drawn_is_what_a_click_takes_after_any_way_of_moving() {
    for seed in 0..6 {
        let mut dice = Dice(seed);
        let mut model = Model::new(200);
        model.size = (120, 36);
        send(&mut model, Message::SchemasLoaded(Box::new(Ok(schemas()))));
        model.last_execution = Some(execution(1, 60, 8));
        model.focus = Focus::Objects;
        for _ in 0..3 {
            key(&mut model, Action::Move(Direction::Right));
            key(&mut model, Action::Move(Direction::Down));
        }
        check(&model, "the start");
        for number in 0..80 {
            let step = random_step(&mut model, &mut dice);
            check(&model, &format!("seed {seed}, step {number}, {step}"));
        }
    }
}

/// The value that leaves the client is the one under the pointer.
#[test]
fn copy_takes_the_value_that_was_clicked_after_scrolling_both_ways() {
    let mut model = Model::new(200);
    model.size = (100, 30);
    model.clipboard_osc52 = true;
    model.last_execution = Some(execution(1, 60, 12));
    model.focus = Focus::Results;
    for _ in 0..30 {
        key(&mut model, Action::Move(Direction::Down));
    }
    for _ in 0..8 {
        key(&mut model, Action::Move(Direction::Right));
    }
    let mut seen = std::collections::BTreeSet::new();
    let area = area(&model);
    for (x, y) in (0..area.height).flat_map(|y| (0..area.width).map(move |x| (x, y))) {
        let Some(Region::ResultsCell { row, column }) = region_at(&model, area, x, y) else {
            continue;
        };
        if !seen.insert((row, column)) {
            continue;
        }
        let mut model = model.clone();
        click(&mut model, x, y);
        key(&mut model, Action::CopyValue);
        let effects = update(&mut model, Message::Action(Action::Activate));
        let [Effect::CopyValue { payload }] = effects.as_slice() else {
            panic!("expected one copy: {effects:?}");
        };
        assert!(
            payload
                .clone()
                .into_inner()
                .starts_with(&label(row, column))
        );
    }
    assert!(seen.len() > 20, "{seen:?}");
}
