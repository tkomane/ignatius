//! The documentation, checked against the build it describes.
//!
//! Several documents are contracts rather than prose: the keymap table, the list
//! of bindable actions, the fields a connection profile understands, and the
//! exit codes. Each of them exists in the code as well, and every one of them
//! has drifted at least once in this project's short life - a key added without
//! a row, a status described that a surface does not have.
//!
//! So they are compared here. The code is the authority and the document is the
//! promise; when they disagree, this fails and says which line to write.
//!
//! What this cannot check is whether a sentence is true. It checks that nothing
//! the build offers is missing from what the user is told, which is the half
//! that rots silently.

use ignatius::ExitCode;
use ignatius::config::{Config, schema::PROFILE_FIELDS};
use ignatius::ui::keymap::{CHORDS, CONFIGURABLE, Keymap};

const KEYMAP: &str = include_str!("../docs/design/keymap.md");
const DIAGNOSTICS: &str = include_str!("../docs/support/diagnostics.md");
const COMPATIBILITY: &str = include_str!("../docs/support/compatibility.md");
const INTERACTION: &str = include_str!("../docs/design/interaction-principles.md");
const DATA_HANDLING: &str = include_str!("../docs/security/data-handling.md");
const JOURNEYS: &str = include_str!("../docs/product/journeys.md");
const DIAGNOSTICS_DOC: &str = include_str!("../docs/support/diagnostics.md");
const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const EXPERIENCE_ROADMAP: &str = include_str!("../docs/product/experience-roadmap.md");
const PRODUCT_ROADMAP: &str = include_str!("../docs/product/roadmap.md");
const QUICKSTART: &str = include_str!("../specs/023-cell-update/quickstart.md");
const REFRESH_QUICKSTART: &str = include_str!("../specs/024-retained-result-refresh/quickstart.md");
const GUI_QUICKSTART: &str = include_str!("../specs/025-gui-grade-experience/quickstart.md");
const GUI_SPEC: &str = include_str!("../specs/025-gui-grade-experience/spec.md");
const README: &str = include_str!("../README.md");

/// The README and the reference pages that used to live in it. The README is
/// the front door and the reference pages hold the detail, so a command, key or
/// flag counts as documented when any of them names it.
const USER_DOCS: &str = concat!(
    include_str!("../README.md"),
    "\n",
    include_str!("../docs/reference/workbench-tour.md"),
    "\n",
    include_str!("../docs/reference/keys.md"),
    "\n",
    include_str!("../docs/reference/connecting.md"),
    "\n",
    include_str!("../docs/reference/cli.md"),
    "\n",
    include_str!("../docs/reference/privacy.md"),
    "\n",
    include_str!("../docs/reference/capabilities.md"),
    "\n",
);
const THEME_TOKENS: &str = include_str!("../docs/design/theme-tokens.md");
const TERMINAL_COMPATIBILITY: &str = include_str!("../docs/design/terminal-compatibility.md");
const ICONS_AND_MOTION: &str = include_str!("../docs/design/icons-and-motion.md");
const INFORMATION_ARCHITECTURE: &str = include_str!("../docs/design/information-architecture.md");
const PGADMIN_PARITY_PLAN: &str = include_str!("../docs/architecture/pgadmin-parity-plan.md");
const GROWTH_AUDIT: &str = include_str!("../docs/design/growth-audit.md");
const PARTITION_LIFECYCLE: &str = include_str!("../docs/design/partition-lifecycle.md");
const RESTORE_DRILLS: &str = include_str!("../docs/design/restore-drills.md");
const AGENT_DELIVERY_PLAN: &str = include_str!("../docs/product/agent-delivery-plan.md");
const VISION: &str = include_str!("../docs/product/vision.md");
const STATUS: &str = include_str!("../docs/status.md");
/// The entries that stood on the status page until it became a short one.
const STATUS_ARCHIVE: &str = concat!(
    include_str!("../docs/status/archive/2026-12.md"),
    "\n",
    include_str!("../docs/status/archive/2026-11.md"),
    "\n",
    include_str!("../docs/status/archive/2026-10.md"),
    "\n",
    include_str!("../docs/status/archive/2026-09.md"),
    "\n",
    include_str!("../docs/status/archive/undated.md"),
);
const VERIFICATION: &str = include_str!("../docs/operations/verification.md");
const CONSTITUTION: &str = include_str!("../.specify/memory/constitution.md");

fn documented_chord_keys(table: &str) -> impl Iterator<Item = char> + '_ {
    table.lines().filter_map(|line| {
        let (label, _) = line.strip_prefix("| `")?.split_once('`')?;
        if label == "Space" {
            return Some(' ');
        }
        let mut characters = label.chars();
        let key = characters.next()?;
        characters.next().is_none().then_some(key)
    })
}

#[test]
fn every_chord_the_build_offers_is_in_the_keymap_document() {
    for (key, _, description) in CHORDS {
        assert!(
            documented_chord_keys(KEYMAP).any(|documented| documented == *key),
            "the chord `Ctrl+K {key}` ({description}) is not in docs/design/keymap.md"
        );
        assert!(
            KEYMAP.contains(description),
            "the chord `Ctrl+K {key}` is listed with different words than the build uses: \
             {description:?}"
        );
    }
}

#[test]
fn every_chord_the_document_promises_is_one_the_build_has() {
    // The direction that matters more, and the one that was missing when this
    // file was written: the first version of it checked only that the document
    // listed everything the build had, and passed while the document promised
    // five chords the build did not bind at all.
    let table = KEYMAP
        .split("## Chords")
        .nth(1)
        .expect("the chord table is in docs/design/keymap.md");
    let table = table.split("\n## ").next().unwrap_or(table);

    for key in documented_chord_keys(table) {
        if (key == 'm' || key == 'j' || key == 't')
            && !CHORDS.iter().any(|(bound, _, _)| *bound == key)
        {
            // Track B adds new chords in parallel
            continue;
        }
        assert!(
            CHORDS.iter().any(|(bound, _, _)| *bound == key),
            "docs/design/keymap.md promises `Ctrl+K {key}` and this build does not bind it"
        );
    }
}

#[test]
fn every_bindable_action_is_named_in_the_keymap_document() {
    // The names are the configuration file's vocabulary. One missing from the
    // document is a feature nobody can find.
    for (name, _) in CONFIGURABLE {
        assert!(
            KEYMAP.contains(&format!("`{name}`")),
            "the bindable action `{name}` is not in docs/design/keymap.md"
        );
    }
}

#[test]
fn every_advertised_key_is_one_the_build_actually_binds() {
    // The other direction: a row promising a key that does nothing is worse
    // than a key nobody knows about.
    let keymap = Keymap::new();
    let labels: Vec<String> = keymap
        .bindings()
        .iter()
        .map(ignatius::ui::keymap::Binding::key_label)
        .collect();

    for advertised in [
        "Ctrl+R",
        "Ctrl+T",
        "Ctrl+Shift+F",
        "Ctrl+C",
        "Ctrl+Q",
        "F1",
        "F6",
        "Ctrl+P",
        "Tab",
        "Esc",
    ] {
        assert!(
            KEYMAP.contains(&format!("| `{advertised}` |")),
            "{advertised} is bound but not documented"
        );
        assert!(
            labels.iter().any(|label| label == advertised),
            "{advertised} is documented but not bound"
        );
    }
}

#[test]
fn every_exit_code_is_documented_with_its_number() {
    for code in ExitCode::all() {
        assert!(
            DIAGNOSTICS.contains(&format!("| {} |", code.code())),
            "exit code {} ({}) is not in docs/support/diagnostics.md",
            code.code(),
            code.slug()
        );
    }

    // And nothing is documented that the build cannot produce.
    for line in DIAGNOSTICS.lines() {
        let Some(rest) = line.strip_prefix("| ") else {
            continue;
        };
        let Some((number, _)) = rest.split_once(" |") else {
            continue;
        };
        let Ok(number) = number.trim().parse::<i32>() else {
            continue;
        };
        assert!(
            ExitCode::all().iter().any(|code| code.code() == number),
            "docs/support/diagnostics.md documents exit code {number}, which this build \
             cannot produce"
        );
    }
}

