//! Focused tests for the header's connecting and failure wording.
//!
//! The header owns the facts that change rarely but matter constantly. These
//! tests pin the connecting step vocabulary, the elapsed time it adds once the
//! runtime reports one, and the failed stage a failure must name. Every
//! assertion is on words, because the meaning has to survive colour off and the
//! ASCII glyph tier.

use super::{render_compact_header, render_header};
use crate::app::model::{ConnectingStep, ConnectionState, Model};
use crate::config::ThemeChoice;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::ui::glyphs::{GlyphTier, Glyphs};
use crate::ui::keymap::Keymap;
use crate::ui::layout::{Presentation, buffer_to_string};
use crate::ui::theme::{ColorDepth, Theme, Token};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::time::Duration;

fn presentation(tier: GlyphTier, depth: ColorDepth) -> Presentation {
    Presentation::new(
        Theme::new(ThemeChoice::Dark, depth != ColorDepth::None).with_depth(depth),
        Glyphs::new(tier),
        false,
    )
}

/// A model mid-connection, with the runtime having reported one stage.
fn connecting(step: ConnectingStep) -> Model {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connecting {
        step,
        target: "app@localhost:5432/orders".into(),
    };
    model.connecting_step = Some(step);
    model
}

fn header_text(model: &Model, presentation: &Presentation, width: u16) -> String {
    let area = Rect::new(0, 0, width, 1);
    let mut buf = Buffer::empty(area);
    render_header(model, presentation, area, &mut buf);
    buffer_to_string(&buf)
}

fn diagnostic() -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Connection,
        "certificate verify failed",
        "opening the connection",
    )
}

#[test]
fn a_connecting_header_names_the_step_the_target_and_the_elapsed_time() {
    let mut model = connecting(ConnectingStep::ServerHandshake);
    model.running_for = Some(Duration::from_millis(1500));
    let text = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(text.contains("server handshake"), "{text}");
    assert!(text.contains("app@localhost:5432/orders"), "{text}");
    assert!(
        text.contains("1.5 s"),
        "the elapsed connecting time is shown: {text}"
    );
}

#[test]
fn the_connecting_header_names_exactly_one_current_step() {
    let model = connecting(ConnectingStep::TlsHandshake);
    let text = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(text.contains("TLS handshake"), "{text}");
    for absent in [
        "resolving profile",
        "acquiring credential",
        "server handshake",
        "loading catalogue",
    ] {
        assert!(
            !text.contains(absent),
            "a stage the runtime did not report appeared: {absent}\n{text}"
        );
    }
}

#[test]
fn a_connecting_header_omits_the_elapsed_time_until_one_is_reported() {
    let model = connecting(ConnectingStep::LoadingCatalogue);
    let text = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(text.contains("loading catalogue"), "{text}");
    assert!(
        !text.contains("0.0 s"),
        "no elapsed time was invented before the runtime reported one: {text}"
    );
}

#[test]
fn a_failed_connection_names_the_stage_it_failed_in() {
    let mut model = connecting(ConnectingStep::TlsHandshake);
    model.connection = ConnectionState::Failed(Box::new(diagnostic()));
    let text = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(text.contains("failed during TLS handshake"), "{text}");
    assert!(
        !text.contains("complete") && !text.contains("completed"),
        "no stage may be called complete: {text}"
    );
    for absent in [
        "resolving profile",
        "acquiring credential",
        "server handshake",
        "loading catalogue",
    ] {
        assert!(
            !text.contains(absent),
            "another stage appeared: {absent}\n{text}"
        );
    }
}

