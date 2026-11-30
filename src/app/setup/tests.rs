use super::*;
use crate::ui::Glyphs;
use crate::ui::theme::{ColorDepth, Theme};

fn sample_snapshot() -> SetupSnapshot {
    SetupSnapshot {
        glyph_mode: GlyphMode::Auto,
        glyphs: Glyphs::new(GlyphTier::Unicode),
        theme_selection: ThemeSelection::Atelier,
        theme: Theme::new(crate::config::ThemeChoice::Atelier, true),
        density: Density::Comfortable,
        mouse: true,
        reduced_motion: false,
    }
}

#[test]
fn atelier_is_first_in_theme_gallery_and_custom_tracks_flag() {
    let without_custom = SetupState::new(
        true,
        PathBuf::from("/tmp/config.toml"),
        true,
        false,
        None,
        sample_snapshot(),
    );
    let options = without_custom.theme_options();
    assert_eq!(options[0], ThemeSelection::Atelier);
    assert!(!options.contains(&ThemeSelection::Custom));
    assert_eq!(options.len(), 8);

    let with_custom = SetupState::new(
        false,
        PathBuf::from("/tmp/config.toml"),
        true,
        true,
        None,
        sample_snapshot(),
    );
    assert!(
        with_custom
            .theme_options()
            .contains(&ThemeSelection::Custom)
    );
    assert_eq!(with_custom.theme_options().len(), 9);
}

#[test]
fn step_transitions_and_toml_preview_reflect_staged_values() {
    let mut state = SetupState::new(
        true,
        PathBuf::from("/tmp/config.toml"),
        true,
        false,
        None,
        sample_snapshot(),
    );
    assert_eq!(state.resolved_glyph_tier(), GlyphTier::Unicode);
    state.glyph_mode = GlyphMode::NerdFont;
    assert_eq!(state.resolved_glyph_tier(), GlyphTier::Nerd);

    state.theme = ThemeSelection::Paper;
    state.density = Density::Compact;
    state.mouse = false;
    state.reduced_motion = true;
    assert_eq!(
        state.toml_preview(),
        vec![
            "[ui]",
            "theme = \"paper\"",
            "glyphs = \"nerd-font\"",
            "density = \"compact\"",
            "mouse = false",
            "reduced-motion = true",
        ]
    );

    state.go_to_step(SetupStep::Theme);
    assert_eq!(
        state.phase,
        SetupPhase::Tuning {
            step: SetupStep::Theme,
            row: 1
        }
    );
    assert_eq!(SetupStep::Icons.prev(), SetupStep::Icons);
    assert_eq!(SetupStep::Icons.next(), SetupStep::Theme);
    assert_eq!(SetupStep::Review.next(), SetupStep::Review);

    // Ensure ColorDepth stays import-used for future expansion and defaults match.
    let _ = ColorDepth::TrueColor;
    let defaults = UiPreferencesPatch::defaults();
    assert_eq!(defaults.theme, ThemeSelection::Atelier);
    assert_eq!(defaults.glyphs, GlyphMode::Auto);
    assert_eq!(defaults.density, Density::Comfortable);
    assert!(defaults.mouse);
    assert!(!defaults.reduced_motion);
}