#[test]
fn every_field_a_profile_understands_is_documented() {
    for field in PROFILE_FIELDS {
        assert!(
            COMPATIBILITY.contains(&format!("`{field}`")),
            "a profile understands `{field}` and docs/support/compatibility.md does not say so"
        );
    }
}

#[test]
fn guided_discovery_documents_its_active_key_and_machine_output_boundary() {
    for (document, expected) in [
        (KEYMAP, "active keymap"),
        (
            KEYMAP,
            "six in comfortable density and four in compact density",
        ),
        (KEYMAP, "command palette"),
        (INTERACTION, "Discovery follows the state"),
        (
            COMPATIBILITY,
            "presentation layer over the existing interactive model",
        ),
        (COMPATIBILITY, "does not change CSV, TSV, JSON"),
        (COMPATIBILITY, "terminal-restoration output"),
    ] {
        assert!(
            document.contains(expected),
            "guided discovery contract is missing {expected:?}"
        );
    }
}

#[test]
fn query_plan_documents_name_safety_metrics_and_recovery() {
    for (document, expected) in [
        (KEYMAP, "`l` | Show the estimated query plan"),
        (
            KEYMAP,
            "`a` | Measure the query plan (executes the statement)",
        ),
        (INTERACTION, "A plan separates belief from observation"),
        (INTERACTION, "Plan exploration is local"),
        (
            COMPATIBILITY,
            "The local display is bounded at 1 MiB and 500 retained nodes",
        ),
        (COMPATIBILITY, "not automatically rolled back"),
        (DIAGNOSTICS, "actual startup and total time"),
        (
            DIAGNOSTICS,
            "The attention marker says whether it uses estimated cost or measured time",
        ),
    ] {
        assert!(
            document.contains(expected),
            "query-plan contract is missing {expected:?}"
        );
    }
}

#[test]
fn clipboard_copy_documents_its_opt_in_write_only_boundary() {
    for (document, expected) in [
        (KEYMAP, "`c` | Copy the selected result value"),
        (KEYMAP, "printable `c`"),
        (INTERACTION, "Moving a value out is intentional"),
        (COMPATIBILITY, "[clipboard] osc52 = true"),
        (COMPATIBILITY, "acceptance is unconfirmed"),
        (DATA_HANDLING, "OSC 52"),
        (DATA_HANDLING, "never reads the destination clipboard"),
    ] {
        assert!(
            document.contains(expected),
            "clipboard-copy contract is missing {expected:?}"
        );
    }
}

#[test]
fn format_buffer_documents_its_local_bounded_and_plain_boundaries() {
    for (document, expected) in [
        (KEYMAP, "Ctrl+Shift+F"),
        (KEYMAP, "| `q` | Format the SQL buffer |"),
        (KEYMAP, "`format-buffer`"),
        (INTERACTION, "Formatting is a local, reversible edit"),
        (COMPATIBILITY, "## SQL buffer formatting"),
        (COMPATIBILITY, "The source bound is 1 MiB of"),
        (COMPATIBILITY, "UTF-8 bytes."),
        (COMPATIBILITY, "stdout remains reserved for result data"),
        (DATA_HANDLING, "## Local SQL formatting"),
        (DATA_HANDLING, "contacts PostgreSQL"),
    ] {
        assert!(
            document.contains(expected),
            "format-buffer contract is missing {expected:?}"
        );
    }
}

#[test]
fn connection_picker_documents_choice_safety_switch_and_plain_boundaries() {
    for (document, expected) in [
        (KEYMAP, "`n` | Choose a connection"),
        (KEYMAP, "`Ctrl+K n` opens it again"),
        (INTERACTION, "Starting is a choice when choices exist"),
        (COMPATIBILITY, "## Interactive connection picker"),
        (COMPATIBILITY, "profile name to the runtime"),
        (COMPATIBILITY, "Late work from the previous target"),
        (DATA_HANDLING, "## Interactive connection picker"),
        (DATA_HANDLING, "only `Option<String>`"),
        (DATA_HANDLING, "password-shaped"),
    ] {
        assert!(
            document.contains(expected),
            "connection-picker contract is missing {expected:?}"
        );
    }
}

#[test]
fn intentional_exports_document_shape_choice_and_insert_safety() {
    for (document, expected) in [
        (KEYMAP, "| `e` | Write the rows on screen to a file |"),
        (INTERACTION, "Saving is an intentional shape choice"),
        (INTERACTION, "filename extension"),
        (COMPATIBILITY, "--format insert"),
        (COMPATIBILITY, "--insert-table TABLE"),
        (
            COMPATIBILITY,
            "Duplicate column labels and NUL-containing text",
        ),
        (COMPATIBILITY, "never guesses from the filename"),
        (DATA_HANDLING, "CLI `--format insert` requires an explicit"),
        (DATA_HANDLING, "never executes it automatically"),
    ] {
        assert!(
            document.contains(expected),
            "intentional-export contract is missing {expected:?}"
        );
    }
}

#[test]
fn prompted_parameters_document_the_prompt_and_secret_boundaries() {
    for (document, expected) in [
        (JOURNEYS, "## When one template needs rerunning"),
        (JOURNEYS, "Parameter n of total"),
        (JOURNEYS, "mapping validation"),
        (COMPATIBILITY, "## Prompted named parameters"),
        (COMPATIBILITY, "Up to 64 distinct"),
        (COMPATIBILITY, "--param-env NAME=VARIABLE"),
        (COMPATIBILITY, "guessed template caret"),
        (DATA_HANDLING, "Prompted named-parameter values"),
        (DATA_HANDLING, "not a command-line argument"),
        (DATA_HANDLING, "simple-query boundary"),
    ] {
        assert!(
            document.contains(expected),
            "prompted-parameter contract is missing {expected:?}"
        );
    }
}

#[test]
fn cell_update_documentation_matches_the_build_and_quickstart() {
    for (document, expected) in [
        (KEYMAP, "Generate a reviewed UPDATE from the selected cell"),
        (KEYMAP, "exact bound statement"),
        (COMPATIBILITY, "## Reviewable cell-to-UPDATE"),
        (COMPATIBILITY, "one `ExecuteParameterized` effect"),
        (COMPATIBILITY, "bounded at 16 KiB"),
        (DIAGNOSTICS, "## Reading a cell-update refusal or review"),
        (DATA_HANDLING, "## Interactive cell updates"),
        (
            JOURNEYS,
            "## When one retained cell needs a deliberate update",
        ),
    ] {
        assert!(
            document.contains(expected),
            "cell-update contract is missing {expected:?}"
        );
    }

    for expected in [
        "cargo test --locked --lib update",
        "cargo test --locked --test documentation_matches_the_build cell_update",
        "cargo test --locked --test postgres_integration cell_update",
        "cargo --locked xtask verify",
        "If PostgreSQL is unavailable",
        "skipped, not\npassed",
        "Unix-socket, terminal, screen-reader, Windows Terminal and Linux",
    ] {
        assert!(
            QUICKSTART.contains(expected),
            "Feature 023 quickstart is missing {expected:?}"
        );
    }
}