/// The server has answered by asking, so nothing has failed yet, and the user has
/// already said what this database is.
#[test]
fn a_header_that_waits_for_a_password_says_so_beside_the_known_classification() {
    use crate::connection::Environment;

    for tier in [GlyphTier::Ascii, GlyphTier::Unicode] {
        let presentation = presentation(tier, ColorDepth::None);
        let both = |model: &Model| {
            let area = Rect::new(0, 0, 100, 1);
            let mut buf = Buffer::empty(area);
            render_compact_header(model, &presentation, area, &mut buf);
            [
                header_text(model, &presentation, 120),
                buffer_to_string(&buf),
            ]
        };
        for (environment, badge) in [
            (Some(Environment::Production), Some("[PROD]")),
            (Some(Environment::Staging), Some("[STAGING]")),
            (Some(Environment::Development), Some("[DEV]")),
            (Some(Environment::Unclassified), Some("[UNCLASSIFIED]")),
            (None, None),
        ] {
            let mut model = connecting(ConnectingStep::ServerHandshake);
            model.target_environment = environment;
            let connecting = both(&model);
            model.connection = ConnectionState::Failed(Box::new(diagnostic()));
            model.password_prompt = Some(crate::app::model::PasswordPrompt::new("app", "asked"));
            let waiting = both(&model);
            // Esc closes the prompt, and then the attempt has failed.
            model.password_prompt = None;
            let failed = both(&model);

            for text in &waiting {
                assert!(text.contains("Waiting for password"), "{text}");
                assert!(!text.contains("ailed"), "{text}");
            }
            for text in &failed {
                assert!(text.contains("Connection failed"), "{text}");
                assert!(text.contains("failed during server handshake"), "{text}");
                assert!(!text.contains("Waiting"), "{text}");
            }
            for text in connecting.iter().chain(&waiting).chain(&failed) {
                match badge {
                    Some(badge) => assert!(text.contains(badge), "{badge}: {text}"),
                    None => {
                        let rest = text.replace("[Editor]", "");
                        assert!(!rest.contains('['), "a guess: {text}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_failed_connection_shows_the_step_beside_the_unchanged_diagnostic() {
    let diagnostic = diagnostic();
    let mut model = connecting(ConnectingStep::TlsHandshake);
    model.error = Some(diagnostic.clone());
    model.connection = ConnectionState::Failed(Box::new(diagnostic));
    let text = crate::ui::layout::render_to_string(
        &model,
        &Keymap::new(),
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        100,
        30,
    );
    assert!(text.contains("failed during TLS handshake"), "{text}");
    assert!(
        text.contains("certificate verify failed"),
        "the diagnostic wording changed: {text}"
    );
    assert!(text.contains("While: opening the connection"), "{text}");
}

#[test]
fn the_connecting_header_keeps_its_words_at_every_tier_and_depth() {
    let model = connecting(ConnectingStep::AcquiringCredential);
    for (label, presentation) in [
        (
            "truecolor",
            presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        ),
        (
            "256",
            presentation(GlyphTier::Unicode, ColorDepth::Indexed256),
        ),
        ("16", presentation(GlyphTier::Ascii, ColorDepth::Basic16)),
        ("none", presentation(GlyphTier::Ascii, ColorDepth::None)),
    ] {
        let text = header_text(&model, &presentation, 120);
        assert!(text.contains("acquiring credential"), "{label}: {text}");
        assert!(
            text.contains("app@localhost:5432/orders"),
            "{label}: {text}"
        );
        if presentation.glyphs.is_ascii() {
            assert!(
                text.is_ascii(),
                "{label}: non-ASCII reached ASCII mode: {text:?}"
            );
        }
    }
}

#[test]
fn the_compact_header_still_names_the_connecting_step() {
    let model = connecting(ConnectingStep::ServerHandshake);
    let area = Rect::new(0, 0, 100, 1);
    let mut buf = Buffer::empty(area);
    render_compact_header(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        area,
        &mut buf,
    );
    let text = buffer_to_string(&buf);
    assert!(text.contains("server handshake"), "{text}");
    assert!(text.contains("app@localhost:5432/orders"), "{text}");
    assert!(
        !text.contains("not connected"),
        "the compact header contradicted the connecting state: {text}"
    );
}

#[test]
fn compact_connection_loss_precedes_the_target_and_keeps_safety_and_menu() {
    use crate::connection::Environment;
    use crate::query::result::TransactionState;
    use crate::ui::widgets::{Region, region_at};

    let mut model = connected_model(Environment::Unclassified);
    model.size = (40, 8);
    model.mouse_enabled = false;
    model.transaction = TransactionState::Unknown;
    let ConnectionState::Connected(mut info) = model.connection else {
        unreachable!("the fixture was connected");
    };
    let target = "reporting_reader@warehouse-replica-02.internal:5432/analytics";
    info.target = target.into();
    model.connection = ConnectionState::Lost { info };

    let p = presentation(GlyphTier::Ascii, ColorDepth::None);
    let render =
        |model: &Model| crate::ui::layout::render_to_string(model, &Keymap::new(), &p, 40, 8);
    let text = render(&model);
    let header = text.lines().next().unwrap();
    assert!(header.starts_with("Connection lost"), "{header}");
    assert!(!header.contains(target), "{header}");
    let wide = header_text(&model, &p, 140);
    assert!(
        wide.contains(&format!("{target} (connection lost)")),
        "{wide}"
    );

    let ConnectionState::Lost { info } = &mut model.connection else {
        unreachable!("the fixture lost its connection");
    };
    info.environment = Environment::Staging;
    info.read_only = true;
    model.mouse_enabled = true;
    let text = render(&model);
    let header = text.lines().next().unwrap();
    assert_eq!(
        header.split_whitespace().collect::<Vec<_>>().join(" "),
        "[STAGING] [READ ONLY] Offline [Menu]"
    );
    let area = Rect::new(0, 0, 40, 8);
    assert_eq!(region_at(&model, area, 33, 0), Some(Region::Header));
    assert_eq!(region_at(&model, area, 34, 0), Some(Region::PaletteOpen));
    assert_eq!(region_at(&model, area, 39, 0), Some(Region::PaletteOpen));
}

#[test]
fn every_pre_connection_frame_paints_the_whole_shell() {
    let mut model = connecting(ConnectingStep::ResolvingProfile);
    model.running_for = Some(Duration::from_millis(400));
    let text = crate::ui::layout::render_to_string(
        &model,
        &Keymap::new(),
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
        30,
    );
    assert!(text.contains("resolving profile"), "{text}");
    assert!(
        text.contains("0.4 s"),
        "the connecting elapsed time is painted in the shell: {text}"
    );
    assert!(
        text.contains("Objects"),
        "the object pane frame is painted: {text}"
    );
    assert!(
        text.contains("Editor"),
        "the editor pane frame is painted: {text}"
    );
    assert!(
        text.contains("Results"),
        "the results pane frame is painted: {text}"
    );
    let footer = text.lines().last().unwrap_or("");
    assert!(
        footer.contains("Connecting")
            && !footer.contains("Ready")
            && !footer.contains("Autocommit"),
        "the footer truthfully shows Connecting while opening: {text}"
    );
    assert!(
        text.contains("Quit"),
        "a visible way to quit is offered while connecting: {text}"
    );
}

#[test]
fn the_elapsed_clock_survives_reduced_depth_and_ascii() {
    let mut model = connecting(ConnectingStep::ServerHandshake);
    model.running_for = Some(Duration::from_millis(1500));
    for (tier, depth) in [
        (GlyphTier::Ascii, ColorDepth::Basic16),
        (GlyphTier::Ascii, ColorDepth::None),
    ] {
        let text = header_text(&model, &presentation(tier, depth), 120);
        assert!(
            text.contains("server handshake"),
            "{tier:?}/{depth:?}: {text}"
        );
        assert!(text.contains("1.5 s"), "{tier:?}/{depth:?}: {text}");
    }
}

fn connected_model(env: crate::connection::Environment) -> Model {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(Box::new(crate::postgres::SessionInfo {
        target: "app@localhost:5432/orders".into(),
        database: "orders".into(),
        user: "app".into(),
        server_version: "16.1".into(),
        backend_pid: "12345".into(),
        tls: crate::postgres::TlsState::Active {
            mode: crate::connection::SslMode::VerifyFull,
            version: "TLSv1.3".into(),
            cipher: "TLS_AES_256_GCM_SHA384".into(),
            key_exchange: crate::postgres::KeyExchange::Unknown,
        },
        read_only: false,
        search_path: "public".into(),
        environment: env,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    }));
    model
}

#[test]
fn us8_header_suppresses_tx_idle_and_tls_steady_state() {
    let mut model = connected_model(crate::connection::Environment::Local);
    model.transaction = crate::query::result::TransactionState::Autocommit;
    let text = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        !text.contains("tx: idle"),
        "tx: idle must be suppressed: {text}"
    );
    assert!(
        !text.contains("Autocommit"),
        "routine autocommit must be suppressed: {text}"
    );
    assert!(
        !text.contains("TLSv1.3"),
        "steady-state TLS must be suppressed: {text}"
    );
    assert!(
        !text.contains("verify-full"),
        "steady-state TLS must be suppressed: {text}"
    );
    assert!(
        !text.contains("tls:"),
        "tls: must not appear in steady state header: {text}"
    );
}

#[test]
fn us8_header_displays_non_idle_transactions_as_capsules() {
    let mut model = connected_model(crate::connection::Environment::Local);
    model.transaction = crate::query::result::TransactionState::Open;
    let text = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        text.contains("[TX ACTIVE]"),
        "in-transaction must show [TX ACTIVE]: {text}"
    );

    model.transaction = crate::query::result::TransactionState::Failed;
    let text_failed = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        text_failed.contains("[TX FAILED]"),
        "failed transaction must show [TX FAILED]: {text_failed}"
    );
}

#[test]
fn us8_header_suppresses_completed_elapsed_under_200ms_and_shows_at_or_above() {
    let mut model = connected_model(crate::connection::Environment::Local);
    // Under 200 ms: suppressed
    model.last_elapsed = Some(Duration::from_millis(150));
    let text = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        !text.contains("150"),
        "elapsed < 200ms must be omitted: {text}"
    );

    // At 200 ms: displayed
    model.last_elapsed = Some(Duration::from_millis(200));
    let text_200 = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        text_200.contains("200 ms"),
        "elapsed >= 200ms must be rendered: {text_200}"
    );
    // The unit is spaced exactly as the Results summary spaces it.
    assert!(!text_200.contains("200ms"), "{text_200}");

    // Running duration: always displayed regardless of duration
    model.running_for = Some(Duration::from_millis(50));
    model.phase = crate::app::QueryPhase::Running {
        job: crate::query::JobId(1),
        statements: 1,
    };
    let text_running = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        text_running.contains("0.0 s") || text_running.contains("0.1 s"),
        "live running_for must be rendered: {text_running}"
    );

    // The ticker's last tick can land after the work ended.
    model.phase = crate::app::QueryPhase::Idle;
    let text_idle = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        text_idle.contains("200 ms") && !text_idle.contains("0.0 s"),
        "an idle header must not show a running clock: {text_idle}"
    );
}

