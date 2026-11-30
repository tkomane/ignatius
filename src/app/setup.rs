//! First-run and re-openable Studio Preference Tuner ("Tune Ignatius").
//!
//! Pure state machine powering the 4-step interactive onboarding & tuning
//! studio (Icons & Symbols, Theme Gallery, Ergonomics, Review & Save).
//! All terminal rendering lives in [`crate::ui::widgets::setup`], while font
//! installation and disk persistence happen via effects in the runtime.

use crate::config::{Density, GlyphMode, ThemeSelection, UiConfig};
use crate::ui::GlyphTier;
use std::path::PathBuf;

/// Steps inside the Studio Preference Tuner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStep {
    /// Step 1: Icon tier visual check + offline Nerd Font Symbols installer.
    Icons,
    /// Step 2: Live-morphing theme gallery.
    Theme,
    /// Step 3: Density, mouse capture, and motion ergonomics.
    Ergonomics,
    /// Step 4: `[ui]` TOML preview, Save & launch, or Skip & write defaults.
    Review,
}

impl SetupStep {
    /// Ordered sequence of steps.
    pub const ALL: [Self; 4] = [Self::Icons, Self::Theme, Self::Ergonomics, Self::Review];

    /// Zero-based step index.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Icons => 0,
            Self::Theme => 1,
            Self::Ergonomics => 2,
            Self::Review => 3,
        }
    }

    /// Short display label used in the step pill rail.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Icons => "Icons",
            Self::Theme => "Theme",
            Self::Ergonomics => "Ergonomics",
            Self::Review => "Save",
        }
    }

    /// Next step, saturating at `Review`.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Icons => Self::Theme,
            Self::Theme => Self::Ergonomics,
            Self::Ergonomics | Self::Review => Self::Review,
        }
    }

    /// Previous step, saturating at `Icons`.
    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Icons | Self::Theme => Self::Icons,
            Self::Ergonomics => Self::Theme,
            Self::Review => Self::Ergonomics,
        }
    }
}

/// Phase of the Studio Tuner modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupPhase {
    /// Actively navigating and tuning the four steps.
    Tuning {
        /// Current step tab.
        step: SetupStep,
        /// Highlighted row within `step`.
        row: usize,
    },
    /// First-run Skip is writing defaults or showing the result of that write.
    SkippedSaved {
        /// Target `config.toml` path written (or attempted).
        path: PathBuf,
        /// Optional non-fatal save error if writing defaults failed.
        error: Option<String>,
    },
}

/// Live state of the bundled offline Nerd Font Symbols installer in Step 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontInstallStatus {
    /// Ready; optionally reports an already-detected font path in user fonts.
    Idle {
        /// Existing regular file found in the user's font folder, if any.
        installed_path: Option<PathBuf>,
    },
    /// Background atomic copy/registration in progress.
    Installing,
    /// Bundled font was installed (or verified present) at `path`.
    Installed {
        /// Destination path written or verified.
        path: PathBuf,
        /// Platform-specific terminal reload tip.
        restart_hint: String,
        /// True when the identical file was already on disk.
        already_present: bool,
    },
    /// Installation failed cleanly with a human diagnostic summary.
    Failed(String),
}

/// Persisted `[ui]` preference patch emitted when saving or skipping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiPreferencesPatch {
    /// Selected glyph tier.
    pub glyphs: GlyphMode,
    /// Selected theme.
    pub theme: ThemeSelection,
    /// Layout density.
    pub density: Density,
    /// Terminal mouse reporting.
    pub mouse: bool,
    /// Reduced motion preference.
    pub reduced_motion: bool,
}

impl UiPreferencesPatch {
    /// Built-in default `[ui]` patch written when skipping first-run setup.
    #[must_use]
    pub fn defaults() -> Self {
        let defaults = UiConfig::default();
        Self {
            glyphs: defaults.glyphs,
            theme: defaults.theme,
            density: defaults.density,
            mouse: defaults.mouse,
            reduced_motion: defaults.reduced_motion,
        }
    }

    /// Applies this patch onto a configuration's `[ui]` section while keeping
    /// color, color-depth, completion, profiles, keys, auth, and custom theme.
    pub fn apply_to(&self, ui: &mut UiConfig) {
        ui.glyphs = self.glyphs;
        ui.theme = self.theme;
        ui.density = self.density;
        ui.mouse = self.mouse;
        ui.reduced_motion = self.reduced_motion;
    }
}

