use super::*;
use ratatui::style::Modifier;

fn lower(text: &str) -> Result<(ThemeSelection, Option<ThemeDefinition>), ThemeRefusal> {
    let value: toml::Value = toml::from_str(text).expect("synthetic TOML fixture");
    lower_theme_inputs(
        value.get("ui").and_then(|ui| ui.get("theme")),
        value.get("theme"),
    )
}

/// A message that leaves one out makes it look refused.
#[test]
fn the_refusals_name_every_theme_that_is_accepted() {
    let other = toml::Value::String("other".into());
    let message = lower_theme_inputs(Some(&other), None).unwrap_err();
    for name in ThemeChoice::ACCEPTED.iter().chain(&["auto", "custom"]) {
        assert!(message.line().contains(&format!("\"{name}\"")), "{name}");
    }
    let table = toml::Value::Table(toml::Table::from_iter([("extends".to_owned(), other)]));
    let message = lower_theme_inputs(None, Some(&table)).unwrap_err();
    for name in ThemeChoice::ACCEPTED {
        assert!(message.line().contains(&format!("\"{name}\"")), "{name}");
    }
}

#[test]
fn canonical_tokens_and_hex_are_exact_and_exhaustive() {
    assert_eq!(Token::ALL.len(), 24);
    for (i, token) in Token::ALL.iter().enumerate() {
        assert_eq!(token.index(), i);
        assert_eq!(Token::from_key(token.key()), Some(*token));
        assert!(Token::from_key(&token.key().to_uppercase()).is_none());
    }
    assert_eq!(Rgb::from_hex("#aBcD09"), Some(Rgb(0xab, 0xcd, 9)));
    assert_eq!(Rgb(0xab, 0xcd, 9).hex(), "#ABCD09");
    for bad in [
        "red",
        "#123",
        " #ABCDEF",
        "#ABCDEG",
        "#000000\n",
        "#１２３４５６",
        "1234567",
    ] {
        assert!(Rgb::from_hex(bad).is_none());
    }
}

#[test]
fn defaults_absence_empty_definition_and_inheritance_are_distinct() {
    assert_eq!(lower("").unwrap(), (ThemeSelection::Atelier, None));
    let (selection, definition) = lower("[theme]\n").unwrap();
    assert_eq!(selection, ThemeSelection::Atelier);
    let definition = definition.unwrap();
    assert_eq!(definition.base(), ThemeChoice::Dark);
    for token in Token::ALL {
        assert_eq!(definition.override_for(*token), None);
    }
    let catalog = ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition)).unwrap();
    let active = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(active.selection(), ThemeSelection::Custom);
    for token in Token::ALL {
        assert_eq!(
            active.rgb(*token),
            Theme::new(ThemeChoice::Dark, true).rgb(*token)
        );
    }
}