#[test]
fn us8_header_capsule_styles_truecolor_indexed256_and_fallback() {
    let mut model = connected_model(crate::connection::Environment::Production);
    model.transaction = crate::query::result::TransactionState::Open;
    if let ConnectionState::Connected(ref mut info) = model.connection {
        info.read_only = true;
    }

    // TrueColor with color on: filled capsules
    let area = Rect::new(0, 0, 120, 1);
    let mut buf = Buffer::empty(area);
    render_header(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        area,
        &mut buf,
    );
    let text = buffer_to_string(&buf);
    assert!(text.contains("[PROD]"), "{text}");
    assert!(text.contains("[READ ONLY]"), "{text}");
    assert!(text.contains("[TX ACTIVE]"), "{text}");

    // Basic16: fallback without painted background fill
    let mut buf_16 = Buffer::empty(area);
    render_header(
        &model,
        &presentation(GlyphTier::Ascii, ColorDepth::Basic16),
        area,
        &mut buf_16,
    );
    let text_16 = buffer_to_string(&buf_16);
    assert!(text_16.contains("[PROD]"), "{text_16}");
    assert!(text_16.contains("[READ ONLY]"), "{text_16}");
    assert!(text_16.contains("[TX ACTIVE]"), "{text_16}");

    // Routine LOCAL keeps quiet muted style without filled background
    let model_local = connected_model(crate::connection::Environment::Local);
    let mut buf_local = Buffer::empty(area);
    render_header(
        &model_local,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        area,
        &mut buf_local,
    );
    let text_local = buffer_to_string(&buf_local);
    assert!(text_local.contains("[LOCAL]"), "{text_local}");
}