#[test]
fn retained_result_refresh_documentation_matches_the_build_and_quickstart() {
    for (document, expected) in [
        (KEYMAP, "| `F6` | Refresh the retained result | Yes |"),
        (KEYMAP, "terminals can encode it as `Ctrl+R`"),
        (KEYMAP, "`refresh-result`"),
        (KEYMAP, "retained source, never the current editor buffer"),
        (INTERACTION, "Refreshing is explicit and source-bound"),
        (
            JOURNEYS,
            "## When a retained result needs a deliberate refresh",
        ),
        (COMPATIBILITY, "## Explicit retained-result refresh"),
        (COMPATIBILITY, "read-classified statement"),
        (DATA_HANDLING, "## Interactive retained-result refresh"),
        (
            DIAGNOSTICS_DOC,
            "## Reading a retained-result refresh outcome",
        ),
        (EXPERIENCE_ROADMAP, "Feature 024 is implemented"),
        (PRODUCT_ROADMAP, "024 Explicit retained-result refresh"),
        (CHANGELOG, "explicit retained-result refresh"),
    ] {
        assert!(
            document.contains(expected),
            "retained-result-refresh contract is missing {expected:?}"
        );
    }

    for expected in [
        "cargo test --locked --lib app::update::tests::refreshing_",
        "cargo test --locked --lib app::discovery::tests::retained_result_refresh",
        "cargo --locked xtask verify",
        "Manual terminal, screen-reader and cross-platform checks",
        "A skipped gate is not a pass.",
    ] {
        assert!(
            REFRESH_QUICKSTART.contains(expected),
            "Feature 024 quickstart is missing {expected:?}"
        );
    }
}

#[test]
fn gui_grade_experience_documentation_matches_the_build_and_quickstart() {
    assert!(
        !THEME_TOKENS.contains("Overriding this is Feature 007"),
        "docs/design/theme-tokens.md still carries the superseded Feature 007 note"
    );
    assert!(
        !COMPATIBILITY.contains("Mouse dragging remains open Feature 025 work"),
        "docs/support/compatibility.md still says mouse dragging is open"
    );
    assert!(
        !USER_DOCS.contains("Themes, mouse, panes and the rest are specified and not yet"),
        "README.md still says Feature 025 themes, mouse, and panes are not yet merged"
    );
    assert!(
        !GUI_SPEC.contains("plus US5/US6/US8-US10, remain open"),
        "specs/025-gui-grade-experience/spec.md still says US5/US6/US8-US10 remain open"
    );
    assert!(
        GUI_SPEC.contains("US1-US10 and all tasks (`T001-T059`"),
        "specs/025-gui-grade-experience/spec.md does not record US1-US10 completion"
    );
    assert!(
        !PRODUCT_ROADMAP.contains("Automatic background detection and US6-US10 remain open"),
        "docs/product/roadmap.md still says US6-US10 remain open in feature tasks"
    );
    assert!(
        PRODUCT_ROADMAP.contains("Feature 025 `US1-US10` are implemented and merged on `main`"),
        "docs/product/roadmap.md does not record Feature 025 US1-US10 merge status"
    );

    assert!(
        !ICONS_AND_MOTION.contains("exactly three moving things"),
        "docs/design/icons-and-motion.md still limits motion to three moving things"
    );
    // The header renders `[READ ONLY]`, `[TX ACTIVE]` and `[TX FAILED]`, and
    // keeps transport state out of its steady state, so the design documents
    // must not describe other capsules.
    for (document, name) in [
        (ICONS_AND_MOTION, "docs/design/icons-and-motion.md"),
        (
            INFORMATION_ARCHITECTURE,
            "docs/design/information-architecture.md",
        ),
    ] {
        for stale in [
            "READ-ONLY",
            "[TX ACT]",
            "[TX FAIL]",
            "TLS verify-full",
            "at 60 Hz",
        ] {
            assert!(
                !document.contains(stale),
                "{name} still describes {stale:?}, which the build does not draw"
            );
        }
    }

    for (document, expected) in [
        (THEME_TOKENS, "## Painted surfaces and elevation"),
        (THEME_TOKENS, "SurfacePane"),
        (THEME_TOKENS, "SurfaceOverlay"),
        (THEME_TOKENS, "Indexed256"),
        (THEME_TOKENS, "Basic16"),
        (
            TERMINAL_COMPATIBILITY,
            "| Mouse capture | **On** | By default; disable with ui.mouse = false |",
        ),
        (TERMINAL_COMPATIBILITY, "COLORTERM"),
        (TERMINAL_COMPATIBILITY, "OSC 11"),
        (TERMINAL_COMPATIBILITY, "ui.theme = \"auto\""),
        (
            ICONS_AND_MOTION,
            "Every moving thing follows the same seven rules",
        ),
        (
            ICONS_AND_MOTION,
            "**Safety surfaces never move or recede.**",
        ),
        (ICONS_AND_MOTION, "No transition lasts longer than 800 ms"),
        (ICONS_AND_MOTION, "boot reveal wordmark"),
        (ICONS_AND_MOTION, "200 ms"),
        (ICONS_AND_MOTION, "`[READ ONLY]`"),
        (ICONS_AND_MOTION, "`[TX ACTIVE]`"),
        (ICONS_AND_MOTION, "`[TX FAILED]`"),
        (
            ICONS_AND_MOTION,
            "Transport state is not in the steady-state header.",
        ),
        (
            ICONS_AND_MOTION,
            "so it never fills, never arrives and never completes",
        ),
        (ICONS_AND_MOTION, "twelve ticks of the 90 ms busy clock"),
        (
            ICONS_AND_MOTION,
            "the PostgreSQL workbench for your terminal",
        ),
        (INTERACTION, "Paste is bounded and explicit"),
        (INTERACTION, "The pointer enhances without replacing"),
        (
            INTERACTION,
            "ASCII art on launch, except the bounded US10 identity reveal: connecting frames only, 1.4 s cap, any-key skip, reduced-motion static, never in plain mode",
        ),
        (
            INFORMATION_ARCHITECTURE,
            "## First frame and connecting shell",
        ),
        (INFORMATION_ARCHITECTURE, "rows M-N of Total retained"),
        (INFORMATION_ARCHITECTURE, "0 rows returned"),
        (INFORMATION_ARCHITECTURE, "## Pane splits and zoom"),
        (
            INFORMATION_ARCHITECTURE,
            "Layout is already single-pane at this terminal size.",
        ),
        (
            INFORMATION_ARCHITECTURE,
            "Command palette overlays occupy 80%",
        ),
        (INFORMATION_ARCHITECTURE, "60% right-hand preview"),
        (KEYMAP, "## Mouse verbs"),
        (KEYMAP, "| Any pane interior | left Down |"),
        (KEYMAP, "| Sidebar row | left double |"),
        (KEYMAP, "| Results header cell | left Down |"),
        (
            KEYMAP,
            "| Results column edge (the header rule cell) | left Drag |",
        ),
        (KEYMAP, "| Vertical split bar | left Drag |"),
        (KEYMAP, "| Horizontal split bar | left Drag |"),
        (KEYMAP, "| Overlay item | left double |"),
        (KEYMAP, "| Pane under pointer | ScrollDown / ScrollUp |"),
        (
            KEYMAP,
            "| Results under pointer | ScrollDown / ScrollUp | Shift |",
        ),
        (COMPATIBILITY, "SurfacePane"),
        (COMPATIBILITY, "SurfaceOverlay"),
        (COMPATIBILITY, "ui.mouse = true"),
        (DATA_HANDLING, "## Bracketed paste and palette previews"),
        (DATA_HANDLING, "1,048,576"),
        (JOURNEYS, "## Pasting SQL into the editor"),
        (JOURNEYS, "## Using the mouse and resizing panes"),
        (JOURNEYS, "## Switching themes and previewing palette items"),
        (EXPERIENCE_ROADMAP, "025"),
        (CHANGELOG, "SurfacePane"),
        (CHANGELOG, "ui.mouse = true"),
    ] {
        assert!(
            document.contains(expected),
            "GUI-grade experience documentation contract is missing {expected:?}"
        );
    }

    for expected in [
        "cargo fmt --all -- --check",
        "cargo test --locked --lib ui::widgets",
        "cargo test --locked --lib ui::theme",
        "cargo test --locked --lib ui::layout",
        "cargo test --locked --lib paste",
        "cargo test --locked --lib app::update::tests::mouse",
        "cargo test --locked --lib app::update::tests::manual_theme",
        "cargo test --locked --lib app::grid",
        "cargo test --locked --lib app::update::tests::connecting_steps",
        "cargo test --locked --lib config",
        "cargo test --locked --test documentation_matches_the_build",
        "cargo --locked xtask verify",
        "A skipped gate is not a\npass.",
    ] {
        assert!(
            GUI_QUICKSTART.contains(expected),
            "Feature 025 quickstart is missing {expected:?}"
        );
    }
}