#[test]
fn exact_refusal_examples_and_wrong_types_are_safe_lines() {
    for (input, expected) in [
        (
            "[theme]\ndanger2=\"#FFFFFF\"",
            "configuration error: [theme] has no token named \"danger2\". Token names are listed in docs/design/theme-tokens.md.",
        ),
        (
            "[theme]\ndanger=\"red\"",
            "configuration error: [theme] danger = \"red\" is not a colour. Use \"#RRGGBB\" hex, for example \"#F38BA8\".",
        ),
        (
            "[theme]\nextends=\"solarized\"",
            "configuration error: [theme] extends = \"solarized\" is not a built-in theme. Use \"dark\", \"light\", \"high-contrast\", \"field-industrial\", \"material\", \"atelier\" or \"paper\".",
        ),
        (
            "[ui]\ntheme=\"custom\"",
            "configuration error: ui.theme = \"custom\" requires a [theme] table.",
        ),
        (
            "[ui]\ntheme=1",
            "configuration error: ui.theme must be a string. Use \"dark\", \"light\", \"high-contrast\", \"field-industrial\", \"material\", \"atelier\", \"paper\", \"auto\" or \"custom\".",
        ),
        ("theme=1", "configuration error: theme must be a table."),
        (
            "[theme]\nextends=1",
            "configuration error: [theme] extends must be a string. Use \"dark\", \"light\", \"high-contrast\", \"field-industrial\", \"material\", \"atelier\" or \"paper\".",
        ),
        (
            "[theme]\ndanger=1",
            "configuration error: [theme] danger must be a colour string. Use \"#RRGGBB\" hex, for example \"#F38BA8\".",
        ),
    ] {
        let error = lower(input).unwrap_err();
        assert_eq!(error.line(), expected);
        assert_eq!(error.to_string(), expected);
        assert_eq!(error.line().lines().count(), 1);
    }
    assert_eq!(
        ThemeRefusal::contrast(Token::Muted, Token::SurfacePane, 2.19, 4.5).line(),
        "configuration error: [theme] muted on surface-pane is 2.1:1; this pair must reach 4.5:1."
    );
    assert!(
        ThemeRefusal::contrast(Token::Muted, Token::SurfacePane, 4.49999, 4.5)
            .line()
            .contains("is 4.4:1")
    );
}

#[test]
fn refusal_order_is_selection_then_shape_base_unknown_and_token_order() {
    assert!(
        lower("theme=1\n[ui]\ntheme=\"custom\"")
            .unwrap_err()
            .line()
            .contains("theme must be a table")
    );
    assert!(
        lower("theme=1\n[ui]\ntheme=\"auto\"")
            .unwrap_err()
            .line()
            .contains("theme must be a table")
    );
    assert!(
        lower("theme=1\n[ui]\ntheme=\"other\"")
            .unwrap_err()
            .line()
            .contains("is not a theme")
    );
    assert!(
        lower("[theme]\nextends=1\naaa=1")
            .unwrap_err()
            .line()
            .contains("extends must be a string")
    );
    assert!(
        lower("[theme]\nzzz=1\naaa=1\ntext=1")
            .unwrap_err()
            .line()
            .contains("\"aaa\"")
    );
    assert!(
        lower("[theme]\ndanger=1\ntext=1")
            .unwrap_err()
            .line()
            .contains("[theme] text must be")
    );
}

#[test]
fn reflected_input_is_redacted_then_escaped_and_bounded_without_split_units() {
    let hostile = "password=synthetic-private\n\r\t\u{1b}\u{202e}\"\\é";
    let safe = reflected(hostile);
    assert!(!safe.contains("synthetic-private"));
    assert!(safe.contains("[redacted]"));
    assert!(safe.is_ascii());
    assert!(!safe.chars().any(char::is_control));
    assert_eq!(
        reflected("\"\\\n\r\t\u{1b}\u{202e}é"),
        "\\\"\\\\\\n\\r\\t\\u{001B}\\u{202E}\\u{00E9}"
    );
    assert_eq!(reflected(&"a".repeat(80)), "a".repeat(80));
    assert_eq!(
        reflected(&format!("{}é", "a".repeat(79))),
        format!("{}... [truncated]", "a".repeat(79))
    );
}

#[test]
fn serde_uses_the_same_grammar_and_serializes_definition_not_cache() {
    #[derive(Serialize, Deserialize)]
    struct Wrapper {
        selection: ThemeSelection,
        theme: ThemeDefinition,
    }
    let source = "selection=\"custom\"\n[theme]\nextends=\"light\"\ndanger=\"#A81812\"";
    let parsed: Wrapper = toml::from_str(source).unwrap();
    assert_eq!(parsed.selection, ThemeSelection::Custom);
    let serialized = toml::to_string(&parsed).unwrap();
    assert!(serialized.contains("extends = \"light\""));
    assert!(serialized.contains("danger = \"#A81812\""));
    assert!(!serialized.contains("surface"));
    let again: Wrapper = toml::from_str(&serialized).unwrap();
    assert_eq!(again.theme, parsed.theme);
    assert!(toml::from_str::<Wrapper>("selection=\"dark\"\n[theme]\ndanger=1").is_err());
}

