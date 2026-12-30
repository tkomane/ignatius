//! QA contract tests for README accuracy, links, CLI promises, and banner SVGs.
//!
//! These tests check failure boundaries that `documentation_matches_the_build`
//! does not cover: exact exit-code table parity, `Everything else` chord and
//! subcommand parity, inline `Ctrl+K` chords throughout the README, `[ui]`
//! built-in default comments, live CLI refusals promised by the README, local
//! and incoming `#anchor` resolution, and SVG `<defs>` reference hygiene.

use clap::CommandFactory as _;
use ignatius::ExitCode;
use ignatius::cli::Cli;
use ignatius::config::schema::{Density, GlyphMode, UiConfig};
use ignatius::ui::keymap::CHORDS;
use ignatius::ui::theme::ThemeSelection;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const README: &str = include_str!("../README.md");
const BANNER_DARK: &str = include_str!("../docs/assets/banner-dark.svg");
const BANNER_LIGHT: &str = include_str!("../docs/assets/banner-light.svg");
const RENDER_BANNER_PY: &str = include_str!("../scripts/render-banner.py");

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run_cli(args: &[&str]) -> Output {
    let root = tempfile::tempdir().expect("private directories");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("PG") {
            command.env_remove(name);
        }
    }
    command
        .env("IGNATIUS_CONFIG_DIR", root.path().join("config"))
        .env("IGNATIUS_DATA_DIR", root.path().join("data"))
        .env("PGPASSFILE", root.path().join("absent.pgpass"))
        .env_remove("IGNATIUS_LOG")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("run ignatius")
}

fn combined_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn heading_slug(heading: &str) -> String {
    let mut out = String::with_capacity(heading.len());
    for ch in heading.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower == '`' {
            continue;
        }
        if lower.is_ascii_alphanumeric() || lower == '-' || lower == '_' {
            out.push(lower);
        } else if lower.is_whitespace() {
            out.push('-');
        }
    }
    out
}

fn anchors_in(text: &str) -> BTreeSet<String> {
    let mut anchors = BTreeSet::new();
    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            let hashes = 1 + rest.bytes().take_while(|b| *b == b'#').count();
            if hashes <= 6 {
                let after = &rest[hashes - 1..];
                if let Some(heading) = after.strip_prefix(' ') {
                    anchors.insert(heading_slug(heading));
                }
            }
        }
    }

    let mut rest = text;
    while let Some((_, after_id)) = rest.split_once("id=\"") {
        if let Some((value, tail)) = after_id.split_once('"') {
            anchors.insert(value.to_owned());
            rest = tail;
        } else {
            break;
        }
    }
    anchors
}

fn extract_markdown_links(text: &str) -> Vec<&str> {
    let mut urls = Vec::new();
    let mut rest = text;
    while let Some((_, after_open)) = rest.split_once("](") {
        if let Some((url, tail)) = after_open.split_once(')') {
            urls.push(url);
            rest = tail;
        } else {
            break;
        }
    }
    let mut href_rest = text;
    while let Some((_, after_href)) = href_rest.split_once("href=\"") {
        if let Some((url, tail)) = after_href.split_once('"') {
            urls.push(url);
            href_rest = tail;
        } else {
            break;
        }
    }
    urls
}

fn extract_inline_chords(text: &str) -> Vec<char> {
    let mut found = Vec::new();
    for needle in ["`Ctrl+K ", "<code>Ctrl+K "] {
        let close = if needle.starts_with('`') {
            "`"
        } else {
            "</code>"
        };
        let mut rest = text;
        while let Some((_, after)) = rest.split_once(needle) {
            if let Some((label, tail)) = after.split_once(close) {
                rest = tail;
                if label == "Space" {
                    found.push(' ');
                    continue;
                }
                let mut chars = label.chars();
                if let (Some(ch), None) = (chars.next(), chars.next()) {
                    found.push(ch);
                }
            } else {
                break;
            }
        }
    }
    found
}

fn extract_attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!("{name}=\"");
    let (_, after) = tag.split_once(&pattern)?;
    let (value, _) = after.split_once('"')?;
    Some(value)
}

fn collect_attr_values<'a>(xml: &'a str, prefix: &str, suffix: char) -> Vec<&'a str> {
    let mut values = Vec::new();
    let mut rest = xml;
    while let Some((_, after)) = rest.split_once(prefix) {
        if let Some((value, tail)) = after.split_once(suffix) {
            values.push(value);
            rest = tail;
        } else {
            break;
        }
    }
    values
}