#[test]
fn us8_header_left_identity_and_right_context_alignment() {
    let mut model = connected_model(crate::connection::Environment::Local);
    model.transaction = crate::query::result::TransactionState::Open;

    // Wide: right group is aligned towards right edge
    let area_wide = Rect::new(0, 0, 100, 1);
    let mut buf_wide = Buffer::empty(area_wide);
    render_header(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        area_wide,
        &mut buf_wide,
    );
    let text_wide = buffer_to_string(&buf_wide);
    assert!(text_wide.contains("Ignatius"), "{text_wide}");
    assert!(text_wide.contains("[TX ACTIVE]"), "{text_wide}");

    let tx_idx = text_wide.find("[TX ACTIVE]").unwrap();
    assert!(
        tx_idx > 60,
        "right group should be right-aligned in wide terminal, found at {tx_idx}: {text_wide}"
    );

    // Narrow: left identity takes priority
    let area_narrow = Rect::new(0, 0, 40, 1);
    let mut buf_narrow = Buffer::empty(area_narrow);
    render_header(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        area_narrow,
        &mut buf_narrow,
    );
    let text_narrow = buffer_to_string(&buf_narrow);
    assert!(
        text_narrow.contains("Ignatius"),
        "product name must be preserved at 40 cols: {text_narrow}"
    );
}