#[test]
fn catalog_cycles_three_or_four_and_rejects_mismatched_custom_without_mutation() {
    let base = ValidatedThemes::default();
    let mut active = base.selected_theme(false, ColorDepth::Basic16);
    for expected in [
        ThemeSelection::Paper,
        ThemeSelection::Dark,
        ThemeSelection::Light,
        ThemeSelection::HighContrast,
        ThemeSelection::FieldIndustrial,
        ThemeSelection::Material,
        ThemeSelection::Atelier,
    ] {
        active = base.cycle(&active).unwrap();
        assert_eq!(active.selection(), expected);
        assert!(!active.color);
        assert_eq!(active.depth, ColorDepth::Basic16);
    }
    let definition = ThemeDefinition::new(ThemeChoice::Dark);
    let catalog =
        ValidatedThemes::resolve(ThemeSelection::FieldIndustrial, Some(&definition)).unwrap();
    let before = catalog.selected_theme(true, ColorDepth::Indexed256);
    let material = catalog.cycle(&before).unwrap();
    assert_eq!(material.selection(), ThemeSelection::Material);
    let atelier = catalog.cycle(&material).unwrap();
    assert_eq!(atelier.selection(), ThemeSelection::Atelier);
    let paper = catalog.cycle(&atelier).unwrap();
    assert_eq!(paper.selection(), ThemeSelection::Paper);
    let custom = catalog.cycle(&paper).unwrap();
    assert_eq!(custom.selection(), ThemeSelection::Custom);
    assert!(base.cycle(&custom).is_err());
    assert_eq!(custom.selection(), ThemeSelection::Custom);
    assert_eq!(
        catalog.cycle(&custom).unwrap().selection(),
        ThemeSelection::Dark
    );
    let other = ValidatedThemes::resolve(
        ThemeSelection::Dark,
        Some(&definition.with_override(Token::Danger, Rgb(255, 160, 160))),
    )
    .unwrap();
    assert!(other.cycle(&custom).is_err());
}

#[test]
fn inactive_custom_is_fully_validated_and_normal_border_cannot_disappear() {
    let bad = ThemeDefinition::new(ThemeChoice::Dark).with_override(Token::Text, Rgb(0, 0, 0));
    assert!(ValidatedThemes::resolve(ThemeSelection::Light, Some(&bad)).is_err());
    let dark = Theme::new(ThemeChoice::Dark, true);
    let border = ThemeDefinition::new(ThemeChoice::Dark)
        .with_override(Token::Border, dark.rgb(Token::Surface));
    assert_eq!(
        ValidatedThemes::resolve(ThemeSelection::Dark, Some(&border))
            .unwrap_err()
            .line(),
        "configuration error: [theme] border must differ from surface."
    );
}

#[test]
fn validated_custom_cannot_reintroduce_paint_under_any_colour_off_gate() {
    let definition = ThemeDefinition::new(ThemeChoice::Dark);
    let catalog = ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition)).unwrap();
    for (color, depth) in [
        (false, ColorDepth::TrueColor),
        (false, ColorDepth::Indexed256),
        (true, ColorDepth::None),
    ] {
        let theme = catalog.selected_theme(color, depth);
        for token in Token::ALL {
            let style = theme.style(*token);
            assert!(style.fg.is_none() && style.bg.is_none());
            assert!(theme.color(*token).is_none());
        }
        assert!(
            theme
                .style(Token::Selection)
                .add_modifier
                .contains(Modifier::REVERSED)
        );
        assert!(theme.stripe().bg.is_none());
        assert!(theme.capsule(Token::EnvironmentProduction).bg.is_none());
    }
}