/// Pre-tuner presentation snapshot restored if an existing config is cancelled.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupSnapshot {
    /// Configured glyph mode prior to opening.
    pub glyph_mode: GlyphMode,
    /// Rendered glyphs prior to opening.
    pub glyphs: crate::ui::Glyphs,
    /// Configured theme selection prior to opening.
    pub theme_selection: ThemeSelection,
    /// Resolved theme prior to opening.
    pub theme: crate::ui::theme::Theme,
    /// Configured density prior to opening.
    pub density: Density,
    /// Configured mouse reporting flag prior to opening.
    pub mouse: bool,
    /// Configured reduced-motion flag prior to opening.
    pub reduced_motion: bool,
}

/// Complete state of the Studio Preference Tuner overlay.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupState {
    /// True when launched because no `config.toml` existed yet (`ConfigSource::Defaults`).
    pub first_run: bool,
    /// Current screen phase (tuning steps vs first-run skip confirmation).
    pub phase: SetupPhase,
    /// Target `config.toml` path.
    pub config_path: PathBuf,
    /// Whether `auto` glyphs resolve to Unicode (`true`) or ASCII (`false`).
    pub unicode_capable: bool,
    /// Whether `[theme]` custom definition is available in the catalog.
    pub has_custom_theme: bool,
    /// Staged icon mode.
    pub glyph_mode: GlyphMode,
    /// Staged theme selection.
    pub theme: ThemeSelection,
    /// Staged density.
    pub density: Density,
    /// Staged mouse capture toggle.
    pub mouse: bool,
    /// Staged reduced-motion toggle.
    pub reduced_motion: bool,
    /// Offline Nerd Font installer status.
    pub font_install: FontInstallStatus,
    /// True while saving preferences on disk.
    pub saving: bool,
    /// Non-fatal error while trying to save in Step 4.
    pub save_error: Option<String>,
    /// Snapshot captured when the tuner opened so re-open cancel restores cleanly.
    pub snapshot: SetupSnapshot,
}

impl SetupState {
    /// Builds initial state from the active workbench settings and snapshot.
    #[must_use]
    pub fn new(
        first_run: bool,
        config_path: PathBuf,
        unicode_capable: bool,
        has_custom_theme: bool,
        detected_font: Option<PathBuf>,
        snapshot: SetupSnapshot,
    ) -> Self {
        let initial_step = SetupStep::Icons;
        let initial_row = match snapshot.glyph_mode {
            GlyphMode::NerdFont => 0,
            GlyphMode::Auto | GlyphMode::Unicode => 1,
            GlyphMode::Ascii => 2,
        };
        Self {
            first_run,
            phase: SetupPhase::Tuning {
                step: initial_step,
                row: initial_row,
            },
            config_path,
            unicode_capable,
            has_custom_theme,
            glyph_mode: snapshot.glyph_mode,
            theme: snapshot.theme_selection,
            density: snapshot.density,
            mouse: snapshot.mouse,
            reduced_motion: snapshot.reduced_motion,
            font_install: FontInstallStatus::Idle {
                installed_path: detected_font,
            },
            saving: false,
            save_error: None,
            snapshot,
        }
    }

    /// Available theme choices in showcase order (`Atelier` first as default).
    #[must_use]
    pub fn theme_options(&self) -> Vec<ThemeSelection> {
        let mut options = vec![
            ThemeSelection::Atelier,
            ThemeSelection::Paper,
            ThemeSelection::Material,
            ThemeSelection::FieldIndustrial,
            ThemeSelection::Dark,
            ThemeSelection::Light,
            ThemeSelection::HighContrast,
            ThemeSelection::Auto,
        ];
        if self.has_custom_theme {
            options.push(ThemeSelection::Custom);
        }
        options
    }

    /// Number of interactive rows in `step`.
    #[must_use]
    pub fn row_count(&self, step: SetupStep) -> usize {
        match step {
            SetupStep::Icons => 4,
            SetupStep::Theme => self.theme_options().len(),
            SetupStep::Ergonomics => 3,
            SetupStep::Review => 2,
        }
    }

    /// Default highlighted row when switching into `step`.
    #[must_use]
    pub fn initial_row_for(&self, step: SetupStep) -> usize {
        match step {
            SetupStep::Icons => match self.glyph_mode {
                GlyphMode::NerdFont => 0,
                GlyphMode::Auto | GlyphMode::Unicode => 1,
                GlyphMode::Ascii => 2,
            },
            SetupStep::Theme => self
                .theme_options()
                .iter()
                .position(|candidate| *candidate == self.theme)
                .unwrap_or(0),
            SetupStep::Ergonomics | SetupStep::Review => 0,
        }
    }

