use super::*;

const READABLE: f64 = 4.5;
const HIGH_CONTRAST_MINIMUM: f64 = 7.0;

fn themes() -> [Theme; 7] {
    [
        Theme::new(ThemeChoice::Dark, true),
        Theme::new(ThemeChoice::Light, true),
        Theme::new(ThemeChoice::HighContrast, true),
        Theme::new(ThemeChoice::FieldIndustrial, true),
        Theme::new(ThemeChoice::Material, true),
        Theme::new(ThemeChoice::Atelier, true),
        Theme::new(ThemeChoice::Paper, true),
    ]
}

/// The four painted backgrounds: base, stripe, pane and overlay. Text and
/// semantic colours have to stay readable on every one of them.
fn surfaces(theme: &Theme) -> [Rgb; 4] {
    [
        theme.rgb(Token::Surface),
        theme.rgb(Token::SurfaceAlt),
        theme.rgb(Token::SurfacePane),
        theme.rgb(Token::SurfaceOverlay),
    ]
}

const SURFACE_TOKENS: [Token; 4] = [
    Token::Surface,
    Token::SurfaceAlt,
    Token::SurfacePane,
    Token::SurfaceOverlay,
];

#[test]
fn every_theme_defines_every_token() {
    for theme in themes() {
        for token in Token::ALL {
            let rgb = theme.rgb(*token);
            // A surface token resolving to another surface would collapse an
            // elevation level; the other tokens must never equal the base.
            if !SURFACE_TOKENS.contains(token) {
                assert_ne!(
                    rgb,
                    theme.background(),
                    "{:?}/{token:?} is invisible against its own background",
                    theme.selection()
                );
            }
        }
    }
}

#[test]
fn primary_text_is_readable_on_its_surface() {
    for theme in themes() {
        for surface in surfaces(&theme) {
            let ratio = theme.rgb(Token::Text).contrast(surface);
            assert!(
                ratio >= READABLE,
                "{:?}: text contrast {ratio:.2} is below {READABLE}",
                theme.selection()
            );
        }
    }
}

#[test]
fn semantic_states_stay_legible_on_their_surface() {
    for theme in themes() {
        let threshold = if theme.selection() == ThemeSelection::HighContrast {
            HIGH_CONTRAST_MINIMUM
        } else {
            READABLE
        };
        for surface in surfaces(&theme) {
            for token in Token::ALL {
                if SURFACE_TOKENS.contains(token) || *token == Token::Border {
                    continue;
                }
                let ratio = theme.rgb(*token).contrast(surface);
                assert!(
                    ratio >= threshold,
                    "{:?}/{token:?} contrast {ratio:.2} is below {threshold}",
                    theme.selection()
                );
            }
        }
    }
}

#[test]
fn text_stays_readable_on_a_striped_row() {
    // Striping alternates the background, so every contrast guarantee has to
    // hold against the alternate surface as well as the main one.
    for theme in themes() {
        let stripe = theme.rgb(Token::SurfaceAlt);
        assert!(
            theme.rgb(Token::Text).contrast(stripe) >= READABLE,
            "{:?}: text on a striped row is {:.2}",
            theme.selection(),
            theme.rgb(Token::Text).contrast(stripe)
        );
        for token in [
            Token::Muted,
            Token::NullValue,
            Token::Danger,
            Token::Success,
        ] {
            assert!(
                theme.rgb(token).contrast(stripe) >= READABLE,
                "{:?}/{token:?} on a striped row is {:.2}",
                theme.selection(),
                theme.rgb(token).contrast(stripe)
            );
        }
    }
}

#[test]
fn a_capsule_is_legible_and_falls_back_to_reversed_text() {
    for theme in themes() {
        let style = theme.capsule(Token::EnvironmentProduction);
        assert!(
            style.bg.is_some(),
            "{:?}: a capsule needs a fill",
            theme.selection()
        );
        assert!(style.fg.is_some());
        // The pair is token against surface, which the palette tests already
        // hold to a threshold; assert it here so the capsule cannot drift.
        let ratio = theme
            .rgb(Token::EnvironmentProduction)
            .contrast(theme.rgb(Token::Surface));
        assert!(
            ratio >= READABLE,
            "{:?}: capsule contrast {ratio:.2}",
            theme.selection()
        );
    }
    let plain = Theme::new(ThemeChoice::Dark, false);
    assert!(plain.capsule(Token::EnvironmentProduction).bg.is_none());
    assert!(
        plain
            .capsule(Token::EnvironmentProduction)
            .add_modifier
            .contains(Modifier::REVERSED),
        "without colour a capsule must still stand out"
    );
    assert!(
        plain.stripe().bg.is_none(),
        "striping is dropped, not faked"
    );
}

#[test]
fn the_high_contrast_theme_actually_earns_its_name() {
    let theme = Theme::new(ThemeChoice::HighContrast, true);
    for surface in surfaces(&theme) {
        for token in Token::ALL {
            if SURFACE_TOKENS.contains(token) {
                continue;
            }
            let ratio = theme.rgb(*token).contrast(surface);
            assert!(
                ratio >= HIGH_CONTRAST_MINIMUM,
                "{token:?} contrast {ratio:.2} is below {HIGH_CONTRAST_MINIMUM}"
            );
        }
    }
}

#[test]
fn the_light_theme_is_light_and_the_dark_theme_is_dark() {
    assert!(
        Theme::new(ThemeChoice::Light, true)
            .background()
            .luminance()
            > 0.7
    );
    assert!(Theme::new(ThemeChoice::Dark, true).background().luminance() < 0.05);
}

#[test]
fn disabling_colour_emits_no_colour_but_keeps_emphasis() {
    let theme = Theme::new(ThemeChoice::Dark, false);
    for token in Token::ALL {
        let style = theme.style(*token);
        assert!(style.fg.is_none(), "{token:?} emitted a foreground colour");
        assert!(style.bg.is_none(), "{token:?} emitted a background colour");
    }
    assert!(
        theme
            .style(Token::Focus)
            .add_modifier
            .contains(Modifier::BOLD),
        "focus must stay visible without colour"
    );
    assert!(
        theme
            .style(Token::Selection)
            .add_modifier
            .contains(Modifier::REVERSED),
        "selection must stay visible without colour"
    );
}

#[test]
fn contrast_maths_matches_known_values() {
    // Black on white is the WCAG maximum of 21:1.
    let ratio = Rgb(0, 0, 0).contrast(Rgb(255, 255, 255));
    assert!((ratio - 21.0).abs() < 0.01, "{ratio}");
    // A colour against itself is 1:1.
    assert!((Rgb(18, 21, 26).contrast(Rgb(18, 21, 26)) - 1.0).abs() < f64::EPSILON);
}

// ---- Colour depth: the quantizer ----------------------------------------

#[test]
fn the_depth_defaults_to_truecolor_and_the_builder_narrows_it() {
    assert_eq!(
        Theme::new(ThemeChoice::Dark, true).depth,
        ColorDepth::TrueColor
    );
    assert_eq!(
        Theme::new(ThemeChoice::Dark, true)
            .with_depth(ColorDepth::Basic16)
            .depth,
        ColorDepth::Basic16
    );
}