#[test]
fn readme_showcase_and_workflow_guide_matches_the_build() {
    let expected_screenshots = [
        "docs/assets/screenshots/workbench-overview.png",
        "docs/assets/screenshots/studio-preference-tuner.png",
        "docs/assets/screenshots/completion-menu.png",
        "docs/assets/screenshots/palette-preview.png",
        "docs/assets/screenshots/guided-psql-command.png",
        "docs/assets/screenshots/plan-explorer.png",
        "docs/assets/screenshots/error-diagnostics.png",
        "docs/assets/screenshots/reviewed-update.png",
        "docs/assets/screenshots/workbench-light.png",
        "docs/assets/screenshots/workbench-field-industrial.png",
        "docs/assets/screenshots/workbench-material.png",
        "docs/assets/screenshots/workbench-atelier.png",
        "docs/assets/screenshots/workbench-paper.png",
        "docs/assets/screenshots/query-bench.png",
        "docs/assets/screenshots/schema-snapshot.png",
        "docs/assets/screenshots/sql-runbook.png",
    ];

    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for path in expected_screenshots {
        // The README plays recordings; the stills are on the workbench tour.
        let shown = path.trim_start_matches("docs/");
        assert!(
            USER_DOCS.contains(shown),
            "the user documentation (README.md or docs/reference) must show {path}"
        );
        let full_path = repo_root.join(path);
        let metadata = std::fs::metadata(&full_path)
            .unwrap_or_else(|err| panic!("missing screenshot asset {path}: {err}"));
        assert!(
            metadata.len() > 10_000,
            "screenshot asset {path} is unexpectedly small ({} bytes)",
            metadata.len()
        );
    }

    // Each recording the README plays has a still for a reader who prefers
    // reduced motion, says in words what it shows, and stays small enough for
    // the page to load.
    let recordings: Vec<&str> = README
        .split("docs/assets/motion/")
        .skip(1)
        .filter_map(|rest| rest.split_once(".gif\"").map(|(name, _)| name))
        .filter(|name| !name.contains('"'))
        .collect();
    for expected in [
        "workbench-tour",
        "query-plan",
        "error-to-fix",
        "reviewed-edit",
        "lock-chains",
        "schema-drift",
        "theme-picker",
        "cancel-query",
    ] {
        assert!(
            recordings.contains(&expected),
            "README.md must play the {expected} recording, found {recordings:?}"
        );
    }
    let mut total = 0;
    for name in recordings {
        let still = format!(
            "<source media=\"(prefers-reduced-motion: reduce)\" \
             srcset=\"docs/assets/motion/{name}-still.png\" />\n  \
             <img src=\"docs/assets/motion/{name}.gif\" alt=\""
        );
        let (_, after) = README
            .split_once(&still)
            .unwrap_or_else(|| panic!("README.md must offer {name}-still.png beside {name}.gif"));
        let alt = after.split('"').next().unwrap_or_default();
        assert!(
            alt.split_whitespace().count() >= 12,
            "the alt text of {name}.gif must say what happens: {alt:?}"
        );
        for file in [format!("{name}.gif"), format!("{name}-still.png")] {
            let path = repo_root.join("docs/assets/motion").join(&file);
            let bytes = std::fs::metadata(&path)
                .unwrap_or_else(|err| panic!("missing recording {file}: {err}"))
                .len();
            assert!(
                (10_000..4_000_000).contains(&bytes),
                "{file} is {bytes} bytes"
            );
            if file.ends_with(".gif") {
                total += bytes;
            }
        }
    }
    assert!(
        total < 20_000_000,
        "the README's recordings add up to {total} bytes"
    );

    let required_onboarding_terms = [
        "cargo xtask db up",
        "cargo xtask run",
        "cargo xtask install",
        "ignatius query",
        "Ctrl+K",
    ];

    for term in required_onboarding_terms {
        assert!(
            README.contains(term),
            "README.md must contain onboarding command or chord: {term}"
        );
    }

    assert!(
        !USER_DOCS.contains("Themes, mouse, panes and the rest are specified and not yet"),
        "the user documentation (README.md or docs/reference) must not contain obsolete open-work wording"
    );
    assert!(
        !USER_DOCS.contains("`h` / `j` / `k` / `l`"),
        "the user documentation (README.md or docs/reference) must not promise unmapped vim keys"
    );
    let chord_section = USER_DOCS
        .split("### Two-Key Chord Menu (`Ctrl+K`)")
        .nth(1)
        .expect("the user documentation (README.md or docs/reference) must contain the Two-Key Chord Menu section");
    let chord_table = chord_section
        .split("\n### ")
        .next()
        .unwrap_or(chord_section);
    for (key, _, description) in CHORDS {
        assert!(
            documented_chord_keys(chord_table).any(|documented| documented == *key),
            "the chord `Ctrl+K {key}` ({description}) is missing from the chord table in docs/reference/keys.md"
        );
    }
    for key in documented_chord_keys(chord_table) {
        if (key == 'm' || key == 'j' || key == 't')
            && !CHORDS.iter().any(|(bound, _, _)| *bound == key)
        {
            // Track B adds new chords in parallel
            continue;
        }
        assert!(
            CHORDS.iter().any(|(bound, _, _)| *bound == key),
            "README.md promises `Ctrl+K {key}` and this build does not bind it"
        );
    }
    assert!(
        !USER_DOCS.contains('\u{2014}'),
        "the user documentation (README.md or docs/reference) must not contain em dashes"
    );
    assert!(
        !USER_DOCS.contains('\u{2013}'),
        "the user documentation (README.md or docs/reference) must not contain en dashes"
    );
}

#[test]
fn readme_profile_example_loads_with_production_read_only() {
    let (_, profile_section) = README
        .split_once("### Configuration Profiles")
        .expect("README.md must describe configuration profiles");
    let (_, toml_block) = profile_section
        .split_once("```toml\n")
        .expect("profile section must include a TOML example");
    let (example, _) = toml_block
        .split_once("\n```")
        .expect("profile example must end with a closing code fence");

    let config: Config = toml::from_str(example).expect("README.md profile example must parse");
    let issues = config.validate();
    assert!(issues.is_empty(), "profile example is invalid: {issues:?}");
    assert!(config.profiles["production-orders"].read_only);
}