fn collect_markdown_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", dir.display()));
    for entry in entries {
        let entry = entry.expect("read dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_markdown_files(&path, files);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            files.push(path);
        }
    }
}

#[test]
fn readme_exit_code_table_matches_exit_code_enum_exactly() {
    let (_, after_header) = README
        .split_once("| Code | Meaning |\n| --- | --- |\n")
        .expect("README.md must include the exit code table");

    let mut documented = Vec::new();
    for line in after_header.lines() {
        if !line.starts_with('|') {
            break;
        }
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        assert!(cols.len() >= 4, "malformed exit code row: {line}");
        let code_text = cols[1].trim_matches('`');
        let code: i32 = code_text
            .parse()
            .unwrap_or_else(|err| panic!("non-numeric exit code {code_text:?}: {err}"));
        assert!(
            !cols[2].is_empty(),
            "exit code {code} row has an empty description"
        );
        documented.push(code);
    }

    let expected: Vec<i32> = ExitCode::all().into_iter().map(ExitCode::code).collect();
    assert_eq!(
        documented, expected,
        "README.md exit code table must match ExitCode::all() exactly in numeric order"
    );
}

#[test]
fn readme_everything_else_table_chords_and_cli_commands_exist() {
    let (_, section) = README
        .split_once("## Everything else\n")
        .expect("README.md must contain ## Everything else");
    let section = section.split("\n## ").next().unwrap_or(section);
    let (_, table) = section
        .split_once("| Task | In the workbench | On the command line |\n| --- | --- | --- |\n")
        .expect("Everything else must contain the Task/workbench/CLI table");

    let cli_command = Cli::command();
    let valid_subcommands: BTreeSet<String> = cli_command
        .get_subcommands()
        .map(|cmd| cmd.get_name().to_owned())
        .collect();
    let bound_chords: BTreeSet<char> = CHORDS.iter().map(|(key, _, _)| *key).collect();

    let mut rows = 0usize;
    for line in table.lines() {
        if !line.starts_with('|') {
            break;
        }
        rows += 1;
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        assert!(cols.len() >= 5, "malformed Everything else row: {line}");
        let workbench = cols[2];
        let cli_cell = cols[3];
        assert!(
            !workbench.is_empty() && !cli_cell.is_empty(),
            "Everything else row must populate both workbench and CLI columns: {line}"
        );

        let chords = extract_inline_chords(workbench);
        if workbench != "CLI only" {
            assert!(
                !chords.is_empty(),
                "workbench column must name a Ctrl+K chord or say 'CLI only': {line}"
            );
        }
        for key in chords {
            assert!(
                bound_chords.contains(&key),
                "README.md Everything else promises `Ctrl+K {key}`, which is not in CHORDS"
            );
        }

        let mut cli_count = 0usize;
        for part in cli_cell.split(',').map(str::trim) {
            let cmd = part
                .trim_matches('`')
                .strip_prefix("ignatius ")
                .unwrap_or_else(|| panic!("expected `ignatius <cmd>` in CLI cell, got {part:?}"));
            let subcommand = cmd.split_whitespace().next().unwrap_or("");
            assert!(
                valid_subcommands.contains(subcommand),
                "README.md promises CLI subcommand `ignatius {subcommand}`, which does not exist"
            );
            cli_count += 1;
        }
        assert!(
            cli_count > 0,
            "CLI column must name at least one ignatius subcommand: {line}"
        );
    }

    assert!(
        rows >= 10,
        "expected full Everything else table, saw {rows} rows"
    );
}

#[test]
fn readme_inline_chords_all_resolve_in_keymap() {
    let bound_chords: BTreeSet<char> = CHORDS.iter().map(|(key, _, _)| *key).collect();
    let mentioned = extract_inline_chords(README);
    assert!(
        !mentioned.is_empty(),
        "expected README.md to reference Ctrl+K chords"
    );
    for key in mentioned {
        assert!(
            bound_chords.contains(&key),
            "README.md mentions `Ctrl+K {key}`, which is not bound in ignatius::ui::keymap::CHORDS"
        );
    }
}