#[test]
fn every_override_lowers_in_canonical_slot_and_every_matrix_role_is_validated() {
    for token in Token::ALL {
        let mut table = toml::map::Map::new();
        table.insert(token.key().into(), toml::Value::String("#aBCd09".into()));
        let (_, definition) = lower_theme_inputs(None, Some(&toml::Value::Table(table))).unwrap();
        let definition = definition.unwrap();
        assert_eq!(definition.override_for(*token), Some(Rgb(0xab, 0xcd, 9)));
        for other in Token::ALL {
            if other != token {
                assert_eq!(definition.override_for(*other), None);
            }
        }
    }
    let backgrounds = [
        Token::Surface,
        Token::SurfaceAlt,
        Token::SurfacePane,
        Token::SurfaceOverlay,
    ];
    for base in [
        ThemeChoice::Dark,
        ThemeChoice::Light,
        ThemeChoice::HighContrast,
        ThemeChoice::FieldIndustrial,
        ThemeChoice::Material,
        ThemeChoice::Atelier,
        ThemeChoice::Paper,
    ] {
        let theme = Theme::new(base, true);
        for token in Token::ALL {
            let color = if backgrounds.contains(token) {
                theme.rgb(Token::Text)
            } else {
                theme.rgb(Token::Surface)
            };
            let definition = ThemeDefinition::new(base).with_override(*token, color);
            assert!(
                ValidatedThemes::resolve(ThemeSelection::Dark, Some(&definition)).is_err(),
                "{base:?}/{token:?} escaped full resolution"
            );
        }
    }
}

#[test]
fn selected_and_actual_production_fill_thresholds_do_not_preimplement_other_capsules() {
    let theme = Theme::new(ThemeChoice::Dark, true);
    let gray = (0..=255)
        .map(|v| Rgb(v, v, v))
        .find(|rgb| {
            [
                Token::Surface,
                Token::SurfaceAlt,
                Token::SurfacePane,
                Token::SurfaceOverlay,
            ]
            .iter()
            .all(|bg| rgb.contrast(theme.rgb(*bg)) >= 3.0)
                && rgb.contrast(theme.rgb(Token::Surface)) < 4.5
        })
        .expect("semantic-only contrasting gray");
    for (token, pair) in [
        (Token::Selection, "surface on selection"),
        (
            Token::EnvironmentProduction,
            "surface on environment-production",
        ),
    ] {
        let definition = ThemeDefinition::new(ThemeChoice::Dark).with_override(token, gray);
        let error = ValidatedThemes::resolve(ThemeSelection::Dark, Some(&definition)).unwrap_err();
        assert!(error.line().contains(pair));
        assert!(error.line().contains("must reach 4.5:1"));
    }
    let definition = ThemeDefinition::new(ThemeChoice::Dark).with_override(Token::Info, gray);
    assert!(ValidatedThemes::resolve(ThemeSelection::Dark, Some(&definition)).is_ok());
}

#[test]
fn border_is_decorative_only_for_normal_bases_and_high_contrast_is_inherited() {
    let border = ThemeDefinition::new(ThemeChoice::Dark).with_override(Token::Border, Rgb(0, 0, 0));
    assert!(ValidatedThemes::resolve(ThemeSelection::Dark, Some(&border)).is_ok());
    let border =
        ThemeDefinition::new(ThemeChoice::HighContrast).with_override(Token::Border, Rgb(0, 0, 0));
    assert!(
        ValidatedThemes::resolve(ThemeSelection::Dark, Some(&border))
            .unwrap_err()
            .line()
            .contains("must reach 7.0:1")
    );
    let muted = ThemeDefinition::new(ThemeChoice::HighContrast)
        .with_override(Token::Muted, Rgb(128, 128, 128));
    assert!(
        ValidatedThemes::resolve(ThemeSelection::Light, Some(&muted))
            .unwrap_err()
            .line()
            .contains("must reach 7.0:1")
    );
}

