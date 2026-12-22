//! Choosing a theme: every built-in palette previewed from the command
//! palette, then a few of them applied to the whole workbench.

use super::MotionSequence;
use super::tour::Tour;

pub(super) fn sequences() -> Vec<MotionSequence> {
    vec![theme_picker()]
}

fn theme_picker() -> MotionSequence {
    let mut model = Tour::workbench(false);
    super::enable_showcase_tabs(&mut model);
    let mut tour = Tour::new(
        "theme-picker",
        "atelier",
        "Choosing a theme",
        "Every theme previewed live in the command palette, then applied to the workbench",
        model,
    );
    tour.hold(900);

    tour.press("ctrl+p");
    tour.hold(350);
    tour.type_text("theme:", 60);
    tour.expect("7 matches");

    // Walk every theme. The palette opens on its first match.
    let names = palette_labels(&tour);
    assert_eq!(names.len(), 7, "{names:?}");
    tour.hold(650);
    for name in &names[1..] {
        tour.press("down");
        tour.expect(name);
        tour.hold(650);
        if name == "Theme: paper" {
            tour.poster();
        }
    }

    // Back up to paper and apply it: the panes sweep to the new palette.
    // Then a dark one, and home again, so the loop closes where it opened.
    apply(&mut tour, "Theme: paper", 1_300);
    reopen_and_apply(&mut tour, "field", "field-industrial", 1_300);
    reopen_and_apply(&mut tour, "atelier", "atelier", 1_100);
    tour.finish()
}

fn palette_labels(tour: &Tour) -> Vec<String> {
    let palette = tour.model.palette.as_ref().expect("the palette is open");
    palette
        .matches()
        .iter()
        .map(|entry| entry.label.to_string())
        .collect()
}

/// Moves the selection to `label` and presses Enter.
fn apply(tour: &mut Tour, label: &str, hold: u32) {
    let target = palette_labels(tour)
        .iter()
        .position(|entry| entry == label)
        .unwrap_or_else(|| panic!("{label} is listed"));
    loop {
        let selected = tour.model.palette.as_ref().expect("open").selected;
        if selected == target {
            break;
        }
        tour.press(if selected < target { "down" } else { "up" });
        tour.hold(130);
    }
    tour.press("enter");
    assert!(tour.model.motion().theme_curtain().is_some(), "{label}");
    assert!(tour.animate() >= 8, "{label} sweeps");
    tour.hold(hold);
}

/// Opens the palette again, types enough of the name to find it, and applies.
fn reopen_and_apply(tour: &mut Tour, typed: &str, theme: &str, hold: u32) {
    tour.press("ctrl+p");
    tour.hold(200);
    tour.type_text(typed, 60);
    tour.hold(400);
    apply(tour, &format!("Theme: {theme}"), hold);
}