#[test]
fn header_renders_surface_alt_statusbar_and_semantic_connection_spans() {
    let model = connected_model(crate::connection::Environment::Local);
    let pres = presentation(GlyphTier::Unicode, ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 100, 1);
    let mut buf = Buffer::empty(area);
    render_header(&model, &pres, area, &mut buf);

    let surface_alt_bg = pres.theme.surface(Token::SurfaceAlt).bg.unwrap();
    // Verify background of first cell is SurfaceAlt
    assert_eq!(buf[(0, 0)].bg, surface_alt_bg);

    // Text string is preserved exactly
    let text = buffer_to_string(&buf);
    assert!(text.contains("Ignatius:"));
    assert!(text.contains("app@localhost:5432/orders"));

    // Check cells for semantic connection target
    // "app" should have Token::Info fg
    let app_col = text[..text.find("app").unwrap()].chars().count() as u16;
    let expected_info_fg = pres.theme.color(Token::Info).unwrap();
    assert_eq!(buf[(app_col, 0)].fg, expected_info_fg);

    // "@" should have Token::Muted fg
    let at_col = text[..text.find("@localhost").unwrap()].chars().count() as u16;
    let expected_muted_fg = pres.theme.color(Token::Muted).unwrap();
    assert_eq!(buf[(at_col, 0)].fg, expected_muted_fg);

    // "orders" should have Token::Header fg
    let orders_col = text[..text.rfind("orders").unwrap()].chars().count() as u16;
    let expected_header_fg = pres.theme.color(Token::Header).unwrap();
    assert_eq!(buf[(orders_col, 0)].fg, expected_header_fg);
}