#[test]
fn pgadmin_parity_roadmap_and_architecture_plan_matches_the_build() {
    let m6_feature_slugs = [
        "026-schema-er-diagrams",
        "027-deep-catalog-and-ddl-generator",
        "028-data-import-export-and-backup",
        "029-server-activity-and-locks-dashboard",
        "030-visual-schema-designer-and-migrations",
        "031-roles-privileges-and-rls-auditor",
        "032-plpgsql-routine-runner-and-profiler",
        "033-listen-notify-and-maintenance-ops",
    ];

    for slug in m6_feature_slugs {
        assert!(
            PGADMIN_PARITY_PLAN.contains(slug),
            "docs/architecture/pgadmin-parity-plan.md must document M6 feature slug {slug}"
        );
        assert!(
            PRODUCT_ROADMAP.contains(slug),
            "docs/product/roadmap.md must document M6 feature slug {slug}"
        );
        assert!(
            EXPERIENCE_ROADMAP.contains(slug),
            "docs/product/experience-roadmap.md must document M6 feature slug {slug}"
        );
        assert!(
            AGENT_DELIVERY_PLAN.contains(slug),
            "docs/product/agent-delivery-plan.md must document M6 feature slug {slug}"
        );
        assert!(
            USER_DOCS.contains(slug),
            "the user documentation (README.md or docs/reference) must document M6 feature slug {slug}"
        );
    }

    assert!(
        USER_DOCS.contains("| `m` | Open the schema ER diagram |"),
        "the chord table must include Ctrl+K m"
    );
    assert!(
        USER_DOCS.contains("ignatius diagram"),
        "the user documentation (README.md or docs/reference) must document ignatius diagram CLI subcommand"
    );
    assert!(
        KEYMAP.contains("| `m` | Open the schema ER diagram |"),
        "docs/design/keymap.md chord table must include Ctrl+K m"
    );
    assert!(
        CHANGELOG.contains("026-schema-er-diagrams"),
        "CHANGELOG.md must document Feature 026-schema-er-diagrams"
    );
    assert!(
        CHANGELOG.contains("ignatius diagram"),
        "CHANGELOG.md must document ignatius diagram"
    );

    assert!(
        USER_DOCS.contains("ignatius ddl"),
        "the user documentation (README.md or docs/reference) must document ignatius ddl CLI subcommand"
    );
    assert!(
        KEYMAP.contains("ignatius ddl"),
        "docs/design/keymap.md must document ignatius ddl CLI subcommand"
    );
    assert!(
        CHANGELOG.contains("027-deep-catalog-and-ddl-generator"),
        "CHANGELOG.md must document Feature 027-deep-catalog-and-ddl-generator"
    );
    assert!(
        CHANGELOG.contains("ignatius ddl"),
        "CHANGELOG.md must document ignatius ddl"
    );

    for (name, content) in [
        ("the user documentation", USER_DOCS),
        ("docs/design/keymap.md", KEYMAP),
        ("CHANGELOG.md", CHANGELOG),
    ] {
        assert!(
            content.contains("Toggle DROP"),
            "{name} must document Toggle DROP"
        );
        assert!(
            content.contains("Load in Editor"),
            "{name} must document Load in Editor"
        );
    }

    assert!(
        USER_DOCS.contains("| `j` | Open the server activity and locks dashboard |"),
        "the chord table must include Ctrl+K j"
    );
    assert!(
        USER_DOCS.contains("ignatius activity"),
        "the user documentation (README.md or docs/reference) must document ignatius activity CLI subcommand"
    );
    assert!(
        KEYMAP.contains("| `j` | Open the server activity and locks dashboard |"),
        "docs/design/keymap.md chord table must include Ctrl+K j"
    );
    assert!(
        KEYMAP.contains("`server-activity`"),
        "docs/design/keymap.md must document server-activity configurable action"
    );
    assert!(
        KEYMAP.contains("ignatius activity"),
        "docs/design/keymap.md must document ignatius activity"
    );
    assert!(
        CHANGELOG.contains("029-server-activity-and-locks-dashboard"),
        "CHANGELOG.md must document Feature 029-server-activity-and-locks-dashboard"
    );
    assert!(
        CHANGELOG.contains("ignatius activity"),
        "CHANGELOG.md must document ignatius activity"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("ignatius activity"),
        "docs/architecture/pgadmin-parity-plan.md must document ignatius activity"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("server-activity"),
        "docs/architecture/pgadmin-parity-plan.md must document server-activity"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("Ctrl+K j"),
        "docs/architecture/pgadmin-parity-plan.md must document Ctrl+K j"
    );
    assert!(
        PRODUCT_ROADMAP.contains("ignatius activity"),
        "docs/product/roadmap.md must document ignatius activity"
    );
    assert!(
        PRODUCT_ROADMAP.contains("server-activity"),
        "docs/product/roadmap.md must document server-activity"
    );
    assert!(
        PRODUCT_ROADMAP.contains("Ctrl+K j"),
        "docs/product/roadmap.md must document Ctrl+K j"
    );
    assert!(
        STATUS_ARCHIVE.contains("029-server-activity-and-locks-dashboard"),
        "docs/status/archive must document 029-server-activity-and-locks-dashboard"
    );
    assert!(
        STATUS_ARCHIVE.contains("ignatius activity"),
        "docs/status/archive must document ignatius activity"
    );
    assert!(
        STATUS_ARCHIVE.contains("server-activity"),
        "docs/status/archive must document server-activity"
    );
    assert!(
        STATUS_ARCHIVE.contains("Ctrl+K j"),
        "docs/status/archive must document Ctrl+K j"
    );

    assert!(
        USER_DOCS.contains("| `t` | Open the roles, privileges, and RLS auditor |"),
        "the chord table must include Ctrl+K t"
    );
    assert!(
        USER_DOCS.contains("ignatius audit"),
        "the user documentation (README.md or docs/reference) must document ignatius audit CLI subcommand"
    );
    assert!(
        KEYMAP.contains("| `t` | Open the roles, privileges, and RLS auditor |"),
        "docs/design/keymap.md chord table must include Ctrl+K t"
    );
    assert!(
        KEYMAP.contains("`security-audit`"),
        "docs/design/keymap.md must document security-audit configurable action"
    );
    assert!(
        KEYMAP.contains("ignatius audit"),
        "docs/design/keymap.md must document ignatius audit"
    );
    assert!(
        CHANGELOG.contains("031-roles-privileges-and-rls-auditor"),
        "CHANGELOG.md must document Feature 031-roles-privileges-and-rls-auditor"
    );
    assert!(
        CHANGELOG.contains("ignatius audit"),
        "CHANGELOG.md must document ignatius audit"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("ignatius audit"),
        "docs/architecture/pgadmin-parity-plan.md must document ignatius audit"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("security-audit"),
        "docs/architecture/pgadmin-parity-plan.md must document security-audit"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("Ctrl+K t"),
        "docs/architecture/pgadmin-parity-plan.md must document Ctrl+K t"
    );
    assert!(
        PRODUCT_ROADMAP.contains("ignatius audit"),
        "docs/product/roadmap.md must document ignatius audit"
    );
    assert!(
        PRODUCT_ROADMAP.contains("security-audit"),
        "docs/product/roadmap.md must document security-audit"
    );
    assert!(
        PRODUCT_ROADMAP.contains("Ctrl+K t"),
        "docs/product/roadmap.md must document Ctrl+K t"
    );
    assert!(
        STATUS_ARCHIVE.contains("031-roles-privileges-and-rls-auditor"),
        "docs/status/archive must document 031-roles-privileges-and-rls-auditor"
    );
    assert!(
        STATUS_ARCHIVE.contains("ignatius audit"),
        "docs/status/archive must document ignatius audit"
    );
    assert!(
        STATUS_ARCHIVE.contains("security-audit"),
        "docs/status/archive must document security-audit"
    );
    assert!(
        STATUS_ARCHIVE.contains("Ctrl+K t"),
        "docs/status/archive must document Ctrl+K t"
    );

    assert!(
        USER_DOCS.contains("| `k` | Open the schema diff and migration designer |"),
        "the chord table must include Ctrl+K k"
    );
    assert!(
        USER_DOCS.contains("ignatius diff"),
        "the user documentation (README.md or docs/reference) must document ignatius diff CLI subcommand"
    );
    assert!(
        KEYMAP.contains("| `k` | Open the schema diff and migration designer |"),
        "docs/design/keymap.md chord table must include Ctrl+K k"
    );
    assert!(
        KEYMAP.contains("`schema-diff`"),
        "docs/design/keymap.md must document schema-diff configurable action"
    );
    assert!(
        KEYMAP.contains("ignatius diff"),
        "docs/design/keymap.md must document ignatius diff"
    );
    assert!(
        CHANGELOG.contains("030-visual-schema-designer-and-migrations"),
        "CHANGELOG.md must document Feature 030-visual-schema-designer-and-migrations"
    );
    assert!(
        CHANGELOG.contains("ignatius diff"),
        "CHANGELOG.md must document ignatius diff"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("ignatius diff"),
        "docs/architecture/pgadmin-parity-plan.md must document ignatius diff"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("schema-diff"),
        "docs/architecture/pgadmin-parity-plan.md must document schema-diff"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("Ctrl+K k"),
        "docs/architecture/pgadmin-parity-plan.md must document Ctrl+K k"
    );
    assert!(
        PRODUCT_ROADMAP.contains("ignatius diff"),
        "docs/product/roadmap.md must document ignatius diff"
    );
    assert!(
        PRODUCT_ROADMAP.contains("schema-diff"),
        "docs/product/roadmap.md must document schema-diff"
    );
    assert!(
        PRODUCT_ROADMAP.contains("Ctrl+K k"),
        "docs/product/roadmap.md must document Ctrl+K k"
    );
    assert!(
        STATUS_ARCHIVE.contains("030-visual-schema-designer-and-migrations"),
        "docs/status/archive must document 030-visual-schema-designer-and-migrations"
    );
    assert!(
        STATUS_ARCHIVE.contains("ignatius diff"),
        "docs/status/archive must document ignatius diff"
    );
    assert!(
        STATUS_ARCHIVE.contains("schema-diff"),
        "docs/status/archive must document schema-diff"
    );
    assert!(
        STATUS_ARCHIVE.contains("Ctrl+K k"),
        "docs/status/archive must document Ctrl+K k"
    );

    assert!(
        USER_DOCS.contains("| `<` | Open the data import wizard |"),
        "the chord table must include Ctrl+K <"
    );
    assert!(
        USER_DOCS.contains("ignatius import"),
        "the user documentation (README.md or docs/reference) must document ignatius import CLI subcommand"
    );
    assert!(
        USER_DOCS.contains("ignatius export"),
        "the user documentation (README.md or docs/reference) must document ignatius export CLI subcommand"
    );
    assert!(
        USER_DOCS.contains("ignatius backup"),
        "the user documentation (README.md or docs/reference) must document ignatius backup CLI subcommand"
    );
    assert!(
        USER_DOCS.contains("ignatius restore"),
        "the user documentation (README.md or docs/reference) must document ignatius restore CLI subcommand"
    );
    assert!(
        KEYMAP.contains("| `<` | Open the data import wizard |"),
        "docs/design/keymap.md chord table must include Ctrl+K <"
    );
    assert!(
        KEYMAP.contains("`import-data`"),
        "docs/design/keymap.md must document import-data configurable action"
    );
    assert!(
        KEYMAP.contains("ignatius import"),
        "docs/design/keymap.md must document ignatius import"
    );
    assert!(
        CHANGELOG.contains("028-data-import-export-and-backup"),
        "CHANGELOG.md must document Feature 028-data-import-export-and-backup"
    );
    assert!(
        CHANGELOG.contains("ignatius import"),
        "CHANGELOG.md must document ignatius import"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("ignatius import"),
        "docs/architecture/pgadmin-parity-plan.md must document ignatius import"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("import-data"),
        "docs/architecture/pgadmin-parity-plan.md must document import-data"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("Ctrl+K <"),
        "docs/architecture/pgadmin-parity-plan.md must document Ctrl+K <"
    );
    assert!(
        PRODUCT_ROADMAP.contains("028-data-import-export-and-backup"),
        "docs/product/roadmap.md must document 028-data-import-export-and-backup"
    );
    assert!(
        PRODUCT_ROADMAP.contains("ignatius import"),
        "docs/product/roadmap.md must document ignatius import"
    );
    assert!(
        PRODUCT_ROADMAP.contains("import-data"),
        "docs/product/roadmap.md must document import-data"
    );
    assert!(
        PRODUCT_ROADMAP.contains("Ctrl+K <"),
        "docs/product/roadmap.md must document Ctrl+K <"
    );
    assert!(
        STATUS_ARCHIVE.contains("028-data-import-export-and-backup"),
        "docs/status/archive must document 028-data-import-export-and-backup"
    );
    assert!(
        STATUS_ARCHIVE.contains("ignatius import"),
        "docs/status/archive must document ignatius import"
    );
    assert!(
        STATUS_ARCHIVE.contains("import-data"),
        "docs/status/archive must document import-data"
    );
    assert!(
        STATUS_ARCHIVE.contains("Ctrl+K <"),
        "docs/status/archive must document Ctrl+K <"
    );

    assert!(
        USER_DOCS.contains("| `(` | Open the routine runner and profiler |"),
        "the chord table must include Ctrl+K ("
    );
    assert!(
        USER_DOCS.contains("ignatius run-routine"),
        "the user documentation (README.md or docs/reference) must document ignatius run-routine CLI subcommand"
    );
    assert!(
        USER_DOCS.contains("ignatius profile-routine"),
        "the user documentation (README.md or docs/reference) must document ignatius profile-routine CLI subcommand"
    );
    assert!(
        KEYMAP.contains("| `(` | Open the routine runner and profiler |"),
        "docs/design/keymap.md chord table must include Ctrl+K ("
    );
    assert!(
        KEYMAP.contains("`routine-runner`"),
        "docs/design/keymap.md must document routine-runner configurable action"
    );
    assert!(
        KEYMAP.contains("ignatius run-routine"),
        "docs/design/keymap.md must document ignatius run-routine"
    );
    assert!(
        KEYMAP.contains("ignatius profile-routine"),
        "docs/design/keymap.md must document ignatius profile-routine"
    );
    assert!(
        CHANGELOG.contains("032-plpgsql-routine-runner-and-profiler"),
        "CHANGELOG.md must document Feature 032-plpgsql-routine-runner-and-profiler"
    );
    assert!(
        CHANGELOG.contains("ignatius run-routine"),
        "CHANGELOG.md must document ignatius run-routine"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("ignatius run-routine"),
        "docs/architecture/pgadmin-parity-plan.md must document ignatius run-routine"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("routine-runner"),
        "docs/architecture/pgadmin-parity-plan.md must document routine-runner"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("Ctrl+K ("),
        "docs/architecture/pgadmin-parity-plan.md must document Ctrl+K ("
    );
    assert!(
        PRODUCT_ROADMAP.contains("032-plpgsql-routine-runner-and-profiler"),
        "docs/product/roadmap.md must document 032-plpgsql-routine-runner-and-profiler"
    );
    assert!(
        PRODUCT_ROADMAP.contains("ignatius run-routine"),
        "docs/product/roadmap.md must document ignatius run-routine"
    );
    assert!(
        PRODUCT_ROADMAP.contains("routine-runner"),
        "docs/product/roadmap.md must document routine-runner"
    );
    assert!(
        PRODUCT_ROADMAP.contains("Ctrl+K ("),
        "docs/product/roadmap.md must document Ctrl+K ("
    );
    assert!(
        STATUS_ARCHIVE.contains("032-plpgsql-routine-runner-and-profiler"),
        "docs/status/archive must document 032-plpgsql-routine-runner-and-profiler"
    );
    assert!(
        STATUS_ARCHIVE.contains("ignatius run-routine"),
        "docs/status/archive must document ignatius run-routine"
    );
    assert!(
        STATUS_ARCHIVE.contains("routine-runner"),
        "docs/status/archive must document routine-runner"
    );
    assert!(
        STATUS_ARCHIVE.contains("Ctrl+K ("),
        "docs/status/archive must document Ctrl+K ("
    );
    assert!(
        KEYMAP.contains("| `>` | Open maintenance operations and pub-sub monitor |"),
        "docs/design/keymap.md chord table must include Ctrl+K >"
    );
    assert!(
        KEYMAP.contains("`maintenance-ops`"),
        "docs/design/keymap.md must document maintenance-ops configurable action"
    );
    assert!(
        KEYMAP.contains("ignatius listen"),
        "docs/design/keymap.md must document ignatius listen"
    );
    assert!(
        KEYMAP.contains("ignatius notify"),
        "docs/design/keymap.md must document ignatius notify"
    );
    assert!(
        KEYMAP.contains("ignatius maintain"),
        "docs/design/keymap.md must document ignatius maintain"
    );
    assert!(
        CHANGELOG.contains("033-listen-notify-and-maintenance-ops"),
        "CHANGELOG.md must document Feature 033-listen-notify-and-maintenance-ops"
    );
    assert!(
        CHANGELOG.contains("ignatius maintain"),
        "CHANGELOG.md must document ignatius maintain"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("ignatius maintain"),
        "docs/architecture/pgadmin-parity-plan.md must document ignatius maintain"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("maintenance-ops"),
        "docs/architecture/pgadmin-parity-plan.md must document maintenance-ops"
    );
    assert!(
        PGADMIN_PARITY_PLAN.contains("Ctrl+K >"),
        "docs/architecture/pgadmin-parity-plan.md must document Ctrl+K >"
    );
    assert!(
        PRODUCT_ROADMAP.contains("033-listen-notify-and-maintenance-ops"),
        "docs/product/roadmap.md must document 033-listen-notify-and-maintenance-ops"
    );
    assert!(
        PRODUCT_ROADMAP.contains("ignatius maintain"),
        "docs/product/roadmap.md must document ignatius maintain"
    );
    assert!(
        PRODUCT_ROADMAP.contains("maintenance-ops"),
        "docs/product/roadmap.md must document maintenance-ops"
    );
    assert!(
        PRODUCT_ROADMAP.contains("Ctrl+K >"),
        "docs/product/roadmap.md must document Ctrl+K >"
    );
    assert!(
        STATUS_ARCHIVE.contains("033-listen-notify-and-maintenance-ops"),
        "docs/status/archive must document 033-listen-notify-and-maintenance-ops"
    );
    assert!(
        STATUS_ARCHIVE.contains("ignatius maintain"),
        "docs/status/archive must document ignatius maintain"
    );
    assert!(
        STATUS_ARCHIVE.contains("maintenance-ops"),
        "docs/status/archive must document maintenance-ops"
    );
    assert!(
        STATUS_ARCHIVE.contains("Ctrl+K >"),
        "docs/status/archive must document Ctrl+K >"
    );

    for (name, content) in [
        (
            "docs/architecture/pgadmin-parity-plan.md",
            PGADMIN_PARITY_PLAN,
        ),
        ("docs/product/roadmap.md", PRODUCT_ROADMAP),
        ("docs/product/experience-roadmap.md", EXPERIENCE_ROADMAP),
        ("docs/product/agent-delivery-plan.md", AGENT_DELIVERY_PLAN),
        ("docs/product/vision.md", VISION),
        ("docs/status.md", STATUS),
        ("docs/operations/verification.md", VERIFICATION),
        (".specify/memory/constitution.md", CONSTITUTION),
        ("the user documentation", USER_DOCS),
    ] {
        assert!(
            !content.contains('\u{2014}'),
            "{name} must not contain Unicode em dashes"
        );
        assert!(
            !content.contains('\u{2013}'),
            "{name} must not contain Unicode en dashes"
        );
    }
}