#[test]
fn hostile_but_valid_inverted_custom_resolves_all_tokens_once_and_survives_depths() {
    let mut definition = ThemeDefinition::new(ThemeChoice::HighContrast);
    for token in Token::ALL {
        let rgb = if [
            Token::Surface,
            Token::SurfaceAlt,
            Token::SurfacePane,
            Token::SurfaceOverlay,
        ]
        .contains(token)
        {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        definition = definition.with_override(*token, rgb);
    }
    let catalog = ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition)).unwrap();
    for depth in [
        ColorDepth::TrueColor,
        ColorDepth::Indexed256,
        ColorDepth::Basic16,
        ColorDepth::None,
    ] {
        for color in [true, false] {
            let theme = catalog.selected_theme(color, depth);
            assert_eq!(theme.selection(), ThemeSelection::Custom);
            assert_eq!(theme.rgb(Token::Surface), Rgb(255, 255, 255));
            assert_eq!(theme.rgb(Token::Text), Rgb(0, 0, 0));
            let style = theme.style(Token::Selection);
            if !color || depth == ColorDepth::None {
                assert!(style.fg.is_none() && style.bg.is_none());
            }
            if depth == ColorDepth::Basic16 {
                assert!(style.bg.is_none());
                assert!(style.add_modifier.contains(Modifier::REVERSED));
            }
        }
    }
    definition = definition.with_override(Token::Text, Rgb(255, 255, 255));
    assert!(ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition)).is_err());
    assert_eq!(
        catalog
            .selected_theme(true, ColorDepth::TrueColor)
            .rgb(Token::Text),
        Rgb(0, 0, 0)
    );
}

#[test]
fn lower_grammar_does_not_trim_alias_or_echo_nonstrings_and_covers_all_wrong_shapes() {
    for value in [
        toml::Value::Integer(7),
        toml::Value::Float(1.5),
        toml::Value::Datetime("1979-05-27T07:32:00Z".parse().unwrap()),
        toml::Value::Boolean(true),
        toml::Value::Array(Vec::new()),
        toml::Value::Table(toml::map::Map::new()),
    ] {
        assert_eq!(
            lower_theme_inputs(Some(&value), None).unwrap_err().line(),
            "configuration error: ui.theme must be a string. Use \"dark\", \"light\", \"high-contrast\", \"field-industrial\", \"material\", \"atelier\", \"paper\", \"auto\" or \"custom\"."
        );
    }
    for bad in ["DARK", " dark", "dark ", "high_contrast", ""] {
        assert!(
            lower_theme_inputs(Some(&toml::Value::String(bad.into())), None)
                .unwrap_err()
                .line()
                .contains("is not a theme")
        );
    }
    for base in ["auto", "custom", "Dark", " dark"] {
        let mut table = toml::map::Map::new();
        table.insert("extends".into(), toml::Value::String(base.into()));
        assert!(
            lower_theme_inputs(None, Some(&toml::Value::Table(table)))
                .unwrap_err()
                .line()
                .contains("is not a built-in theme")
        );
    }
}

#[test]
fn reflected_controls_and_unicode_are_complete_ascii_escapes_at_budget_edges() {
    for ch in (0u32..=0x9f)
        .filter_map(char::from_u32)
        .filter(|ch| ch.is_control())
    {
        let value = reflected(&ch.to_string());
        assert!(value.is_ascii());
        assert!(!value.chars().any(char::is_control));
        assert!(value.starts_with('\\'));
    }
    for ch in [
        '\u{200e}',
        '\u{200f}',
        '\u{202a}',
        '\u{202e}',
        '\u{2066}',
        '\u{2069}',
        '\u{1f600}',
    ] {
        assert_eq!(
            reflected(&ch.to_string()),
            format!("\\u{{{:04X}}}", ch as u32)
        );
    }
    assert_eq!(
        reflected(&format!("{}é", "a".repeat(72))),
        format!("{}\\u{{00E9}}", "a".repeat(72))
    );
    assert_eq!(
        reflected(&format!("{}éx", "a".repeat(72))),
        format!("{}\\u{{00E9}}... [truncated]", "a".repeat(72))
    );
}