    /// Transitions to `step`, synchronizing the focused row cleanly.
    pub fn go_to_step(&mut self, step: SetupStep) {
        let row = self.initial_row_for(step);
        self.save_error = None;
        self.phase = SetupPhase::Tuning { step, row };
    }

    /// Effective glyph tier produced by the staged `glyph_mode`.
    #[must_use]
    pub const fn resolved_glyph_tier(&self) -> GlyphTier {
        match self.glyph_mode {
            GlyphMode::Auto => {
                if self.unicode_capable {
                    GlyphTier::Unicode
                } else {
                    GlyphTier::Ascii
                }
            }
            GlyphMode::Unicode => GlyphTier::Unicode,
            GlyphMode::Ascii => GlyphTier::Ascii,
            GlyphMode::NerdFont => GlyphTier::Nerd,
        }
    }

    /// Builds the persistence patch for the current staged values.
    #[must_use]
    pub const fn patch(&self) -> UiPreferencesPatch {
        UiPreferencesPatch {
            glyphs: self.glyph_mode,
            theme: self.theme,
            density: self.density,
            mouse: self.mouse,
            reduced_motion: self.reduced_motion,
        }
    }

    /// TOML `[ui]` snippet displayed in Step 4 (Review & Save).
    #[must_use]
    pub fn toml_preview(&self) -> Vec<String> {
        vec![
            "[ui]".to_owned(),
            format!("theme = \"{}\"", theme_selection_label(self.theme)),
            format!("glyphs = \"{}\"", glyph_mode_label(self.glyph_mode)),
            format!("density = \"{}\"", density_label(self.density)),
            format!("mouse = {}", self.mouse),
            format!("reduced-motion = {}", self.reduced_motion),
        ]
    }
}

/// Canonical kebab-case name for a [`ThemeSelection`].
#[must_use]
pub const fn theme_selection_label(selection: ThemeSelection) -> &'static str {
    match selection {
        ThemeSelection::Atelier => "atelier",
        ThemeSelection::Paper => "paper",
        ThemeSelection::Material => "material",
        ThemeSelection::FieldIndustrial => "field-industrial",
        ThemeSelection::Dark => "dark",
        ThemeSelection::Light => "light",
        ThemeSelection::HighContrast => "high-contrast",
        ThemeSelection::Custom => "custom",
        ThemeSelection::Auto => "auto",
    }
}

/// Short editorial description for a [`ThemeSelection`] shown in Step 2.
#[must_use]
pub const fn theme_selection_description(
    selection: ThemeSelection,
) -> (&'static str, &'static str) {
    match selection {
        ThemeSelection::Atelier => (
            "Atelier (Default)",
            "Warm obsidian espresso surfaces with terracotta, gold, and slate accents.",
        ),
        ThemeSelection::Paper => (
            "Paper",
            "Warm archival rag-paper light surfaces with Sienna and Prussian ink accents.",
        ),
        ThemeSelection::Material => (
            "Material",
            "Balanced Material Design 3 tonal dark slate with blue, cyan, and sage accents.",
        ),
        ThemeSelection::FieldIndustrial => (
            "Field Industrial",
            "Matte anodized slate with crisp signal orange and phosphor amber accents.",
        ),
        ThemeSelection::Dark => (
            "Dark",
            "Cool high-clarity dark surface calibrated for long SQL sessions.",
        ),
        ThemeSelection::Light => (
            "Light",
            "Daylight neutral surface designed for bright rooms.",
        ),
        ThemeSelection::HighContrast => (
            "High Contrast",
            "WCAG AAA 7:1+ ink separation for maximum readability.",
        ),
        ThemeSelection::Auto => (
            "Auto (Terminal)",
            "Probes terminal background luminance via OSC 11 on startup.",
        ),
        ThemeSelection::Custom => (
            "Custom",
            "Uses your validated [theme] overrides from config.toml.",
        ),
    }
}

/// Canonical kebab-case name for a [`GlyphMode`].
#[must_use]
pub const fn glyph_mode_label(mode: GlyphMode) -> &'static str {
    match mode {
        GlyphMode::Auto => "auto",
        GlyphMode::Unicode => "unicode",
        GlyphMode::Ascii => "ascii",
        GlyphMode::NerdFont => "nerd-font",
    }
}

/// Canonical kebab-case name for a [`Density`].
#[must_use]
pub const fn density_label(density: Density) -> &'static str {
    match density {
        Density::Comfortable => "comfortable",
        Density::Compact => "compact",
    }
}

#[cfg(test)]
mod tests;