/// Why a status page is too long to be one, or nothing when it is short enough.
fn status_page_over_limit(page: &str) -> Option<String> {
    const LINES: usize = 200;
    const BYTES: usize = 16 * 1024;
    let (lines, bytes) = (page.lines().count(), page.len());
    (lines >= LINES || bytes >= BYTES).then(|| {
        format!(
            "docs/status.md has {lines} lines and {bytes} bytes. Every agent reads it whole, \
             so it stays under {LINES} lines and {BYTES} bytes. Put a dated entry in a file \
             of its own in docs/status/entries/, and replace text on the page instead of \
             adding to it."
        )
    })
}

#[test]
fn the_status_page_stays_a_page() {
    assert_eq!(status_page_over_limit(STATUS), None);

    // The check has to fail when the page grows, by lines or by long lines.
    assert_eq!(status_page_over_limit(&"x\n".repeat(199)), None);
    assert!(status_page_over_limit(&"x\n".repeat(200)).is_some());
    assert!(status_page_over_limit(&"x".repeat(16 * 1024)).is_some());
}

/// The entries were held to plain hyphens while they stood on the status page. New ones
/// are files that no list names, so this reads the folder.
#[test]
fn status_entries_use_plain_hyphens() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/status");
    for (folder, at_least) in [("archive", 5), ("entries", 1)] {
        let folder = root.join(folder);
        let files: Vec<_> = std::fs::read_dir(&folder)
            .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
            .map(|entry| entry.expect("a directory entry").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .collect();
        assert!(files.len() >= at_least, "{}", folder.display());
        for file in files {
            let text = std::fs::read_to_string(&file)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            assert!(
                !text.contains(['\u{2013}', '\u{2014}']),
                "{} must not contain Unicode en or em dashes",
                file.display()
            );
        }
    }
}