#[test]
fn quantizer_hits_exact_cube_candidates() {
    assert_eq!(quantize_256(Rgb(0, 0, 0)), 16);
    assert_eq!(quantize_256(Rgb(255, 255, 255)), 231);
    assert_eq!(quantize_256(Rgb(255, 0, 0)), 16 + 36 * 5);
    assert_eq!(quantize_256(Rgb(0, 95, 0)), 16 + 6);
}

#[test]
fn quantizer_hits_the_grey_ramp_when_that_is_nearest() {
    // 128 is an exact grey-ramp value: 8 + 12 * 10, index 232 + 12.
    assert_eq!(quantize_256(Rgb(128, 128, 128)), 244);
    // 100 is closer to the ramp's 98 than to the cube's 95.
    assert_eq!(quantize_256(Rgb(100, 100, 100)), 241);
    assert_eq!(quantize_256(Rgb(230, 233, 239)), 255);
}

#[test]
fn quantizer_ties_resolve_to_the_lower_index() {
    // 235 is exactly between the cube levels 215 (index 160) and 255 (196).
    assert_eq!(quantize_256(Rgb(235, 0, 0)), 160);
    // 13 is exactly between the grey levels 8 (index 232) and 18 (233).
    assert_eq!(quantize_256(Rgb(13, 13, 13)), 232);
    // 4 is closer to the cube's black (16) than to the nearest grey (232).
    assert_eq!(quantize_256(Rgb(4, 4, 4)), 16);
    // 175 is an exact cube level; the grey ramp is further away.
    assert_eq!(quantize_256(Rgb(175, 175, 175)), 16 + 36 * 3 + 6 * 3 + 3);
}

#[test]
fn quantizer_never_produces_a_redefinable_low_index() {
    for r in (0..=255).step_by(17) {
        for g in (0..=255).step_by(17) {
            for b in (0..=255).step_by(17) {
                let index = quantize_256(Rgb(r, g, b));
                assert!(
                    (16..=255).contains(&index),
                    "Rgb({r}, {g}, {b}) produced index {index}"
                );
            }
        }
    }
}

#[test]
fn quantizer_matches_brute_force_reference_bit_for_bit() {
    fn brute_force_quantize_256(rgb: Rgb) -> u8 {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let mut best_index = 16u8;
        let mut best_distance = u32::MAX;
        for (r, level_r) in LEVELS.iter().enumerate() {
            for (g, level_g) in LEVELS.iter().enumerate() {
                for (b, level_b) in LEVELS.iter().enumerate() {
                    let distance = distance_squared(rgb, Rgb(*level_r, *level_g, *level_b));
                    if distance < best_distance {
                        best_distance = distance;
                        best_index = 16 + (r as u8) * 36 + (g as u8) * 6 + (b as u8);
                    }
                }
            }
        }
        for step in 0..24u8 {
            let value = 8 + 10 * step;
            let distance = distance_squared(rgb, Rgb(value, value, value));
            if distance < best_distance {
                best_distance = distance;
                best_index = 232 + step;
            }
        }
        best_index
    }

    // 1. Every critical cube midpoint and endpoint boundary (15^3 = 3,375 triples).
    const CRITICAL: [u8; 15] = [
        0, 4, 13, 47, 48, 95, 115, 116, 155, 156, 195, 196, 235, 236, 255,
    ];
    for r in CRITICAL {
        for g in CRITICAL {
            for b in CRITICAL {
                let rgb = Rgb(r, g, b);
                assert_eq!(
                    quantize_256(rgb),
                    brute_force_quantize_256(rgb),
                    "critical boundary mismatch at {rgb:?}"
                );
            }
        }
    }

    // 2. Every grey-diagonal and near-grey triple across all 256 levels (covers every
    //    exact grey-ramp midpoint sum = 39 + 30*s and sum = 40 + 30*s transition).
    for base in 0..=255i16 {
        for dr in -1..=1i16 {
            for dg in -1..=1i16 {
                for db in -1..=1i16 {
                    let r = (base + dr).clamp(0, 255) as u8;
                    let g = (base + dg).clamp(0, 255) as u8;
                    let b = (base + db).clamp(0, 255) as u8;
                    let rgb = Rgb(r, g, b);
                    assert_eq!(
                        quantize_256(rgb),
                        brute_force_quantize_256(rgb),
                        "near-grey mismatch at {rgb:?}"
                    );
                }
            }
        }
    }

    // 3. Dense 3D sweep across the full RGB cube (stride 11 is coprime with 10, 30, 40).
    for r in (0..=255).step_by(11) {
        for g in (0..=255).step_by(11) {
            for b in (0..=255).step_by(11) {
                let rgb = Rgb(r, g, b);
                assert_eq!(
                    quantize_256(rgb),
                    brute_force_quantize_256(rgb),
                    "dense sweep mismatch at {rgb:?}"
                );
            }
        }
    }

    // 4. Every token in every built-in theme.
    for theme in themes() {
        for &token in Token::ALL {
            let rgb = theme.rgb(token);
            assert_eq!(
                quantize_256(rgb),
                brute_force_quantize_256(rgb),
                "theme token mismatch for {:?}/{token:?} ({rgb:?})",
                theme.selection()
            );
        }
    }

    // 5. Compile-time const evaluation and every exact grey-ramp midpoint sum = 39+30*s / 40+30*s.
    const COMPILED: u8 = quantize_256(Rgb(0x82, 0xaa, 0xff));
    assert_eq!(COMPILED, brute_force_quantize_256(Rgb(0x82, 0xaa, 0xff)));
    for step in 0..23u16 {
        for sum in [39 + 30 * step, 40 + 30 * step] {
            let r = (sum / 3) as u8;
            let g = ((sum - sum / 3) / 2) as u8;
            let b = (sum - r as u16 - g as u16) as u8;
            let rgb = Rgb(r, g, b);
            assert_eq!(
                quantize_256(rgb),
                brute_force_quantize_256(rgb),
                "grey midpoint mismatch for sum={sum} ({rgb:?})"
            );
        }
    }
}

// ---- Colour depth: the fixed 16-colour table -----------------------------

const BLACK: Rgb = Rgb(0, 0, 0);
const WHITE: Rgb = Rgb(255, 255, 255);