#[test]
fn selection_refusals_have_the_exact_manual_unknown_line_and_auto_is_accepted() {
    assert_eq!(
        lower_theme_inputs(Some(&toml::Value::String("other".into())), None)
            .unwrap_err()
            .line(),
        "configuration error: ui.theme = \"other\" is not a theme. Use \"dark\", \"light\", \"high-contrast\", \"field-industrial\", \"material\", \"atelier\", \"paper\", \"auto\" or \"custom\"."
    );
    assert_eq!(
        lower_theme_inputs(Some(&toml::Value::String("auto".into())), None).unwrap(),
        (ThemeSelection::Auto, None)
    );
}

#[test]
fn every_reflection_route_uses_the_existing_redactor_before_safe_formatting() {
    let secret = ["synthetic", "credential", "fixture"].join("-");
    for input in [
        format!("postgres://user:{secret}@invalid/db"),
        format!("password={secret}"),
        format!("Authorization: Bearer {secret}"),
        format!("Bearer {secret}"),
    ] {
        let value = toml::Value::String(input.clone());
        let selection = lower_theme_inputs(Some(&value), None).unwrap_err();
        let mut key = toml::map::Map::new();
        key.insert(input.clone(), toml::Value::Integer(1));
        let unknown = lower_theme_inputs(None, Some(&toml::Value::Table(key))).unwrap_err();
        let mut base = toml::map::Map::new();
        base.insert("extends".into(), value.clone());
        let base = lower_theme_inputs(None, Some(&toml::Value::Table(base))).unwrap_err();
        let mut color = toml::map::Map::new();
        color.insert("danger".into(), value);
        let color = lower_theme_inputs(None, Some(&toml::Value::Table(color))).unwrap_err();
        for error in [selection, unknown, base, color] {
            assert!(
                !error.line().contains(&secret),
                "refusal leaked a synthetic credential"
            );
            assert!(error.line().contains("[redacted]"));
            assert!(error.line().is_ascii());
            assert!(!error.line().chars().any(char::is_control));
        }
    }
}

#[test]
fn auto_selection_resolves_and_adapts_to_background() {
    let mut catalog = ValidatedThemes::resolve(ThemeSelection::Auto, None).unwrap();
    assert!(catalog.is_auto());
    // Initial selection before background detection is Dark
    let initial = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(initial.selection(), ThemeSelection::Dark);

    // Light background detection updates selection to Light
    let choice = catalog.apply_auto_background(Some(Rgb(255, 255, 255)));
    assert_eq!(choice, ThemeChoice::Light);
    let updated = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(updated.selection(), ThemeSelection::Light);

    // Dark background detection updates selection to Dark
    let choice = catalog.apply_auto_background(Some(Rgb(0, 0, 0)));
    assert_eq!(choice, ThemeChoice::Dark);
    let updated = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(updated.selection(), ThemeSelection::Dark);

    // None background detection (timeout or fallback) selects Dark
    let choice = catalog.apply_auto_background(None);
    assert_eq!(choice, ThemeChoice::Dark);
    let updated = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(updated.selection(), ThemeSelection::Dark);
}

#[test]
fn non_auto_catalog_ignores_apply_auto_background() {
    let mut catalog = ValidatedThemes::resolve(ThemeSelection::Light, None).unwrap();
    assert!(!catalog.is_auto());
    let initial = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(initial.selection(), ThemeSelection::Light);

    // Applying background on a non-auto catalog is a no-op
    let choice = catalog.apply_auto_background(Some(Rgb(0, 0, 0)));
    assert_eq!(choice, ThemeChoice::Light);
    let untouched = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(untouched.selection(), ThemeSelection::Light);
}