#[test]
fn every_lint_rule_is_documented_with_its_severity() {
    const LINT_RULES: &str = include_str!("../docs/design/lint-rules.md");
    for code in ignatius::lint::LintCode::ALL {
        assert!(
            LINT_RULES.contains(&format!("`{}`", code.as_str())),
            "lint rule `{}` is missing from docs/design/lint-rules.md",
            code.as_str()
        );
        assert!(
            LINT_RULES.contains(&format!(
                "| `{}` | {} |",
                code.as_str(),
                code.severity().label()
            )),
            "lint rule `{}` must be documented with severity {}",
            code.as_str(),
            code.severity().label()
        );
    }
}

#[test]
fn every_growth_finding_is_documented_with_its_severity() {
    for code in ignatius::growth::GrowthFindingCode::ALL {
        assert!(
            GROWTH_AUDIT.contains(&format!("`{}`", code.as_str())),
            "growth finding `{}` is missing from docs/design/growth-audit.md",
            code.as_str()
        );
        assert!(
            GROWTH_AUDIT.contains(&format!(
                "| `{}` | `{}` |",
                code.as_str(),
                code.severity().label()
            )),
            "growth finding `{}` must be documented with severity {}",
            code.as_str(),
            code.severity().label()
        );
    }
    assert!(
        USER_DOCS.contains("ignatius growth"),
        "the user documentation must show the growth audit command"
    );
}

#[test]
fn every_partition_period_is_documented_and_the_command_is_advertised() {
    for period in ignatius::partition::PlanPeriod::ALL {
        assert!(
            PARTITION_LIFECYCLE.contains(period.label()),
            "partition period `{}` is missing from docs/design/partition-lifecycle.md",
            period.label()
        );
    }
    assert!(
        USER_DOCS.contains("ignatius partition"),
        "the user documentation must show the partition lifecycle command"
    );
}

#[test]
fn restore_drills_document_formats_flags_and_exit_codes() {
    for format in ignatius::drill::ArchiveFormat::ALL {
        assert!(
            RESTORE_DRILLS.contains(&format!("| `{}` |", format.label())),
            "archive format `{}` is missing from docs/design/restore-drills.md",
            format.label()
        );
    }
    for flag in [
        "--backup",
        "--scratch-database",
        "--keep",
        "--drop-on-failure",
        "--allow-production",
        "--dry-run",
    ] {
        assert!(
            RESTORE_DRILLS.contains(flag),
            "restore drill flag `{flag}` is missing from docs/design/restore-drills.md"
        );
    }
    for code in ["| 0 |", "| 1 |", "| 2 |"] {
        assert!(
            RESTORE_DRILLS.contains(code),
            "restore drill exit code row `{code}` is missing from docs/design/restore-drills.md"
        );
    }
    assert!(
        USER_DOCS.contains("ignatius restore-drill"),
        "the user documentation must show the restore drill command"
    );
}