/// What a terminal program draws for the 16 basic colours.
struct Palette16 {
    name: &'static str,
    colours: [&'static str; 16],
    /// A foreground of its own, on a dark and on a light background.
    default_ink: (Rgb, Rgb),
}

/// xterm first, because its values are the ones the interface is held to, then
/// GNOME Terminal and the Windows console with their own defaults.
const PALETTES: [Palette16; 3] = [
    Palette16 {
        name: "xterm",
        colours: [
            "#000000", "#CD0000", "#00CD00", "#CDCD00", "#0000EE", "#CD00CD", "#00CDCD", "#E5E5E5",
            "#7F7F7F", "#FF0000", "#00FF00", "#FFFF00", "#5C5CFF", "#FF00FF", "#00FFFF", "#FFFFFF",
        ],
        default_ink: (Rgb(0xe5, 0xe5, 0xe5), BLACK),
    },
    Palette16 {
        name: "GNOME Terminal",
        colours: [
            "#171421", "#C01C28", "#26A269", "#A2734C", "#12488B", "#A347BA", "#2AA1B3", "#D0CFCC",
            "#5E5C64", "#F66151", "#33DA7A", "#E9AD0C", "#2A7BDE", "#C061CB", "#33C7DE", "#FFFFFF",
        ],
        default_ink: (Rgb(0xd0, 0xcf, 0xcc), Rgb(0x17, 0x14, 0x21)),
    },
    Palette16 {
        name: "Windows console",
        colours: [
            "#0C0C0C", "#C50F1F", "#13A10E", "#C19C00", "#0037DA", "#881798", "#3A96DD", "#CCCCCC",
            "#767676", "#E74856", "#16C60C", "#F9F1A5", "#3B78FF", "#B4009E", "#61D6D6", "#F2F2F2",
        ],
        default_ink: (Rgb(0xcc, 0xcc, 0xcc), Rgb(0x0c, 0x0c, 0x0c)),
    },
];

/// The lowest contrast a foreground reaches on a black or a white background.
///
/// Faint text is drawn at two thirds of its colour, as xterm does.
fn worst_contrast_16(palette: &Palette16, foreground: Color, modifiers: Modifier) -> f64 {
    [
        (BLACK, palette.default_ink.0),
        (WHITE, palette.default_ink.1),
    ]
    .into_iter()
    .map(|(background, default_ink)| {
        let mut ink = match foreground {
            Color::Reset => default_ink,
            Color::Indexed(index) => {
                Rgb::from_hex(palette.colours[usize::from(index)]).expect("a palette value")
            }
            other => panic!("{other:?} is not one of the 16 basic colours"),
        };
        if modifiers.contains(Modifier::DIM) {
            let faint = |channel: u8| (u16::from(channel) * 2 / 3) as u8;
            ink = Rgb(faint(ink.0), faint(ink.1), faint(ink.2));
        }
        ink.contrast(background)
    })
    .fold(f64::INFINITY, f64::min)
}

#[test]
fn sixteen_colour_ink_reads_on_black_and_on_white_in_every_theme() {
    for theme in themes() {
        let theme = theme.with_depth(ColorDepth::Basic16);
        for palette in &PALETTES {
            for token in Token::ALL {
                if SURFACE_TOKENS.contains(token) {
                    continue;
                }
                for style in [
                    theme.style(*token),
                    theme.capsule(*token),
                    theme.pill(*token),
                    theme.keycap(*token),
                    theme.recessed_pill(*token),
                    theme.active_tab(*token),
                    theme.on_stripe(*token),
                ] {
                    assert_eq!(style.bg, None, "{token:?} painted a background");
                    let ink = style.fg.unwrap_or(Color::Reset);
                    let ratio = worst_contrast_16(palette, ink, style.add_modifier);
                    let floor = if ink == Color::Reset { READABLE } else { 3.0 };
                    assert!(
                        ratio >= floor,
                        "{:?}/{token:?} is {ratio:.2}:1 with the {} palette",
                        theme.selection(),
                        palette.name
                    );
                }
            }
        }
    }
}

#[test]
fn the_two_sixteen_colour_inks_reach_four_to_one_with_the_xterm_palette() {
    for (index, token) in [(9, Token::Danger), (12, Token::Focus)] {
        assert_eq!(basic_16(token), Color::Indexed(index));
        let ratio = worst_contrast_16(&PALETTES[0], basic_16(token), Modifier::empty());
        // Bright red on white is 3.998:1.
        assert!(ratio >= 3.99, "{token:?} is {ratio:.3}:1");
    }
}

#[test]
fn sixteen_colours_never_tell_a_state_by_colour_alone() {
    let theme = Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::Basic16);
    let plain = theme.style(Token::Text).add_modifier;
    for token in [
        Token::Danger,
        Token::EnvironmentProduction,
        Token::TransactionFailed,
        Token::TransactionActive,
        Token::Warning,
        Token::Focus,
        Token::Header,
        Token::Selection,
        Token::Muted,
        Token::NullValue,
        Token::SyntaxKeyword,
    ] {
        assert_ne!(theme.style(token).add_modifier, plain, "{token:?}");
    }
}

/// Every cell of the drawn workbench, not only the tokens on their own: a
/// widget can put one style over another.
#[test]
fn the_workbench_reads_on_black_and_on_white_at_sixteen_colours() {
    use crate::app::model::{ConnectionState, Model, Presentation};
    use crate::app::{Action, Message, update};
    use crate::connection::Environment;
    use crate::postgres::{SessionInfo, TlsState};
    use crate::ui::glyphs::{GlyphTier, Glyphs};
    use crate::ui::keymap::Keymap;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    const WIDTH: u16 = 120;
    let area = Rect::new(0, 0, WIDTH, 36);
    for theme in themes() {
        let choice = theme.selection();
        let mut model = Model::new(100);
        model.size = (area.width, area.height);
        model.presentation = Presentation::new(
            theme.with_depth(ColorDepth::Basic16),
            Glyphs::new(GlyphTier::Unicode),
            true,
        );
        model.connection = ConnectionState::Connected(Box::new(SessionInfo {
            target: "app@localhost:5432/orders".into(),
            database: "orders".into(),
            user: "app".into(),
            server_version: "18.7".into(),
            backend_pid: "42".into(),
            search_path: "public".into(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Production,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        }));
        model.editor.set_text("DELETE FROM customers");
        let mut guide = model.clone();
        guide.prefix_pending = true;
        update(&mut model, Message::Action(Action::RunStatement));
        assert!(model.pending_run.is_some(), "the client asks first");

        for (model, expected) in [
            (
                &model,
                ["[PROD]", "DELETE FROM customers", "Type the database name"],
            ),
            (
                &guide,
                [
                    "[PROD]",
                    "Format the SQL buffer",
                    "Open the command palette",
                ],
            ),
        ] {
            let mut buf = Buffer::empty(area);
            crate::ui::layout::render(model, &Keymap::new(), area, &mut buf);
            let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
            for words in expected {
                assert!(text.contains(words), "{words}");
            }
            for (position, cell) in buf.content.iter().enumerate() {
                if cell.symbol().trim().is_empty() {
                    continue;
                }
                assert_eq!(cell.bg, Color::Reset);
                let ratio = worst_contrast_16(&PALETTES[0], cell.fg, cell.modifier);
                let (x, y) = buf.pos_of(position);
                assert!(
                    ratio >= 3.0,
                    "{choice:?}: {:?} at {x},{y} is {ratio:.2}:1",
                    cell.symbol()
                );
            }
        }
    }
}

// ---- Colour depth: depth-aware emission ----------------------------------

#[test]
fn truecolor_keeps_rgb_emission() {
    let theme = Theme::new(ThemeChoice::Dark, true);
    for token in Token::ALL {
        let style = theme.style(*token);
        if *token == Token::Selection {
            assert_eq!(style.bg, Some(theme.rgb(Token::Selection).into()));
            assert_eq!(style.fg, Some(theme.rgb(Token::Surface).into()));
        } else {
            assert_eq!(style.fg, Some(theme.rgb(*token).into()), "{token:?}");
            assert!(style.bg.is_none(), "{token:?}");
        }
    }
}

#[test]
fn indexed_256_emits_indexed_colours_from_the_quantizer() {
    let theme = Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::Indexed256);
    assert_eq!(theme.style(Token::Text).fg, Some(Color::Indexed(255)));
    assert_eq!(theme.style(Token::Danger).fg, Some(Color::Indexed(210)));
    let selection = theme.style(Token::Selection);
    assert_eq!(
        selection.bg,
        Some(Color::Indexed(quantize_256(theme.rgb(Token::Selection))))
    );
    assert_eq!(
        selection.fg,
        Some(Color::Indexed(quantize_256(theme.rgb(Token::Surface))))
    );
    assert_eq!(
        theme.surface(Token::SurfacePane).bg,
        Some(Color::Indexed(235))
    );
}