#[test]
fn header_separates_left_posture_and_right_telemetry_when_width_permits() {
    let mut model = connected_model(crate::connection::Environment::Production);
    model.transaction = crate::query::result::TransactionState::Open;

    let text_unicode = header_text(
        &model,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        text_unicode.contains("\u{2502} [TX ACTIVE]"),
        "Unicode header should separate telemetry with vertical bar: {text_unicode}"
    );
    assert!(text_unicode.contains("[PROD]"), "{text_unicode}");

    let text_ascii = header_text(
        &model,
        &presentation(GlyphTier::Ascii, ColorDepth::None),
        120,
    );
    assert!(text_ascii.is_ascii(), "{text_ascii:?}");
    assert!(
        text_ascii.contains("| [TX ACTIVE]"),
        "ASCII header should separate telemetry with pipe: {text_ascii}"
    );

    // When there is no right telemetry group, no stray separator is shown.
    let quiet = connected_model(crate::connection::Environment::Local);
    let text_quiet = header_text(
        &quiet,
        &presentation(GlyphTier::Unicode, ColorDepth::TrueColor),
        120,
    );
    assert!(
        !text_quiet.contains('\u{2502}') && !text_quiet.contains('|'),
        "empty right telemetry should omit separator: {text_quiet}"
    );
}

#[test]
fn header_brand_badge_uses_theme_keycap_and_padded_capsules_across_depths() {
    use ratatui::style::{Color, Modifier};

    let mut model = connected_model(crate::connection::Environment::Production);
    if let ConnectionState::Connected(info) = &mut model.connection {
        info.read_only = true;
    }
    model.transaction = crate::query::result::TransactionState::Open;

    let pres = presentation(GlyphTier::Unicode, ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 120, 1);
    let mut buf = Buffer::empty(area);
    render_header(&model, &pres, area, &mut buf);
    let text = buffer_to_string(&buf);

    assert!(text.contains("Ignatius:"), "{text}");
    assert!(text.contains(" [PROD] "), "{text}");
    assert!(text.contains(" [READ ONLY] "), "{text}");
    assert!(text.contains(" [TX ACTIVE] "), "{text}");

    let brand_col = text[..text.find("Ignatius:").unwrap()].chars().count() as u16;
    let keycap = pres.theme.keycap(Token::Header);
    assert_eq!(buf[(brand_col, 0)].fg, keycap.fg.unwrap());
    assert_eq!(buf[(brand_col, 0)].bg, keycap.bg.unwrap());
    assert!(buf[(brand_col, 0)].modifier.contains(Modifier::BOLD));

    for (tier, depth) in [
        (GlyphTier::Ascii, ColorDepth::Basic16),
        (GlyphTier::Ascii, ColorDepth::None),
    ] {
        let low = presentation(tier, depth);
        let mut low_buf = Buffer::empty(area);
        render_header(&model, &low, area, &mut low_buf);
        let low_text = buffer_to_string(&low_buf);
        assert!(low_text.is_ascii(), "{depth:?}: {low_text:?}");
        assert!(low_text.contains("Ignatius:"), "{low_text}");
        assert!(low_text.contains(" [PROD] "), "{low_text}");
        let col = low_text[..low_text.find("Ignatius:").unwrap()]
            .chars()
            .count() as u16;
        assert_eq!(low_buf[(col, 0)].bg, Color::Reset);
        assert_eq!(low_buf[(0, 0)].bg, Color::Reset);
    }
}

/// A read-only session inside a failed transaction, with every decoration the
/// header can carry, so a short row has to choose.
fn crowded_in(environment: crate::connection::Environment) -> Model {
    let mut model = connected_model(environment);
    if let ConnectionState::Connected(info) = &mut model.connection {
        info.read_only = true;
        info.target = "reporting_reader@warehouse-replica-02.internal:5432/analytics".into();
        info.database = "analytics".into();
    }
    model.transaction = crate::query::result::TransactionState::Failed;
    model.credential_provider = Some("entra".into());
    model.history_note = Some("not recorded");
    model.last_elapsed = Some(Duration::from_millis(1250));
    model
}