#[test]
fn readme_config_profile_default_comments_match_built_in_defaults() {
    let defaults = UiConfig::default();
    assert_eq!(defaults.theme, ThemeSelection::Atelier);
    assert_eq!(defaults.glyphs, GlyphMode::Auto);
    assert!(defaults.mouse);
    assert_eq!(defaults.density, Density::Comfortable);
    assert!(!defaults.reduced_motion);

    let (_, profile_section) = README
        .split_once("### Configuration Profiles")
        .expect("README.md must describe configuration profiles");
    let (_, toml_block) = profile_section
        .split_once("```toml\n")
        .expect("profile section must include a TOML example");
    let (example, _) = toml_block
        .split_once("\n```")
        .expect("profile example must end with a closing fence");

    assert!(
        example.contains(r#"built-in default is "atelier""#),
        "README.md config example must state that built-in default theme is \"atelier\""
    );
    assert!(
        example.contains(r#"built-in default is "auto""#),
        "README.md config example must state that built-in default glyphs is \"auto\""
    );
    assert!(
        example.contains("mouse = true"),
        "README.md config example must keep mouse = true matching default"
    );
    assert!(
        example.contains(r#"density = "comfortable""#),
        "README.md config example must keep density = \"comfortable\" matching default"
    );
    assert!(
        example.contains("reduced-motion = false"),
        "README.md config example must keep reduced-motion = false matching default"
    );
}

#[test]
fn readme_cli_format_and_bench_prod_guard_claims_hold() {
    let export_jsonl = run_cli(&[
        "export",
        "postgres://127.0.0.1:1/db",
        "orders",
        "--format",
        "jsonl",
    ]);
    assert_eq!(
        export_jsonl.status.code(),
        Some(ExitCode::Usage.code()),
        "export --format jsonl must exit 2: {}",
        combined_output(&export_jsonl)
    );
    assert!(
        combined_output(&export_jsonl).contains("ndjson"),
        "export --format jsonl refusal must point to --format ndjson"
    );

    let export_sql = run_cli(&[
        "export",
        "postgres://127.0.0.1:1/db",
        "orders",
        "--format",
        "sql",
    ]);
    assert_eq!(
        export_sql.status.code(),
        Some(ExitCode::Usage.code()),
        "export --format sql must exit 2: {}",
        combined_output(&export_sql)
    );
    assert!(
        combined_output(&export_sql).contains("insert"),
        "export --format sql refusal must point to --format insert"
    );

    let dummy_file = tempfile::NamedTempFile::new().expect("temp import file");
    let dummy_path = dummy_file.path().to_str().expect("utf8 temp path");
    let import_jsonl = run_cli(&[
        "import",
        "postgres://127.0.0.1:1/db",
        "-t",
        "orders",
        "-f",
        dummy_path,
        "--format",
        "jsonl",
    ]);
    assert_eq!(
        import_jsonl.status.code(),
        Some(ExitCode::Usage.code()),
        "import --format jsonl must exit 2: {}",
        combined_output(&import_jsonl)
    );

    let import_sql = run_cli(&[
        "import",
        "postgres://127.0.0.1:1/db",
        "-t",
        "orders",
        "-f",
        dummy_path,
        "--format",
        "sql",
    ]);
    assert_eq!(
        import_sql.status.code(),
        Some(ExitCode::Usage.code()),
        "import --format sql must exit 2: {}",
        combined_output(&import_sql)
    );
    assert!(
        combined_output(&import_sql).contains("query --file"),
        "import --format sql refusal must point to `query --file`"
    );

    // On a production target, --read-only does NOT bypass bench's write guard.
    let bench_guard = run_cli(&[
        "bench",
        "postgres://127.0.0.1:1/db",
        "--environment",
        "prod",
        "--read-only",
        "-c",
        "DELETE FROM orders",
    ]);
    assert_eq!(
        bench_guard.status.code(),
        Some(ExitCode::Usage.code()),
        "bench on prod with --read-only must still refuse writes with exit 2: {}",
        combined_output(&bench_guard)
    );
    let bench_msg = combined_output(&bench_guard);
    assert!(
        bench_msg.contains("--allow-write"),
        "bench prod refusal must tell the user about --allow-write: {bench_msg}"
    );

    let version = run_cli(&["version"]);
    assert_eq!(version.status.code(), Some(ExitCode::Success.code()));
    let version_out = String::from_utf8_lossy(&version.stdout);
    assert!(
        version_out.starts_with("Ignatius "),
        "README says `ignatius version` answers `Ignatius` and a version number, got {version_out:?}"
    );
}

#[test]
fn readme_local_links_anchors_and_incoming_anchors_resolve() {
    let root = repo_root();
    let readme_anchors = anchors_in(README);

    for required in [
        "tour",
        "on-production",
        "in-scripts-and-ci",
        "try-it",
        "limits",
        "where-it-is-going",
        "documentation",
        "configuration-profiles-configtoml",
    ] {
        assert!(
            readme_anchors.contains(required),
            "README.md is missing expected anchor #{required}"
        );
    }

    for url in extract_markdown_links(README) {
        if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
            continue;
        }
        let (target_path, fragment) = if let Some(frag) = url.strip_prefix('#') {
            (root.join("README.md"), Some(frag))
        } else if let Some((path, frag)) = url.split_once('#') {
            (root.join(path), Some(frag))
        } else {
            (root.join(url), None)
        };
        assert!(
            target_path.exists(),
            "README.md link target does not exist: {url} ({})",
            target_path.display()
        );
        if let Some(frag) = fragment {
            let text = std::fs::read_to_string(&target_path)
                .unwrap_or_else(|err| panic!("failed to read {}: {err}", target_path.display()));
            let target_anchors = anchors_in(&text);
            assert!(
                target_anchors.contains(frag),
                "README.md link anchor #{frag} does not exist in {}",
                target_path.display()
            );
        }
    }

    let mut markdown_files = Vec::new();
    collect_markdown_files(&root.join("docs"), &mut markdown_files);
    for entry in std::fs::read_dir(&root).expect("read repo root") {
        let path = entry.expect("root entry").path();
        if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            markdown_files.push(path);
        }
    }

    for path in markdown_files {
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
        let mut rest = text.as_str();
        while let Some((_, after)) = rest.split_once("README.md#") {
            let frag: String = after
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
                .collect();
            if !frag.is_empty() {
                assert!(
                    readme_anchors.contains(&frag),
                    "{} links to missing README anchor README.md#{frag}",
                    path.display()
                );
            }
            rest = after;
        }
    }
}

#[test]
fn banner_svgs_have_valid_refs_matching_viewport_reduced_motion_and_no_unused_crown_glow() {
    let dark_open = BANNER_DARK
        .split_once("<svg ")
        .and_then(|(_, rest)| rest.split_once('>'))
        .map(|(attrs, _)| attrs)
        .expect("banner-dark.svg must have an <svg> root tag");
    let light_open = BANNER_LIGHT
        .split_once("<svg ")
        .and_then(|(_, rest)| rest.split_once('>'))
        .map(|(attrs, _)| attrs)
        .expect("banner-light.svg must have an <svg> root tag");

    for attr in ["viewBox", "width", "height"] {
        assert_eq!(
            extract_attribute(dark_open, attr),
            extract_attribute(light_open, attr),
            "banner dark and light SVGs must share identical {attr}"
        );
    }

    assert!(
        !BANNER_LIGHT.contains("crown-glow"),
        "banner-light.svg must not define or reference unused crown-glow"
    );
    assert!(
        BANNER_DARK.contains(r#"id="crown-glow-dark""#)
            && BANNER_DARK.contains("url(#crown-glow-dark)"),
        "banner-dark.svg must keep and reference crown-glow-dark"
    );

    for (name, svg) in [
        ("docs/assets/banner-dark.svg", BANNER_DARK),
        ("docs/assets/banner-light.svg", BANNER_LIGHT),
    ] {
        assert!(
            svg.contains("@media (prefers-reduced-motion: reduce)")
                && svg.contains(".horizon-rule, .ember-glow, .ember-core { animation: none; }"),
            "{name} must disable animations under prefers-reduced-motion"
        );

        let all_ids: BTreeSet<&str> = collect_attr_values(svg, "id=\"", '"').into_iter().collect();
        let all_refs: BTreeSet<&str> = collect_attr_values(svg, "url(#", ')').into_iter().collect();
        for target in &all_refs {
            assert!(
                all_ids.contains(target),
                "{name} references url(#{target}) without a matching id"
            );
        }

        let (_, defs_section) = svg
            .split_once("<defs>")
            .and_then(|(_, rest)| rest.split_once("</defs>"))
            .map(|(defs, _)| ("", defs))
            .unwrap_or_else(|| panic!("{name} must contain a <defs> section"));
        let def_ids = collect_attr_values(defs_section, "id=\"", '"');
        assert!(!def_ids.is_empty(), "{name} <defs> should not be empty");
        for def_id in def_ids {
            assert!(
                all_refs.contains(def_id),
                "{name} defines unused <defs> id {def_id:?}"
            );
        }
    }

    assert!(
        !RENDER_BANNER_PY.contains("crown-glow-{tid}"),
        "scripts/render-banner.py must not emit crown-glow unconditionally for both themes"
    );
    assert!(
        RENDER_BANNER_PY.contains(r#"id="crown-glow-dark""#)
            && RENDER_BANNER_PY.contains("url(#crown-glow-dark)"),
        "scripts/render-banner.py must emit and reference crown-glow-dark for the dark banner"
    );
}