#[test]
fn basic_16_emits_the_table_and_paints_no_surface() {
    for choice in [
        ThemeChoice::Dark,
        ThemeChoice::Light,
        ThemeChoice::HighContrast,
        ThemeChoice::FieldIndustrial,
        ThemeChoice::Material,
        ThemeChoice::Atelier,
        ThemeChoice::Paper,
    ] {
        let theme = Theme::new(choice, true).with_depth(ColorDepth::Basic16);
        for token in Token::ALL {
            let style = theme.style(*token);
            assert!(
                style.bg.is_none(),
                "{choice:?}/{token:?} painted a background"
            );
            if *token == Token::Selection {
                assert!(style.fg.is_none(), "{choice:?}: selection needs reversed");
                assert!(style.add_modifier.contains(Modifier::REVERSED));
            } else {
                assert_eq!(style.fg, Some(basic_16(*token)), "{choice:?}/{token:?}");
            }
        }
        assert!(theme.stripe().bg.is_none(), "{choice:?}: stripe painted");
        assert!(theme.on_stripe(Token::Text).bg.is_none());
        for token in SURFACE_TOKENS {
            assert!(theme.style(token).bg.is_none(), "{choice:?}/{token:?}");
            assert!(theme.surface(token).bg.is_none(), "{choice:?}/{token:?}");
        }
        assert!(
            theme.capsule(Token::EnvironmentProduction).bg.is_none(),
            "{choice:?}: a capsule painted a surface"
        );
        assert!(
            theme
                .capsule(Token::EnvironmentProduction)
                .add_modifier
                .contains(Modifier::REVERSED)
        );
    }
}

#[test]
fn depth_none_emits_no_colour_and_keeps_the_modifier_rules() {
    let theme = Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::None);
    for token in Token::ALL {
        let style = theme.style(*token);
        assert!(style.fg.is_none(), "{token:?} emitted a foreground");
        assert!(style.bg.is_none(), "{token:?} emitted a background");
        assert!(
            theme.color(*token).is_none(),
            "{token:?} converted a colour"
        );
    }
    assert!(
        theme
            .style(Token::Focus)
            .add_modifier
            .contains(Modifier::BOLD)
    );
    assert!(
        theme
            .style(Token::Selection)
            .add_modifier
            .contains(Modifier::REVERSED)
    );
    assert!(theme.stripe().bg.is_none());
    assert!(theme.capsule(Token::Danger).bg.is_none());
    assert!(theme.surface(Token::SurfacePane).bg.is_none());
}

fn manual_text_pair(choice: ThemeChoice, token: Token) {
    let theme = Theme::new(choice, true);
    for background in SURFACE_TOKENS {
        let ratio = theme.rgb(token).contrast(theme.rgb(background));
        assert!(
            ratio >= 4.5,
            "{choice:?}/{token:?} on {background:?}: {ratio:.8}:1, requires 4.5:1"
        );
    }
}

#[test]
fn manual_dark_null_text_clears_four_surfaces() {
    manual_text_pair(ThemeChoice::Dark, Token::NullValue);
}

#[test]
fn manual_dark_comment_text_clears_four_surfaces() {
    manual_text_pair(ThemeChoice::Dark, Token::SyntaxComment);
}

#[test]
fn manual_light_null_text_clears_four_surfaces() {
    manual_text_pair(ThemeChoice::Light, Token::NullValue);
}

#[test]
fn manual_light_comment_text_clears_four_surfaces() {
    manual_text_pair(ThemeChoice::Light, Token::SyntaxComment);
}