#[test]
fn auto_selection_with_custom_definition_validates_custom_and_defaults_to_dark() {
    let definition = ThemeDefinition::new(ThemeChoice::Light);
    let catalog = ValidatedThemes::resolve(ThemeSelection::Auto, Some(&definition)).unwrap();
    assert!(catalog.is_auto());
    let initial = catalog.selected_theme(true, ColorDepth::TrueColor);
    // Selection is Dark, but custom definition is validated and preserved
    assert_eq!(initial.selection(), ThemeSelection::Dark);

    // Bad custom definition is refused even under auto selection
    let bad = ThemeDefinition::new(ThemeChoice::Dark).with_override(Token::Text, Rgb(0, 0, 0));
    assert!(ValidatedThemes::resolve(ThemeSelection::Auto, Some(&bad)).is_err());
}

#[test]
fn field_industrial_preset_validates_and_clears_all_contrast_matrix_roles() {
    let toml = r##"
        [ui]
        theme = "custom"

        [theme]
        extends = "dark"
        focus = "#FF6A00"
        warning = "#F59E0B"
        success = "#10B981"
        border = "#2E3547"
        header = "#F4F3EF"
        syntax-keyword = "#82AAFF"
    "##;
    let (selection, definition) = lower(toml).expect("valid TOML");
    assert_eq!(selection, ThemeSelection::Custom);
    let definition = definition.expect("custom definition present");
    let catalog = ValidatedThemes::resolve(selection, Some(&definition))
        .expect("field industrial preset clears all contrast matrix rules");
    let theme = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(theme.selection(), ThemeSelection::Custom);
    assert_eq!(theme.rgb(Token::Focus), Rgb(0xFF, 0x6A, 0x00));
    assert_eq!(theme.rgb(Token::Warning), Rgb(0xF5, 0x9E, 0x0B));
    assert_eq!(theme.rgb(Token::Success), Rgb(0x10, 0xB9, 0x81));
    assert_eq!(theme.rgb(Token::Border), Rgb(0x2E, 0x35, 0x47));
    assert_eq!(theme.rgb(Token::Header), Rgb(0xF4, 0xF3, 0xEF));
    assert_eq!(theme.rgb(Token::SyntaxKeyword), Rgb(0x82, 0xAA, 0xFF));
}

#[test]
fn field_industrial_builtin_selection_and_extends_resolve_cleanly() {
    let (selection, definition) = lower("[ui]\ntheme = \"field-industrial\"\n").unwrap();
    assert_eq!(selection, ThemeSelection::FieldIndustrial);
    assert!(definition.is_none());
    let catalog = ValidatedThemes::resolve(selection, definition.as_ref()).unwrap();
    let active = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(active.selection(), ThemeSelection::FieldIndustrial);
    assert_eq!(
        active.rgb(Token::Focus),
        Theme::new(ThemeChoice::FieldIndustrial, true).rgb(Token::Focus)
    );

    let (selection, definition) =
        lower("[ui]\ntheme = \"custom\"\n[theme]\nextends = \"field-industrial\"\n").unwrap();
    assert_eq!(selection, ThemeSelection::Custom);
    let definition = definition.expect("definition present");
    assert_eq!(definition.base(), ThemeChoice::FieldIndustrial);
    let catalog = ValidatedThemes::resolve(selection, Some(&definition)).unwrap();
    let custom = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(custom.selection(), ThemeSelection::Custom);
    for token in Token::ALL {
        assert_eq!(
            custom.rgb(*token),
            Theme::new(ThemeChoice::FieldIndustrial, true).rgb(*token)
        );
    }
}