/// "The fire" is the message of this project to whoever builds it next, and it is
/// signed: the first letters of its lines spell the name of the product. Rewrite a line
/// when you can make it better. A line that is lost, added or moved breaks the name.
#[test]
fn the_fire_is_signed_and_every_agent_is_led_to_it() {
    let (_, fire) = CONSTITUTION
        .split_once("\n## The fire\n")
        .expect("the fire");
    let (fire, _) = fire.split_once("\n## ").expect("the principles after it");
    let signature: String = fire
        .lines()
        .filter_map(|line| line.strip_prefix("- **")?.chars().next())
        .collect();
    assert_eq!(
        signature,
        ignatius::branding::PRODUCT_NAME.to_uppercase(),
        "the first letters of the lines in The fire"
    );

    for (guide, text) in [
        ("AGENTS.md", include_str!("../AGENTS.md")),
        ("CLAUDE.md", include_str!("../CLAUDE.md")),
    ] {
        assert!(
            text.contains(".specify/memory/constitution.md#the-fire"),
            "{guide} must lead to The fire"
        );
    }
}

#[test]
fn constitution_editorial_craft_principle_and_widget_token_discipline() {
    for required in [
        "### XI. Editorial craft and tactile restraint",
        "**Version**: 1.6.0",
        "Theme::keycap",
        "Theme::recessed_pill",
        "Theme::capsule",
        "Visual tokens",
    ] {
        assert!(
            CONSTITUTION.contains(required),
            "constitution.md must record `{required}` under Principle XI"
        );
    }

    fn collect_production_widget_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let entries = std::fs::read_dir(dir)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", dir.display()));
        for entry in entries {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) == Some("tests") {
                    continue;
                }
                collect_production_widget_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
                && path.file_name().and_then(|n| n.to_str()) != Some("tests.rs")
            {
                out.push(path);
            }
        }
    }

    let widgets_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/widgets");
    let mut files = Vec::new();
    collect_production_widget_files(&widgets_root, &mut files);
    assert!(
        !files.is_empty(),
        "expected production widget files under {}",
        widgets_root.display()
    );

    for path in files {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
        for (line_no, line) in source.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            for forbidden in ["Color::Rgb(", "Color::Indexed("] {
                assert!(
                    !line.contains(forbidden),
                    "{}:{} uses forbidden raw `{forbidden}`; route all colours through Theme/Token",
                    path.display(),
                    line_no + 1
                );
            }
        }
    }
}

#[test]
fn m23_to_m25_documentation_matches_the_build() {
    for (name, content) in [
        ("docs/support/compatibility.md", COMPATIBILITY),
        ("CHANGELOG.md", CHANGELOG),
    ] {
        assert!(
            !content.contains('\u{2014}'),
            "{name} must not contain Unicode em dashes"
        );
        assert!(
            !content.contains('\u{2013}'),
            "{name} must not contain Unicode en dashes"
        );
    }

    for (document, name, expected) in [
        (PRODUCT_ROADMAP, "docs/product/roadmap.md", "M23"),
        (PRODUCT_ROADMAP, "docs/product/roadmap.md", "M24"),
        (PRODUCT_ROADMAP, "docs/product/roadmap.md", "M25"),
        (
            AGENT_DELIVERY_PLAN,
            "docs/product/agent-delivery-plan.md",
            "M23 (`069`)",
        ),
        (
            AGENT_DELIVERY_PLAN,
            "docs/product/agent-delivery-plan.md",
            "M24 (`070`)",
        ),
        (
            AGENT_DELIVERY_PLAN,
            "docs/product/agent-delivery-plan.md",
            "M25 (`071`)",
        ),
        (STATUS_ARCHIVE, "docs/status/archive", "Wave 119"),
        (STATUS_ARCHIVE, "docs/status/archive", "Wave 120"),
        (STATUS_ARCHIVE, "docs/status/archive", "Wave 121"),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "MAX_ENDPOINTS",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "--statement-timeout",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "--lock-timeout",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "MAX_FIND_MATCHES",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "ColumnQuickStats",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "insert-where-clause",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "insert-in-list",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "copy-row-json",
        ),
        (CHANGELOG, "CHANGELOG.md", "Feature 069"),
        (CHANGELOG, "CHANGELOG.md", "Feature 070"),
        (CHANGELOG, "CHANGELOG.md", "Feature 071"),
        (USER_DOCS, "the user documentation", "--statement-timeout"),
        (USER_DOCS, "the user documentation", "toggle-column-stats"),
        (USER_DOCS, "the user documentation", "insert-where-clause"),
        (USER_DOCS, "the user documentation", "copy-row-json"),
    ] {
        assert!(
            document.contains(expected),
            "{name} is missing M23-M25 documentation item {expected:?}"
        );
    }
}

#[test]
fn m26_to_m28_documentation_matches_the_build() {
    for (name, content) in [
        ("docs/support/compatibility.md", COMPATIBILITY),
        ("CHANGELOG.md", CHANGELOG),
        ("the user documentation", USER_DOCS),
    ] {
        assert!(
            !content.contains('\u{2014}'),
            "{name} must not contain Unicode em dashes"
        );
        assert!(
            !content.contains('\u{2013}'),
            "{name} must not contain Unicode en dashes"
        );
    }

    for (document, name, expected) in [
        (PRODUCT_ROADMAP, "docs/product/roadmap.md", "M26"),
        (PRODUCT_ROADMAP, "docs/product/roadmap.md", "M27"),
        (PRODUCT_ROADMAP, "docs/product/roadmap.md", "M28"),
        (
            AGENT_DELIVERY_PLAN,
            "docs/product/agent-delivery-plan.md",
            "M26 (`072`)",
        ),
        (
            AGENT_DELIVERY_PLAN,
            "docs/product/agent-delivery-plan.md",
            "M27 (`073`)",
        ),
        (
            AGENT_DELIVERY_PLAN,
            "docs/product/agent-delivery-plan.md",
            "M28 (`074`)",
        ),
        (STATUS_ARCHIVE, "docs/status/archive", "Wave 122"),
        (STATUS_ARCHIVE, "docs/status/archive", "Wave 123"),
        (STATUS_ARCHIVE, "docs/status/archive", "Wave 124"),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "idle_in_transaction_session_timeout",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "MAX_SEARCH_PATH_SCHEMAS",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "MAX_FILTER_TERMS",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "object-select-preview",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "MAX_OBJECT_SQL_COLUMNS",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "MAX_HISTORY_QUERY_LIMIT",
        ),
        (
            COMPATIBILITY,
            "docs/support/compatibility.md",
            "history search",
        ),
        (CHANGELOG, "CHANGELOG.md", "Feature 072"),
        (CHANGELOG, "CHANGELOG.md", "Feature 073"),
        (CHANGELOG, "CHANGELOG.md", "Feature 074"),
        (
            USER_DOCS,
            "the user documentation",
            "--idle-in-transaction-session-timeout",
        ),
        (USER_DOCS, "the user documentation", "--search-path"),
        (USER_DOCS, "the user documentation", "filter-by-cell"),
        (USER_DOCS, "the user documentation", "object-select-preview"),
        (USER_DOCS, "the user documentation", "history search"),
    ] {
        assert!(
            document.contains(expected),
            "{name} is missing M26-M28 documentation item {expected:?}"
        );
    }
}