fn crowded_model() -> Model {
    crowded_in(crate::connection::Environment::Production)
}

/// Each environment the sweeps cover, with the safety capsules it must keep.
fn crowded_environments() -> Vec<(crate::connection::Environment, Vec<&'static str>)> {
    use crate::connection::Environment;
    vec![
        (
            Environment::Production,
            vec!["[PROD]", "[READ ONLY]", "[TX FAILED]"],
        ),
        (
            Environment::Staging,
            vec!["[STAGING]", "[READ ONLY]", "[TX FAILED]"],
        ),
        (
            Environment::Unclassified,
            vec!["[READ ONLY]", "[TX FAILED]"],
        ),
        (
            Environment::Custom("customer-facing-analytics-eu-west-2-blue".into()),
            vec!["[READ ONLY]", "[TX FAILED]"],
        ),
    ]
}

/// Every bracket opened is closed, so no capsule or label was clipped.
fn brackets_balance(text: &str) -> bool {
    text.matches('[').count() == text.matches(']').count()
}

#[test]
fn safety_markers_survive_every_header_width_before_any_decoration() {
    for (environment, markers) in crowded_environments() {
        let model = crowded_in(environment.clone());
        for tier in [GlyphTier::Ascii, GlyphTier::Unicode, GlyphTier::Nerd] {
            for (reduced_motion, density) in [
                (false, crate::config::Density::Comfortable),
                (true, crate::config::Density::Comfortable),
                (false, crate::config::Density::Compact),
            ] {
                let mut p = presentation(tier, ColorDepth::TrueColor).with_density(density);
                p.reduced_motion = reduced_motion;
                for width in 40u16..=200 {
                    let text = header_text(&model, &p, width);
                    for marker in &markers {
                        assert!(
                            text.contains(marker),
                            "{environment:?} {tier:?} width {width}: {marker} was dropped: {text:?}"
                        );
                    }
                    assert!(
                        brackets_balance(&text),
                        "{environment:?} {tier:?} width {width}: something was clipped: {text:?}"
                    );
                }
            }
        }
    }

    // A long custom label is bounded to a readable prefix even on a wide row.
    let p = presentation(GlyphTier::Unicode, ColorDepth::TrueColor);
    let custom = crowded_in(crate::connection::Environment::Custom(
        "customer-facing-analytics-eu-west-2-blue".into(),
    ));
    let wide = header_text(&custom, &p, 200);
    assert!(wide.contains("[CUSTOMER-FACI\u{2026}]"), "{wide}");

    // A wide row keeps everything; a narrower one sheds decoration first.
    let wide = header_text(&crowded_model(), &p, 200);
    for word in ["Ignatius", "analytics", "[auth: entra]", "1250 ms"] {
        assert!(wide.contains(word), "{word}: {wide}");
    }
    let narrow = header_text(&crowded_model(), &p, 80);
    assert!(!narrow.contains("[auth: entra]"), "{narrow}");
    assert!(narrow.contains("Ignatius"), "{narrow}");
    assert!(narrow.contains("analytics"), "the database stays: {narrow}");
}

