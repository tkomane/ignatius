use super::ListWindow;
use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
use crate::app::model::{Focus, Model};
use crate::app::tree::MetadataPayload;
use crate::app::{Action, Direction, Effect, Message, update};
use crate::postgres::metadata::{ObjectKind, ObjectSummary, SchemaSummary};
use crate::query::result::{
    Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult, TransactionState,
};
use crate::query::value::Cell;
use crate::ui::keymap::Keymap;
use crate::ui::widgets::{Region, region_at};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::collections::BTreeMap;
use std::time::Duration;

/// The rows as a person sees them, one string per screen line.
fn screen(model: &Model) -> Vec<String> {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let mut buf = Buffer::empty(area);
    crate::ui::layout::render(model, &Keymap::new(), area, &mut buf);
    buf.content
        .chunks(usize::from(area.width))
        .map(|line| line.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

/// Every place on the screen where a list row starts with one of `labels`.
fn drawn(model: &Model, labels: &[String]) -> Vec<(u16, u16, String)> {
    let mut found = Vec::new();
    for (y, line) in screen(model).iter().enumerate() {
        for label in labels {
            if let Some(byte) = line.find(label.as_str()) {
                let x = line[..byte].chars().count();
                found.push((x as u16, y as u16, label.clone()));
            }
        }
    }
    found
}

fn mouse(model: &mut Model, kind: MouseKind, x: u16, y: u16) {
    update(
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

fn key(model: &mut Model, action: Action) {
    update(model, Message::Action(action));
}

/// A result of `rows` rows, with values such as `r07c1`.
fn with_result(rows: usize, columns: usize) -> Model {
    let mut set = ResultSet::new(
        (0..columns)
            .map(|column| format!("column_{column}"))
            .collect(),
        rows,
    );
    for row in 0..rows {
        assert!(
            set.push(
                (0..columns)
                    .map(|column| Cell::Text(format!("r{row:02}c{column}")))
                    .collect()
            )
        );
    }
    let mut model = Model::new(100);
    model.size = (120, 36);
    model.focus = Focus::Results;
    model.last_execution = Some(Execution {
        notice_report: NoticeReport::default(),
        job: JobId(1),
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
    });
    model
}

/// An open schema with `count` tables named `table_00` and on.
fn with_tables(count: usize) -> Model {
    let mut model = Model::new(100);
    model.size = (120, 36);
    model.focus = Focus::Objects;
    model.tree.set_schemas(vec![SchemaSummary {
        name: "public".into(),
        usable: true,
        counts: BTreeMap::from([(ObjectKind::Table, count as i64)]),
    }]);
    key(&mut model, Action::Move(Direction::Right));
    key(&mut model, Action::Move(Direction::Down));
    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    let Effect::LoadMetadata { request, path, .. } = &effects[0] else {
        panic!("expected a load");
    };
    update(
        &mut model,
        Message::MetadataLoaded {
            request: *request,
            path: path.clone(),
            payload: Box::new(Ok(MetadataPayload::Objects(
                (0..count)
                    .map(|index| ObjectSummary {
                        kind: ObjectKind::Table,
                        schema: "public".into(),
                        name: format!("table_{index:02}"),
                        readable: true,
                        detail: None,
                    })
                    .collect(),
            ))),
        },
    );
    model
}

fn labels(count: usize, name: impl Fn(usize) -> String) -> Vec<String> {
    (0..count).map(name).collect()
}

#[test]
fn a_double_click_opens_the_result_row_it_was_made_on_after_scrolling() {
    let mut model = with_result(60, 2);
    let rows = labels(60, |row| format!("r{row:02}c0"));
    let (x, y, _) = drawn(&model, &rows)[0].clone();
    for _ in 0..9 {
        mouse(&mut model, MouseKind::ScrollDown, x, y);
    }
    let before = drawn(&model, &rows);
    assert!(before.len() > 5);
    assert_ne!(before[0].2, "r00c0", "the list has scrolled");

    for (x, y, label) in &before {
        let mut model = model.clone();
        click(&mut model, *x, *y);
        assert_eq!(drawn(&model, &rows), before, "a click on {label} scrolled");
        let row = model.selected_source_row().expect("a selected row");
        assert_eq!(rows[row], *label);

        click(&mut model, *x, *y);
        assert!(model.inspector.is_some(), "{label} did not open");
        assert_eq!(model.selected_source_row(), Some(row));
    }
}

#[test]
fn a_double_click_opens_the_result_cell_it_was_made_on_after_scrolling_sideways() {
    for freeze_first in [false, true] {
        let mut model = with_result(3, 12);
        model.result_grid.freeze_first = freeze_first;
        for _ in 0..9 {
            key(&mut model, Action::Move(Direction::Right));
        }
        let cells = labels(12, |column| format!("r01c{column}"));
        let cells: Vec<String> = cells.into_iter().map(|cell| format!("{cell} ")).collect();
        let before = drawn(&model, &cells);
        assert!(before.len() > 3);
        assert!(
            !before.iter().any(|(_, _, cell)| cell == "r01c1 "),
            "the columns have scrolled"
        );

        for (x, y, cell) in &before {
            let mut model = model.clone();
            click(&mut model, *x, *y);
            assert_eq!(drawn(&model, &cells), before, "a click on {cell} scrolled");
            assert_eq!(cells[model.selected_column], *cell);
            click(&mut model, *x, *y);
            assert!(model.inspector.is_some(), "{cell} did not open");
            assert_eq!(cells[model.selected_column], *cell);
        }
    }
}

#[test]
fn a_double_click_takes_the_table_it_was_made_on_after_scrolling() {
    let mut model = with_tables(45);
    let tables = labels(45, |index| format!("table_{index:02}"));
    let (x, y, _) = drawn(&model, &tables)[0].clone();
    for _ in 0..13 {
        mouse(&mut model, MouseKind::ScrollDown, x, y);
    }
    let before = drawn(&model, &tables);
    assert!(before.len() > 5);
    assert_ne!(before[0].2, "table_00", "the tree has scrolled");

    for (x, y, table) in &before {
        let mut model = model.clone();
        click(&mut model, *x, *y);
        assert_eq!(
            drawn(&model, &tables),
            before,
            "a click on {table} scrolled"
        );
        assert_eq!(&model.tree.selected_row().expect("a row").label, table);
        click(&mut model, *x, *y);
        assert_eq!(model.editor.text(), format!("\"public\".\"{table}\""));
    }
}

/// Where each list row on screen can be clicked, with its position in the list.
fn row_places(model: &Model) -> Vec<(u16, u16, usize)> {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    // The first cell of a row in the 120 columns that these tests use.
    let x = if model.focus == Focus::Objects { 1 } else { 45 };
    (0..area.height)
        .filter_map(|y| match region_at(model, area, x, y) {
            Some(Region::ResultsCell { row, .. }) => Some((x, y, row)),
            Some(Region::SidebarRow { index }) => Some((x, y, index)),
            _ => None,
        })
        .collect()
}

/// The list rows on screen, by their position in the list.
fn visible(model: &Model) -> Vec<usize> {
    row_places(model).into_iter().map(|place| place.2).collect()
}

/// A thousand mixed inputs. The selected row stays on screen after each of
/// them, the list never ends in empty lines while rows above are hidden, a
/// click moves nothing and an arrow key moves the list by one row at most.
#[test]
fn every_way_of_moving_keeps_the_selected_row_on_screen() {
    for (mut model, count) in [(with_result(60, 2), 60), (with_tables(45), 48)] {
        assert!(visible(&model).len() < count, "the list has to scroll");
        let focus = model.focus;
        let mut seed = 7_u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % below
        };
        for step in 0..500 {
            let before = visible(&model);
            let places = row_places(&model);
            let (x, first_y, _) = places[0];
            // The number is how far the first visible row may move.
            let allowed = match random(12) {
                0..=2 => {
                    let (x, y, _) = places[random(places.len())];
                    mouse(&mut model, MouseKind::Down(MouseButton::Left), x, y);
                    // Two of these are not a double click.
                    model.mouse.last_click = None;
                    0
                }
                3 | 4 => {
                    key(&mut model, Action::Move(Direction::Down));
                    1
                }
                5 | 6 => {
                    key(&mut model, Action::Move(Direction::Up));
                    1
                }
                7 => {
                    mouse(&mut model, MouseKind::ScrollDown, x, first_y);
                    3
                }
                8 => {
                    mouse(&mut model, MouseKind::ScrollUp, x, first_y);
                    3
                }
                9 => {
                    let direction = [Direction::Up, Direction::Down][random(2)];
                    key(&mut model, Action::MovePage(direction));
                    before.len()
                }
                10 => {
                    key(
                        &mut model,
                        [Action::MoveBufferStart, Action::MoveBufferEnd][random(2)].clone(),
                    );
                    count
                }
                _ => {
                    let height = 24 + random(20) as u16;
                    update(&mut model, Message::Resized(120, height));
                    count
                }
            };
            model.focus = focus;
            let after = visible(&model);
            let selected = if focus == Focus::Objects {
                model.tree.selected
            } else {
                model.selected_row
            };
            assert!(
                after.contains(&selected),
                "step {step}: row {selected} is not among {after:?}"
            );
            assert!(
                after[0].abs_diff(before[0]) <= allowed,
                "step {step}: from {before:?} to {after:?}"
            );
            assert!(
                after[0] == 0 || after[after.len() - 1] < count,
                "step {step}: {after:?}"
            );
            let rows_that_fit = if focus == Focus::Objects {
                crate::ui::layout::objects_page(&model)
            } else {
                crate::ui::layout::results_page(&model)
            };
            assert_eq!(after.len(), rows_that_fit.min(count), "step {step}");
        }
    }
}

#[test]
fn a_sort_and_a_filter_start_from_what_is_on_screen_not_from_the_last_click() {
    let mut model = with_result(60, 2);
    key(&mut model, Action::MoveBufferEnd);
    let rows = labels(60, |row| format!("r{row:02}c0"));
    let (x, y, _) = drawn(&model, &rows)[3].clone();
    click(&mut model, x, y);
    let selected = model.selected_source_row();

    model.result_grid.toggle_sort(0);
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let header = screen(&model)
        .iter()
        .position(|line| line.contains("column_0") && line.contains("column_1"))
        .expect("the column names") as u16;
    assert!(matches!(
        region_at(&model, area, x, header),
        Some(Region::ResultsHeaderCell { column: 0 })
    ));
    click(&mut model, x, header);
    assert_eq!(model.selected_source_row(), selected);
    assert!(visible(&model).contains(&model.selected_row));

    model.result_filtering = true;
    for ch in "r0".chars() {
        key(&mut model, Action::Insert(ch));
    }
    key(&mut model, Action::Activate);
    assert_eq!(visible(&model)[0], 0, "the first match is on screen");
    key(&mut model, Action::Move(Direction::Down));
    assert_eq!((visible(&model)[0], model.selected_row), (0, 1));
}

#[test]
fn a_new_result_starts_at_its_first_row() {
    let mut model = with_result(60, 2);
    key(&mut model, Action::MoveBufferEnd);
    let rows = labels(60, |row| format!("r{row:02}c0"));
    let (x, y, _) = drawn(&model, &rows)[0].clone();
    click(&mut model, x, y);
    assert_ne!(visible(&model)[0], 0);

    model.last_execution = with_result(60, 2).last_execution;
    model.selected_row = 0;
    assert_eq!(visible(&model)[0], 0);
    key(&mut model, Action::Move(Direction::Down));
    assert_eq!((visible(&model)[0], model.selected_row), (0, 1));
}

#[test]
fn a_list_without_a_click_follows_the_selection() {
    let window = ListWindow::default();
    assert_eq!(window.start(0, 0, 10), 0);
    assert_eq!(window.start(4, 60, 10), 0);
    assert_eq!(window.start(9, 60, 10), 0);
    assert_eq!(window.start(10, 60, 10), 1);
    assert_eq!(window.start(59, 60, 10), 50);
    assert_eq!(
        window.start(3, 60, 0),
        3,
        "a list with no room does not panic"
    );
    assert_eq!(
        window.start(99, 5, 10),
        0,
        "a selection past the end is clamped"
    );
}