#[test]
fn manual_complete_builtin_matrix_clears_the_contract() {
    let mut failures = Vec::new();
    for theme in themes() {
        let threshold = if theme.selection() == ThemeSelection::HighContrast {
            HIGH_CONTRAST_MINIMUM
        } else {
            READABLE
        };
        for token in Token::ALL {
            if SURFACE_TOKENS.contains(token) || *token == Token::Border {
                continue;
            }
            for background in SURFACE_TOKENS {
                let ratio = theme.rgb(*token).contrast(theme.rgb(background));
                if ratio < threshold {
                    failures.push(format!(
                        "{:?}/{token:?}/{background:?} {ratio:.8} < {threshold:.1}",
                        theme.selection()
                    ));
                }
            }
        }
        assert_ne!(theme.rgb(Token::Border), theme.rgb(Token::Surface));
        for fill in [Token::Selection, Token::EnvironmentProduction] {
            let ratio = theme.rgb(Token::Surface).contrast(theme.rgb(fill));
            if ratio < threshold {
                failures.push(format!(
                    "{:?}/Surface/{fill:?} {ratio:.8} < {threshold:.1}",
                    theme.selection()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "resolved matrix failures: {failures:#?}"
    );
}

#[test]
fn banner_anchors_and_ramp_columns_clear_contrast_thresholds() {
    for theme in themes() {
        let (anchor_a, anchor_b) = theme.banner_anchors();
        let threshold = if theme.selection() == ThemeSelection::HighContrast {
            HIGH_CONTRAST_MINIMUM
        } else {
            READABLE
        };

        // Both anchor endpoints must meet the threshold against all surfaces.
        for surface in surfaces(&theme) {
            let ratio_a = anchor_a.contrast(surface);
            assert!(
                ratio_a >= threshold,
                "{:?}: banner anchor_a {:?} contrast {:.2} below {threshold} against {surface:?}",
                theme.selection(),
                anchor_a,
                ratio_a
            );
            let ratio_b = anchor_b.contrast(surface);
            assert!(
                ratio_b >= threshold,
                "{:?}: banner anchor_b {:?} contrast {:.2} below {threshold} against {surface:?}",
                theme.selection(),
                anchor_b,
                ratio_b
            );
        }

        // Every interpolated column across a 59-column ramp must clear the threshold.
        const WIDTH: usize = 59;
        for col in 0..WIDTH {
            let col_rgb = theme.banner_column_rgb(col, WIDTH);
            for surface in surfaces(&theme) {
                let ratio = col_rgb.contrast(surface);
                assert!(
                    ratio >= threshold,
                    "{:?}: banner col {col}/{WIDTH} {:?} contrast {:.2} below {threshold} against {surface:?}",
                    theme.selection(),
                    col_rgb,
                    ratio
                );
            }
        }
    }
}

#[test]
fn banner_ramp_honours_color_depths_and_disabled_color() {
    const WIDTH: usize = 59;
    let base_theme = Theme::new(ThemeChoice::Dark, true);

    // TrueColor emits Color::Rgb matching banner_column_rgb.
    let truecolor_theme = base_theme.clone().with_depth(ColorDepth::TrueColor);
    let ramp_tc = truecolor_theme.banner_ramp(WIDTH);
    assert_eq!(ramp_tc.len(), WIDTH);
    for (col, style) in ramp_tc.iter().enumerate() {
        let expected_rgb = truecolor_theme.banner_column_rgb(col, WIDTH);
        assert_eq!(style.fg, Some(expected_rgb.into()));
    }

    // Indexed256 emits Color::Indexed in 16..=255.
    let indexed_theme = base_theme.clone().with_depth(ColorDepth::Indexed256);
    let ramp_idx = indexed_theme.banner_ramp(WIDTH);
    assert_eq!(ramp_idx.len(), WIDTH);
    for (col, style) in ramp_idx.iter().enumerate() {
        let expected_rgb = indexed_theme.banner_column_rgb(col, WIDTH);
        let expected_idx = quantize_256(expected_rgb);
        assert_eq!(style.fg, Some(Color::Indexed(expected_idx)));
        assert!(expected_idx >= 16);
    }

    // Basic16 emits two flat bands from the 16-colour table.
    let basic_theme = base_theme.clone().with_depth(ColorDepth::Basic16);
    let ramp_16 = basic_theme.banner_ramp(WIDTH);
    assert_eq!(ramp_16.len(), WIDTH);
    let left_expected = ramp_16[0].fg;
    let right_expected = ramp_16[WIDTH - 1].fg;
    assert_ne!(left_expected, right_expected);
    for (col, style) in ramp_16.iter().enumerate() {
        if col < WIDTH / 2 {
            assert_eq!(style.fg, left_expected);
        } else {
            assert_eq!(style.fg, right_expected);
        }
    }

    // ColorDepth::None emits plain text (no fg).
    let none_theme = base_theme.clone().with_depth(ColorDepth::None);
    let ramp_none = none_theme.banner_ramp(WIDTH);
    assert_eq!(ramp_none.len(), WIDTH);
    for style in &ramp_none {
        assert_eq!(style.fg, None);
        assert_eq!(style.bg, None);
    }

    // color = false emits plain text (no fg).
    let no_color_theme = Theme::new(ThemeChoice::Dark, false);
    let ramp_no_color = no_color_theme.banner_ramp(WIDTH);
    assert_eq!(ramp_no_color.len(), WIDTH);
    for style in &ramp_no_color {
        assert_eq!(style.fg, None);
        assert_eq!(style.bg, None);
    }
}

#[test]
fn osc11_query_sequence_is_exact_bel_terminated_bytes() {
    assert_eq!(OSC11_QUERY, b"\x1b]11;?\x07");
}

#[test]
fn osc11_reply_parser_handles_both_terminators_and_digit_widths() {
    // Both terminators: BEL (\x07) and ST (\x1b\\)
    assert_eq!(
        parse_osc11_reply(b"\x1b]11;rgb:ffff/ffff/ffff\x07"),
        Some(Rgb(255, 255, 255))
    );
    assert_eq!(
        parse_osc11_reply(b"\x1b]11;rgb:0000/0000/0000\x1b\\"),
        Some(Rgb(0, 0, 0))
    );

    // 1-digit scaling: 0..15 scaled to 0..255 (via (v * 255 + 7) / 15 == v * 17)
    assert_eq!(
        parse_osc11_reply(b"\x1b]11;rgb:0/8/f\x07"),
        Some(Rgb(0, 136, 255))
    );

    // 2-digit scaling: directly 8-bit hex
    assert_eq!(
        parse_osc11_reply(b"\x1b]11;rgb:12/34/ab\x1b\\"),
        Some(Rgb(0x12, 0x34, 0xab))
    );

    // 3-digit scaling: 0..4095 scaled to 0..255
    assert_eq!(
        parse_osc11_reply(b"\x1b]11;rgb:000/800/fff\x07"),
        Some(Rgb(0, 128, 255))
    );

    // 4-digit scaling: 0..65535 scaled to 0..255
    assert_eq!(
        parse_osc11_reply(b"\x1b]11;rgb:1234/eeee/ffff\x1b\\"),
        Some(Rgb(18, 238, 255))
    );

    // Mixed component widths
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:f/12/800/ffff\x07"), None);
    assert_eq!(
        parse_osc11_reply(b"\x1b]11;rgb:f/12/800\x07"),
        Some(Rgb(255, 0x12, 128))
    );

    // Preceding and trailing noise in buffer
    assert_eq!(
        parse_osc11_reply(b"prefix-bytes\x1b]11;rgb:aabb/ccdd/eeff\x07trailing-noise"),
        Some(Rgb(0xaa, 0xcc, 0xee))
    );
    assert_eq!(
        parse_osc11_reply(b"\x00\x1b[0m\x1b]11;rgb:ffff/0000/8888\x1b\\extra"),
        Some(Rgb(255, 0, 136))
    );
}

#[test]
fn osc11_reply_parser_rejects_malformed_replies() {
    // Missing terminator
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:ffff/ffff/ffff"), None);

    // Missing prefix
    assert_eq!(parse_osc11_reply(b"rgb:ffff/ffff/ffff\x07"), None);

    // Wrong prefix
    assert_eq!(parse_osc11_reply(b"\x1b]10;rgb:ffff/ffff/ffff\x07"), None);

    // Empty components
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:/ffff/ffff\x07"), None);
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:ffff//ffff\x07"), None);
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:ffff/ffff/\x07"), None);

    // Too few or too many components
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:ffff/ffff\x07"), None);
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:ff/ff/ff/ff\x07"), None);

    // >4 hex digits in a component
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:fffff/ffff/ffff\x07"), None);

    // Non-hex digits
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:gggg/ffff/ffff\x07"), None);
    assert_eq!(parse_osc11_reply(b"\x1b]11;rgb:ff ff/ffff/ffff\x07"), None);

    // Empty buffer
    assert_eq!(parse_osc11_reply(b""), None);
}

#[test]
fn theme_for_background_divides_at_relative_luminance_half() {
    // Luminance >= 0.5 selects Light, < 0.5 selects Dark
    assert_eq!(theme_for_background(Rgb(255, 255, 255)), ThemeChoice::Light);
    assert_eq!(theme_for_background(Rgb(0, 0, 0)), ThemeChoice::Dark);

    // Green is high luminance (>0.7)
    assert_eq!(theme_for_background(Rgb(0, 255, 0)), ThemeChoice::Light);
    // Red is low luminance (~0.21)
    assert_eq!(theme_for_background(Rgb(255, 0, 0)), ThemeChoice::Dark);
    // Blue is very low luminance (~0.07)
    assert_eq!(theme_for_background(Rgb(0, 0, 255)), ThemeChoice::Dark);

    // Grey threshold check around 0.5 luminance
    // Rgb(187, 187, 187) luminance is ~0.4965 (< 0.5 -> Dark)
    assert_eq!(theme_for_background(Rgb(187, 187, 187)), ThemeChoice::Dark);
    // Rgb(188, 188, 188) luminance is ~0.5029 (>= 0.5 -> Light)
    assert_eq!(theme_for_background(Rgb(188, 188, 188)), ThemeChoice::Light);
}

#[test]
fn resolve_auto_theme_handles_replies_malformed_and_none() {
    // Valid light background reply
    let light_reply = b"\x1b]11;rgb:ffff/ffff/ffff\x07";
    assert_eq!(
        resolve_auto_theme(Some(light_reply)),
        (ThemeChoice::Light, Some(Rgb(255, 255, 255)))
    );

    // Valid dark background reply
    let dark_reply = b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\";
    let (choice, rgb) = resolve_auto_theme(Some(dark_reply));
    assert_eq!(choice, ThemeChoice::Dark);
    assert_eq!(rgb, Some(Rgb(0x1e, 0x1e, 0x2e)));

    // Malformed reply falls back to Dark with None rgb
    assert_eq!(
        resolve_auto_theme(Some(b"garbage-reply")),
        (ThemeChoice::Dark, None)
    );

    // None reply (timeout / unanswered) falls back to Dark with None rgb
    assert_eq!(resolve_auto_theme(None), (ThemeChoice::Dark, None));
}

#[test]
fn surface_tiers_and_theme_pill_helper() {
    let dark = Theme::new(ThemeChoice::Dark, true);
    assert_eq!(dark.rgb(Token::Surface), Rgb(0x11, 0x13, 0x1d));
    assert_eq!(dark.rgb(Token::SurfaceAlt), Rgb(0x22, 0x26, 0x3a));
    assert_eq!(dark.rgb(Token::SurfacePane), Rgb(0x1b, 0x1e, 0x2e));
    assert_eq!(dark.rgb(Token::SurfaceOverlay), Rgb(0x29, 0x2e, 0x42));
    assert_eq!(dark.rgb(Token::Border), Rgb(0x41, 0x48, 0x68));

    let light = Theme::new(ThemeChoice::Light, true);
    assert_eq!(light.rgb(Token::Surface), Rgb(0xe6, 0xe9, 0xef));
    assert_eq!(light.rgb(Token::SurfaceAlt), Rgb(0xe2, 0xe6, 0xf0));
    assert_eq!(light.rgb(Token::SurfacePane), Rgb(0xf4, 0xf6, 0xf9));
    assert_eq!(light.rgb(Token::SurfaceOverlay), Rgb(0xdc, 0xe0, 0xe8));

    let pill = dark.pill(Token::Focus);
    assert_eq!(pill.bg, Some(dark.foreground(Token::SurfaceAlt)));
    assert_eq!(pill.fg, Some(dark.foreground(Token::Focus)));
    assert!(pill.add_modifier.contains(Modifier::BOLD));

    let no_color = Theme::new(ThemeChoice::Dark, false);
    let pill_no_color = no_color.pill(Token::Focus);
    assert!(pill_no_color.bg.is_none());
    assert!(pill_no_color.fg.is_none());
}

#[test]
fn field_industrial_surfaces_capsules_and_quantization_preserve_distinction() {
    let field = Theme::new(ThemeChoice::FieldIndustrial, true);
    let field_surfaces = surfaces(&field);
    for (i, left) in field_surfaces.iter().enumerate() {
        for (j, right) in field_surfaces.iter().enumerate() {
            if i != j {
                assert_ne!(left, right, "surface tiers {i} and {j} must be distinct");
            }
        }
        assert_ne!(
            field.rgb(Token::Border),
            *left,
            "border must remain distinct from surface tier {i}"
        );
    }

    for token in [Token::Focus, Token::EnvironmentProduction] {
        let capsule = field.capsule(token);
        assert!(capsule.bg.is_some(), "{token:?} capsule must paint a fill");
        assert!(
            capsule.fg.is_some(),
            "{token:?} capsule must paint foreground"
        );
        let ratio = field.rgb(token).contrast(field.rgb(Token::Surface));
        assert!(
            ratio >= READABLE,
            "{token:?} capsule contrast {ratio:.2} is below {READABLE}"
        );
    }

    for token in Token::ALL {
        let idx = quantize_256(field.rgb(*token));
        assert!((16..=255).contains(&idx), "{token:?} quantized to {idx}");
    }

    let indexed = field.clone().with_depth(ColorDepth::Indexed256);
    assert_eq!(indexed.banner_ramp(59).len(), 59);
    let basic = field.with_depth(ColorDepth::Basic16);
    assert_eq!(basic.banner_ramp(59).len(), 59);
}

#[test]
fn material_surfaces_capsules_and_quantization_preserve_distinction() {
    let material = Theme::new(ThemeChoice::Material, true);
    assert_eq!(material.rgb(Token::Surface), Rgb(0x11, 0x13, 0x18));
    assert_eq!(material.rgb(Token::SurfacePane), Rgb(0x19, 0x1c, 0x22));
    assert_eq!(material.rgb(Token::SurfaceAlt), Rgb(0x22, 0x26, 0x2e));
    assert_eq!(material.rgb(Token::SurfaceOverlay), Rgb(0x2b, 0x30, 0x3a));
    assert_eq!(material.rgb(Token::Focus), Rgb(0x8a, 0xb4, 0xf8));
    assert_eq!(material.rgb(Token::Info), Rgb(0x78, 0xd9, 0xec));
    assert_eq!(material.rgb(Token::Success), Rgb(0x81, 0xc9, 0x95));
    assert_eq!(material.rgb(Token::Warning), Rgb(0xfd, 0xd6, 0x63));
    assert_eq!(material.rgb(Token::Danger), Rgb(0xf2, 0x8b, 0x82));
    assert_eq!(
        material.banner_anchors(),
        (Rgb(0x8a, 0xb4, 0xf8), Rgb(0x78, 0xd9, 0xec))
    );

    let material_surfaces = surfaces(&material);
    for (i, left) in material_surfaces.iter().enumerate() {
        for (j, right) in material_surfaces.iter().enumerate() {
            if i != j {
                assert_ne!(left, right, "surface tiers {i} and {j} must be distinct");
            }
        }
        assert_ne!(
            material.rgb(Token::Border),
            *left,
            "border must remain distinct from surface tier {i}"
        );
    }

    for token in [
        Token::Focus,
        Token::EnvironmentProduction,
        Token::Info,
        Token::TransactionActive,
        Token::TransactionFailed,
    ] {
        let capsule = material.capsule(token);
        assert!(capsule.bg.is_some(), "{token:?} capsule must paint a fill");
        assert!(
            capsule.fg.is_some(),
            "{token:?} capsule must paint foreground"
        );
        let ratio = material.rgb(token).contrast(material.rgb(Token::Surface));
        assert!(
            ratio >= READABLE,
            "{token:?} capsule contrast {ratio:.2} is below {READABLE}"
        );
    }

    let pill = material.pill(Token::Focus);
    assert_eq!(pill.bg, Some(material.foreground(Token::SurfaceAlt)));
    assert_eq!(pill.fg, Some(material.foreground(Token::Focus)));
    assert!(pill.add_modifier.contains(Modifier::BOLD));

    for token in Token::ALL {
        let idx = quantize_256(material.rgb(*token));
        assert!((16..=255).contains(&idx), "{token:?} quantized to {idx}");
    }

    let indexed = material.clone().with_depth(ColorDepth::Indexed256);
    assert_eq!(indexed.banner_ramp(59).len(), 59);
    let basic = material.with_depth(ColorDepth::Basic16);
    assert_eq!(basic.banner_ramp(59).len(), 59);
}

#[test]
fn atelier_and_paper_surfaces_contrast_capsules_and_quantization() {
    let atelier = Theme::new(ThemeChoice::Atelier, true);
    assert_eq!(atelier.rgb(Token::Surface), Rgb(0x14, 0x12, 0x10));
    assert_eq!(atelier.rgb(Token::SurfacePane), Rgb(0x1b, 0x19, 0x17));
    assert_eq!(atelier.rgb(Token::SurfaceAlt), Rgb(0x24, 0x21, 0x1e));
    assert_eq!(atelier.rgb(Token::SurfaceOverlay), Rgb(0x2e, 0x2a, 0x26));
    assert_eq!(atelier.rgb(Token::Focus), Rgb(0xe6, 0x82, 0x5c));
    assert_eq!(
        atelier.banner_anchors(),
        (Rgb(0xe6, 0x82, 0x5c), Rgb(0xe6, 0xbd, 0x6a))
    );
    assert!(atelier.background().luminance() < 0.05);

    let paper = Theme::new(ThemeChoice::Paper, true);
    assert_eq!(paper.rgb(Token::Surface), Rgb(0xea, 0xe3, 0xd5));
    assert_eq!(paper.rgb(Token::SurfacePane), Rgb(0xf6, 0xf1, 0xe7));
    assert_eq!(paper.rgb(Token::SurfaceAlt), Rgb(0xe4, 0xdc, 0xcd));
    assert_eq!(paper.rgb(Token::SurfaceOverlay), Rgb(0xdb, 0xd2, 0xc1));
    assert_eq!(paper.rgb(Token::Focus), Rgb(0x9a, 0x31, 0x15));
    assert_eq!(
        paper.banner_anchors(),
        (Rgb(0x9a, 0x31, 0x15), Rgb(0x25, 0x48, 0x6b))
    );
    assert!(paper.background().luminance() > 0.7);
    assert!(
        atelier
            .style(Token::SyntaxComment)
            .add_modifier
            .contains(Modifier::ITALIC)
    );
    assert!(
        atelier
            .style(Token::NullValue)
            .add_modifier
            .contains(Modifier::ITALIC)
    );

    for theme in [&atelier, &paper] {
        let tiers = surfaces(theme);
        for (i, left) in tiers.iter().enumerate() {
            for (j, right) in tiers.iter().enumerate() {
                if i != j {
                    assert_ne!(left, right, "surface tiers {i} and {j} must be distinct");
                }
            }
            assert_ne!(
                theme.rgb(Token::Border),
                *left,
                "border must remain distinct from surface tier {i}"
            );
        }

        // Verify >= 4.5:1 across ALL 4 surfaces for every non-surface, non-border token,
        // and >= 7.0:1 for primary Text and Header.
        for token in Token::ALL {
            if SURFACE_TOKENS.contains(token) || *token == Token::Border {
                continue;
            }
            for surface in tiers {
                let ratio = theme.rgb(*token).contrast(surface);
                assert!(
                    ratio >= READABLE,
                    "{:?}/{token:?} contrast {ratio:.3} below {READABLE}",
                    theme.selection()
                );
                if matches!(token, Token::Text | Token::Header) {
                    assert!(
                        ratio >= HIGH_CONTRAST_MINIMUM,
                        "{:?}/{token:?} primary contrast {ratio:.3} below {HIGH_CONTRAST_MINIMUM}",
                        theme.selection()
                    );
                }
            }
        }

        for token in [
            Token::Focus,
            Token::EnvironmentProduction,
            Token::Info,
            Token::TransactionActive,
            Token::TransactionFailed,
        ] {
            let capsule = theme.capsule(token);
            assert!(capsule.bg.is_some(), "{token:?} capsule must paint a fill");
            assert!(
                capsule.fg.is_some(),
                "{token:?} capsule must paint foreground"
            );
        }

        for token in Token::ALL {
            let idx = quantize_256(theme.rgb(*token));
            assert!((16..=255).contains(&idx), "{token:?} quantized to {idx}");
        }

        let indexed = theme.clone().with_depth(ColorDepth::Indexed256);
        assert_eq!(indexed.banner_ramp(59).len(), 59);
        let basic = theme.clone().with_depth(ColorDepth::Basic16);
        assert_eq!(basic.banner_ramp(59).len(), 59);
    }
}

#[test]
fn keycap_and_recessed_pill_respect_all_depths_and_strip_dim() {
    for choice in [ThemeChoice::Dark, ThemeChoice::Atelier, ThemeChoice::Paper] {
        // TrueColor
        let tc = Theme::new(choice, true).with_depth(ColorDepth::TrueColor);
        let keycap = tc.keycap(Token::Focus);
        assert_eq!(keycap.fg, Some(tc.rgb(Token::Focus).into()));
        assert_eq!(keycap.bg, Some(tc.rgb(Token::SurfaceOverlay).into()));
        assert!(keycap.add_modifier.contains(Modifier::BOLD));

        let pill = tc.recessed_pill(Token::Muted);
        assert_eq!(pill.fg, Some(tc.rgb(Token::Muted).into()));
        assert_eq!(pill.bg, Some(tc.rgb(Token::SurfaceAlt).into()));
        assert!(pill.add_modifier.contains(Modifier::BOLD));
        assert!(!pill.add_modifier.contains(Modifier::DIM));

        // Indexed256
        let idx = Theme::new(choice, true).with_depth(ColorDepth::Indexed256);
        let keycap_idx = idx.keycap(Token::Header);
        assert_eq!(
            keycap_idx.fg,
            Some(Color::Indexed(quantize_256(idx.rgb(Token::Header))))
        );
        assert_eq!(
            keycap_idx.bg,
            Some(Color::Indexed(quantize_256(idx.rgb(Token::SurfaceOverlay))))
        );
        assert!(keycap_idx.add_modifier.contains(Modifier::BOLD));

        let pill_idx = idx.recessed_pill(Token::NullValue);
        assert_eq!(
            pill_idx.fg,
            Some(Color::Indexed(quantize_256(idx.rgb(Token::NullValue))))
        );
        assert_eq!(
            pill_idx.bg,
            Some(Color::Indexed(quantize_256(idx.rgb(Token::SurfaceAlt))))
        );
        assert!(pill_idx.add_modifier.contains(Modifier::BOLD));
        assert!(!pill_idx.add_modifier.contains(Modifier::DIM));
        assert!(!pill_idx.add_modifier.contains(Modifier::ITALIC));

        // Basic16
        let b16 = Theme::new(choice, true).with_depth(ColorDepth::Basic16);
        let keycap_16 = b16.keycap(Token::Focus);
        assert_eq!(keycap_16.fg, Some(basic_16(Token::Focus)));
        assert!(keycap_16.bg.is_none());
        assert!(keycap_16.add_modifier.contains(Modifier::BOLD));

        let pill_16 = b16.recessed_pill(Token::Muted);
        assert_eq!(pill_16.fg, Some(basic_16(Token::Muted)));
        assert!(pill_16.bg.is_none());
        assert!(pill_16.add_modifier.contains(Modifier::BOLD));
        assert!(!pill_16.add_modifier.contains(Modifier::DIM));

        // ColorDepth::None and color = false
        for plain in [
            Theme::new(choice, true).with_depth(ColorDepth::None),
            Theme::new(choice, false).with_depth(ColorDepth::TrueColor),
        ] {
            let keycap_plain = plain.keycap(Token::Focus);
            assert!(keycap_plain.fg.is_none());
            assert!(keycap_plain.bg.is_none());
            assert!(keycap_plain.add_modifier.contains(Modifier::BOLD));
            assert!(!keycap_plain.add_modifier.contains(Modifier::REVERSED));

            let keycap_info = plain.keycap(Token::Info);
            assert!(keycap_info.fg.is_none());
            assert!(keycap_info.bg.is_none());

            let pill_muted = plain.recessed_pill(Token::Muted);
            assert!(pill_muted.fg.is_none());
            assert!(pill_muted.bg.is_none());
            assert!(!pill_muted.add_modifier.contains(Modifier::DIM));

            let pill_focus = plain.recessed_pill(Token::Focus);
            assert!(pill_focus.fg.is_none());
            assert!(pill_focus.bg.is_none());
            assert!(pill_focus.add_modifier.contains(Modifier::BOLD));
            assert!(!pill_focus.add_modifier.contains(Modifier::DIM));
        }
    }
}

// ------------------------------------------------- transition colour mixing

#[test]
fn rgb_mix_reaches_both_ends_and_rounds_between_them() {
    let from = Rgb(0, 100, 255);
    let to = Rgb(255, 0, 55);
    assert_eq!(from.mix(to, 0.0), from);
    assert_eq!(from.mix(to, 1.0), to);
    assert_eq!(from.mix(to, 0.5), Rgb(128, 50, 155));
    assert_eq!(from.mix(to, -2.0), from, "clamped below");
    assert_eq!(from.mix(to, 9.0), to, "clamped above");
    assert_eq!(from.mix(to, f32::NAN), to, "not a number settles");
    assert_eq!(from.mix(from, 0.37), from);
}

#[test]
fn token_mix_interpolates_only_at_truecolour() {
    for (theme, (from, to)) in themes().into_iter().flat_map(|theme| {
        [
            (Token::Border, Token::Focus),
            (Token::Success, Token::Muted),
        ]
        .map(|pair| (theme.clone(), pair))
    }) {
        let true_color = theme.clone().with_depth(ColorDepth::TrueColor);
        assert_eq!(true_color.mix(from, to, 0.0), Some(theme.rgb(from).into()));
        assert_eq!(true_color.mix(from, to, 1.0), Some(theme.rgb(to).into()));
        assert_eq!(
            true_color.mix(from, to, 0.5),
            Some(theme.rgb(from).mix(theme.rgb(to), 0.5).into())
        );

        let indexed = theme.clone().with_depth(ColorDepth::Indexed256);
        let before = Color::Indexed(quantize_256(theme.rgb(from)));
        let after = Color::Indexed(quantize_256(theme.rgb(to)));
        assert_eq!(indexed.mix(from, to, 0.0), Some(before));
        assert_eq!(indexed.mix(from, to, 0.49), Some(before));
        assert_eq!(
            indexed.mix(from, to, 0.5),
            Some(after),
            "steps at the midpoint"
        );
        assert_eq!(indexed.mix(from, to, 1.0), Some(after));

        let basic = theme.clone().with_depth(ColorDepth::Basic16);
        for amount in [0.0, 0.3, 0.7, 1.0] {
            assert_eq!(
                basic.mix(from, to, amount),
                basic.color(to),
                "16 colours show the final state immediately"
            );
        }

        let none = theme.clone().with_depth(ColorDepth::None);
        let off = Theme::new(ThemeChoice::Dark, false);
        for amount in [0.0, 0.5, 1.0] {
            assert_eq!(none.mix(from, to, amount), None);
            assert_eq!(off.mix(from, to, amount), None);
        }
    }
}

#[test]
fn transitions_are_visible_only_at_truecolour_and_256_colours() {
    assert!(ColorDepth::TrueColor.shows_transitions());
    assert!(ColorDepth::Indexed256.shows_transitions());
    assert!(!ColorDepth::Basic16.shows_transitions());
    assert!(!ColorDepth::None.shows_transitions());
}

#[test]
fn recession_takes_border_ink_only_where_surfaces_are_painted() {
    for choice in [
        ThemeChoice::Dark,
        ThemeChoice::Light,
        ThemeChoice::HighContrast,
        ThemeChoice::FieldIndustrial,
        ThemeChoice::Material,
        ThemeChoice::Atelier,
        ThemeChoice::Paper,
    ] {
        for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
            let theme = Theme::new(choice, true).with_depth(depth);
            let recession = theme.recession().expect("surfaces are painted");
            assert_eq!(Some(recession.ink), theme.color(Token::Border));
            assert_eq!(theme.style(Token::Selection).bg, Some(recession.selection));
            assert_eq!(
                theme.surface(Token::SurfaceAlt).bg,
                Some(recession.selection_rest)
            );

            let mut cell = ratatui::buffer::Cell::new("x");
            cell.set_style(theme.style(Token::Selection).add_modifier(Modifier::DIM));
            recession.apply(&mut cell);
            assert_eq!(cell.symbol(), "x");
            assert_eq!(cell.fg, recession.ink);
            assert_eq!(cell.bg, recession.selection_rest);
            assert!(!cell.modifier.contains(Modifier::DIM));
        }
        for (depth, color) in [
            (ColorDepth::Basic16, true),
            (ColorDepth::None, true),
            (ColorDepth::TrueColor, false),
        ] {
            assert_eq!(
                Theme::new(choice, color).with_depth(depth).recession(),
                None,
                "{choice:?} {depth:?} {color}"
            );
        }
    }
}

#[test]
fn the_active_tab_is_recessed_where_painted_and_reversed_otherwise() {
    let painted = Theme::new(ThemeChoice::Dark, true);
    assert_eq!(
        painted.active_tab(Token::Focus),
        painted.recessed_pill(Token::Focus)
    );
    for theme in [
        Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::Basic16),
        Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::None),
        Theme::new(ThemeChoice::Dark, false),
    ] {
        let style = theme.active_tab(Token::Focus);
        assert!(style.add_modifier.contains(Modifier::REVERSED), "{theme:?}");
        assert!(style.add_modifier.contains(Modifier::BOLD), "{theme:?}");
        assert_eq!(style.bg, None, "{theme:?}");
    }
}