#[test]
fn a_running_watch_loop_outlasts_the_full_target() {
    let mut model = connected_model(crate::connection::Environment::Production);
    if let ConnectionState::Connected(info) = &mut model.connection {
        info.read_only = true;
        info.target =
            "reporting_reader@warehouse-replica-02.analytics.internal:5432/analytics".into();
        info.database = "analytics".into();
    }
    model.transaction = crate::query::result::TransactionState::Open;
    model.watch = Some(crate::app::model::WatchState {
        sql: "SELECT count(*) FROM orders".into(),
        interval_secs: 2,
        iteration: 7,
    });
    let p = presentation(GlyphTier::Unicode, ColorDepth::TrueColor);
    let wide = header_text(&model, &p, 140);
    assert!(wide.contains("[WATCH: 2s #7]"), "{wide}");
    assert!(wide.contains("(\\watch stop)"), "{wide}");
    for width in 40u16..=200 {
        let text = header_text(&model, &p, width);
        let watching = text.contains("[WATCH: 2s #7]");
        assert_eq!(
            watching,
            text.contains("(\\watch stop)"),
            "width {width}: the stop hint goes with the capsule: {text:?}"
        );
        if text.contains("warehouse-replica-02") {
            assert!(
                watching,
                "width {width}: the full target outlasted the loop: {text:?}"
            );
        }
        for marker in ["[PROD]", "[READ ONLY]", "[TX ACTIVE]"] {
            assert!(text.contains(marker), "width {width}: {marker}: {text:?}");
        }
    }
}

#[test]
fn the_compact_header_keeps_read_only_and_transaction_markers() {
    for (environment, markers) in crowded_environments() {
        let model = crowded_in(environment.clone());
        for density in [
            crate::config::Density::Comfortable,
            crate::config::Density::Compact,
        ] {
            for tier in [GlyphTier::Ascii, GlyphTier::Unicode] {
                let p = presentation(tier, ColorDepth::TrueColor).with_density(density);
                for width in 40u16..=100 {
                    let area = Rect::new(0, 0, width, 1);
                    let mut buf = Buffer::empty(area);
                    render_compact_header(&model, &p, area, &mut buf);
                    let text = buffer_to_string(&buf);
                    for marker in &markers {
                        assert!(
                            text.contains(marker),
                            "{environment:?} {density:?} {tier:?} width {width}: {marker}: {text:?}"
                        );
                    }
                    assert!(
                        brackets_balance(&text),
                        "{environment:?} {tier:?} width {width}: something was clipped: {text:?}"
                    );
                }
            }
        }
    }
    let p = presentation(GlyphTier::Unicode, ColorDepth::TrueColor);
    let mut open = crowded_model();
    open.transaction = crate::query::result::TransactionState::Open;
    let area = Rect::new(0, 0, 60, 1);
    let mut buf = Buffer::empty(area);
    render_compact_header(&open, &p, area, &mut buf);
    assert!(buffer_to_string(&buf).contains("[TX ACTIVE]"));
}

#[test]
fn wide_header_shows_active_savepoint_count_and_40x8_preserves_safety_capsules() {
    let mut model = crowded_in(crate::connection::Environment::Production);
    model.transaction = crate::query::result::TransactionState::Open;
    model.savepoints = vec!["sp1".to_owned(), "sp2".to_owned()];

    let wide = Rect::new(0, 0, 140, 1);
    let mut wide_buf = Buffer::empty(wide);
    let p_wide = presentation(GlyphTier::Unicode, ColorDepth::TrueColor);
    render_header(&model, &p_wide, wide, &mut wide_buf);
    let wide_text = buffer_to_string(&wide_buf);
    assert!(wide_text.contains("[TX ACTIVE]"), "{wide_text}");
    assert!(wide_text.contains("[sp: 2]"), "{wide_text}");

    // At 40x8 compact, [PROD], [READ ONLY], and [TX ACTIVE] must remain unclipped.
    let compact = Rect::new(0, 0, 40, 1);
    let mut compact_buf = Buffer::empty(compact);
    let p_ascii = presentation(GlyphTier::Ascii, ColorDepth::None);
    render_compact_header(&model, &p_ascii, compact, &mut compact_buf);
    let compact_text = buffer_to_string(&compact_buf);
    for marker in ["[PROD]", "[READ ONLY]", "[TX ACTIVE]"] {
        assert!(compact_text.contains(marker), "{compact_text}");
    }
    assert!(brackets_balance(&compact_text), "{compact_text}");
}