#[test]
fn material_builtin_selection_and_extends_resolve_cleanly() {
    let (selection, definition) = lower("[ui]\ntheme = \"material\"\n").unwrap();
    assert_eq!(selection, ThemeSelection::Material);
    assert!(definition.is_none());
    let catalog = ValidatedThemes::resolve(selection, definition.as_ref()).unwrap();
    let active = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(active.selection(), ThemeSelection::Material);
    assert_eq!(
        active.rgb(Token::Focus),
        Theme::new(ThemeChoice::Material, true).rgb(Token::Focus)
    );

    let (selection, definition) =
        lower("[ui]\ntheme = \"custom\"\n[theme]\nextends = \"material\"\n").unwrap();
    assert_eq!(selection, ThemeSelection::Custom);
    let definition = definition.expect("definition present");
    assert_eq!(definition.base(), ThemeChoice::Material);
    let catalog = ValidatedThemes::resolve(selection, Some(&definition)).unwrap();
    let custom = catalog.selected_theme(true, ColorDepth::TrueColor);
    assert_eq!(custom.selection(), ThemeSelection::Custom);
    for token in Token::ALL {
        assert_eq!(
            custom.rgb(*token),
            Theme::new(ThemeChoice::Material, true).rgb(*token)
        );
    }
}

#[test]
fn atelier_and_paper_builtin_selections_and_extends_resolve_cleanly() {
    for (name, choice, expected_selection) in [
        ("atelier", ThemeChoice::Atelier, ThemeSelection::Atelier),
        ("paper", ThemeChoice::Paper, ThemeSelection::Paper),
    ] {
        let (selection, definition) = lower(&format!("[ui]\ntheme = \"{name}\"\n")).unwrap();
        assert_eq!(selection, expected_selection);
        assert!(definition.is_none());
        let catalog = ValidatedThemes::resolve(selection, definition.as_ref()).unwrap();
        let active = catalog.selected_theme(true, ColorDepth::TrueColor);
        assert_eq!(active.selection(), expected_selection);
        assert_eq!(
            active.rgb(Token::Focus),
            Theme::new(choice, true).rgb(Token::Focus)
        );

        let (selection, definition) = lower(&format!(
            "[ui]\ntheme = \"custom\"\n[theme]\nextends = \"{name}\"\n"
        ))
        .unwrap();
        assert_eq!(selection, ThemeSelection::Custom);
        let definition = definition.expect("definition present");
        assert_eq!(definition.base(), choice);
        let catalog = ValidatedThemes::resolve(selection, Some(&definition)).unwrap();
        let custom = catalog.selected_theme(true, ColorDepth::TrueColor);
        assert_eq!(custom.selection(), ThemeSelection::Custom);
        for token in Token::ALL {
            assert_eq!(custom.rgb(*token), Theme::new(choice, true).rgb(*token));
        }
    }
}

#[test]
fn theme_for_selection_switches_builtins_and_respects_custom_presence() {
    let catalog = ValidatedThemes::resolve(ThemeSelection::Atelier, None).unwrap();
    assert!(!catalog.has_custom());
    let base = catalog.selected_theme(true, ColorDepth::Indexed256);

    let paper = catalog
        .theme_for_selection(ThemeSelection::Paper, &base)
        .expect("paper resolves");
    assert_eq!(paper.selection(), ThemeSelection::Paper);
    assert_eq!(paper.depth, ColorDepth::Indexed256);
    assert!(paper.color);

    let auto = catalog
        .theme_for_selection(ThemeSelection::Auto, &base)
        .expect("auto resolves");
    assert_eq!(auto.selection(), ThemeSelection::Dark);
    assert!(
        catalog
            .theme_for_selection(ThemeSelection::Custom, &base)
            .is_none()
    );

    let (_, def) = lower("[ui]\ntheme = \"custom\"\n[theme]\nextends = \"dark\"\n").unwrap();
    let custom_catalog = ValidatedThemes::resolve(ThemeSelection::Custom, def.as_ref()).unwrap();
    assert!(custom_catalog.has_custom());
    let resolved_custom = custom_catalog
        .theme_for_selection(ThemeSelection::Custom, &base)
        .expect("custom resolves when defined");
    assert_eq!(resolved_custom.selection(), ThemeSelection::Custom);
}
