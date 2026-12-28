//! QA contract: the public page about the pipeline stays true.
//!
//! `docs/operations/pipeline.md` tells a stranger which checks a change passes, how to
//! verify a download and what each workflow file does. Nobody would notice when a job,
//! a file or the signer changed and the page did not. So these tests read the page and
//! its pictures as a reader does, and hold them against the workflows themselves.

#![allow(clippy::print_stderr)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PAGE: &str = "docs/operations/pipeline.md";
const PICTURES: &str = "docs/assets/pipeline";
const GENERATOR: &str = "scripts/render-pipeline.py";
const NAMES: [&str; 3] = ["checks", "overview", "release"];
const VERSIONS: [&str; 4] = ["narrow-dark", "narrow-light", "wide-dark", "wide-light"];
const BY_HAND: &str = "workflow_dispatch";

fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repository(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .replace("\r\n", "\n")
}

/// `owner/name` of this repository on GitHub.
fn slug() -> &'static str {
    env!("CARGO_PKG_REPOSITORY")
        .strip_prefix("https://github.com/")
        .expect("a repository on GitHub")
}

// ---------------------------------------------------------------- the workflows

/// Every workflow by file name, without comments and empty lines.
fn workflows() -> BTreeMap<String, String> {
    std::fs::read_dir(repository(".github/workflows"))
        .expect("workflows")
        .map(|entry| entry.expect("a workflow").file_name())
        .map(|name| {
            let name = name.to_string_lossy().into_owned();
            let code: Vec<String> = read(&format!(".github/workflows/{name}"))
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
                .map(str::to_owned)
                .collect();
            (name, code.join("\n") + "\n")
        })
        .collect()
}

/// The lines below a key, up to the next one that is not deeper.
fn below<'a>(lines: &[&'a str], key: &str) -> Vec<&'a str> {
    let depth = key.len() - key.trim_start().len();
    lines
        .iter()
        .skip_while(|line| line.split(" #").next().unwrap_or_default().trim_end() != key)
        .skip(1)
        .take_while(|line| line.len() - line.trim_start().len() > depth)
        .copied()
        .collect()
}

/// The keys directly below a key that stands at the left margin.
fn children<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&key), "`{key}` has its values below it");
    below(&lines, key)
        .iter()
        .filter(|line| !line.starts_with("   "))
        .map(|line| line.trim().trim_end_matches(':'))
        .collect()
}

fn events(text: &str) -> BTreeSet<&str> {
    children(text, "on:").into_iter().collect()
}

/// Whether a job runs for an event. Only a condition that names events is understood,
/// and any other panics, because a guess would hide a job.
fn runs_for(condition: Option<&str>, event: &str) -> bool {
    let Some(condition) = condition else {
        return true;
    };
    condition.split(" || ").any(|case| {
        let case = case.trim_matches(['(', ')']);
        let mut parts = case.split(" && ");
        let asked = parts
            .next()
            .and_then(|part| part.strip_prefix("github.event_name == '"))
            .and_then(|part| part.strip_suffix('\''))
            .unwrap_or_else(|| panic!("teach the test {condition}"));
        // What a person chose for a run by hand is off unless they switch it on.
        let chosen = parts.next();
        assert!(
            chosen.is_none_or(|part| asked == BY_HAND && part.starts_with("inputs.")),
            "teach the test {condition}"
        );
        asked == event && chosen.is_none()
    })
}

/// `${{ github.event_name == 'x' && 'yes' || 'no' }}` for one event.
fn for_event(value: &str, event: &str) -> String {
    let Some(expression) = value.strip_prefix("${{ github.event_name == ") else {
        assert!(!value.contains("github."), "teach the test {value}");
        return value.trim_matches('"').to_owned();
    };
    let parts: Vec<&str> = expression.split('\'').collect();
    let ["", asked, " && ", yes, " || ", no, " }}"] = parts[..] else {
        panic!("teach the test {value}");
    };
    if event == asked { yes } else { no }.to_owned()
}

/// The names of all jobs that an event starts, one for each entry of a matrix. A push is
/// one to `main` here, and never a tag.
fn jobs_of(event: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (file, text) in workflows() {
        let lines: Vec<&str> = text.lines().collect();
        let filters = below(&below(&lines, "on:"), &format!("  {event}:"));
        let elsewhere = event == "push" && !filters.contains(&"    branches: [main]");
        if elsewhere || !events(&text).contains(event) {
            continue;
        }
        let jobs = below(&lines, "jobs:");
        for key in children(&text, "jobs:") {
            let job = below(&jobs, &format!("  {key}:"));
            let value = |name: &str| {
                job.iter()
                    .find_map(|line| line.strip_prefix(&format!("    {name}:")))
                    .map(str::trim)
            };
            if !runs_for(value("if"), event) {
                continue;
            }
            let name = for_event(value("name").unwrap_or(key), event);
            let Some((before, rest)) = name.split_once("${{ matrix.") else {
                assert!(!name.contains("${{"), "{file}: teach the test {name}");
                names.push(name);
                continue;
            };
            let (field, after) = rest.split_once(" }}").expect("a whole expression");
            let count = names.len();
            for line in below(&job, "      matrix:") {
                let line = line.trim().trim_start_matches("- ");
                let Some(values) = line.strip_prefix(&format!("{field}: ")) else {
                    continue;
                };
                for value in values.trim_matches(['[', ']']).split(", ") {
                    names.push(format!("{before}{}{after}", value.trim_matches('"')));
                }
            }
            assert!(names.len() > count, "{file}: {key} has no matrix.{field}");
        }
    }
    names.sort();
    names
}

// ---------------------------------------------------------------- the page

/// The rows of the table with this first line, as cells.
fn table(page: &str, head: &str) -> Vec<Vec<String>> {
    let (_, rows) = page
        .split_once(&format!("\n{head}\n"))
        .unwrap_or_else(|| panic!("no table `{head}`"));
    rows.lines()
        .skip(1)
        .take_while(|line| line.starts_with('|'))
        .map(|line| {
            line.trim_matches('|')
                .split(" | ")
                .map(|cell| cell.trim().to_owned())
                .collect()
        })
        .collect()
}

/// What stands between backticks.
fn code(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// The words of a picture that a person sees.
fn drawn(picture: &str) -> Vec<String> {
    picture
        .split("<text ")
        .skip(1)
        .map(|part| {
            let (text, _) = part.split_once("</text>").expect("a whole text");
            let words = text.split('>').skip(1);
            words
                .map(|word| word.split('<').next().unwrap_or_default())
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_owned()
        })
        .collect()
}

fn description(picture: &str) -> &str {
    let (_, rest) = picture.split_once("<desc ").expect("a description");
    let (_, words) = rest.split_once('>').expect("a whole tag");
    words.split('<').next().unwrap_or_default()
}

/// Every number that stands before "jobs" or "checks".
fn counts(text: &str) -> Vec<usize> {
    let words: Vec<&str> = text.split_whitespace().collect();
    words
        .windows(2)
        .filter(|pair| pair[1].starts_with("jobs") || pair[1].starts_with("checks"))
        .filter_map(|pair| pair[0].trim_start_matches(['"', '(']).parse().ok())
        .collect()
}

fn pictures() -> Vec<(String, String)> {
    NAMES
        .iter()
        .flat_map(|name| VERSIONS.map(|version| format!("{name}-{version}.svg")))
        .map(|file| {
            let text = read(&format!("{PICTURES}/{file}"));
            (file, text)
        })
        .collect()
}

// ---------------------------------------------------------------- the checks

/// A new, renamed or dropped job must reach the table. GitHub's own `CodeQL` is no job.
#[test]
fn the_table_of_checks_has_every_job_that_a_pull_request_starts() {
    let mut listed = Vec::new();
    for row in table(&read(PAGE), "| Check | What a pass tells you |") {
        let names = code(&row[0]);
        assert!(!names.is_empty(), "a row without a check: {row:?}");
        if let ([first, last], true) = (&names[..], row[0].contains("` to `")) {
            // `PostgreSQL 14` to `PostgreSQL 18`
            let (kind, first) = first.rsplit_once(' ').expect("a number at the end");
            let last = last.strip_prefix(kind).expect("the same kind").trim();
            let number = |text: &str| text.parse::<u32>().expect("a number");
            listed.extend((number(first)..=number(last)).map(|n| format!("{kind} {n}")));
        } else {
            listed.extend(names.iter().map(|name| (*name).to_owned()));
        }
    }
    listed.sort();
    assert_eq!(listed, jobs_of("pull_request"));
}

/// The page and the pictures give the number of jobs in many places.
#[test]
fn every_count_of_checks_is_the_number_of_jobs() {
    let jobs = jobs_of("pull_request").len();
    let page = read(PAGE);
    let told = counts(&page);
    assert!(told.len() >= 4, "the page counts the jobs: {told:?}");
    assert!(told.iter().all(|count| *count == jobs), "{jobs}: {told:?}");
    assert!(page.contains(&format!("\nAll {jobs} start together")));

    for (file, picture) in pictures() {
        let words = drawn(&picture);
        let told = counts(&words.join(" "));
        assert!(told.iter().all(|count| *count == jobs), "{file}: {told:?}");
        let described = counts(description(&picture));
        assert!(described.iter().all(|count| *count == jobs), "{file}");
        if file.starts_with("release") {
            continue;
        }
        assert!(!described.is_empty(), "{file} describes the number of jobs");
        assert!(
            !told.is_empty() || words.contains(&jobs.to_string()),
            "{file} shows the number of jobs: {words:?}"
        );
    }
}

/// "The same 20 jobs run once more" on `main`, and every week "all of these but macOS".
#[test]
fn main_and_the_weekly_run_start_the_jobs_that_the_page_says() {
    let for_a_change = jobs_of("pull_request");
    assert_eq!(jobs_of("push"), for_a_change);
    let weekly = jobs_of("schedule");
    let left_out: Vec<&String> = for_a_change
        .iter()
        .filter(|name| !weekly.contains(*name))
        .collect();
    assert_eq!(left_out, ["Test on macOS"]);
}

/// Every living page that could say what GitHub requires. Dated entries stay as they are.
fn pages() -> Vec<String> {
    let mut pages = [
        "README.md",
        "CONTRIBUTING.md",
        "SECURITY.md",
        "docs/status.md",
    ]
    .map(str::to_owned)
    .to_vec();
    for folder in ["docs/operations", "docs/security"] {
        for entry in std::fs::read_dir(repository(folder)).expect("a folder") {
            let name = entry.expect("a page").file_name();
            pages.push(format!("{folder}/{}", name.to_string_lossy()));
        }
    }
    pages.retain(|page| Path::new(page).extension().is_some_and(|end| end == "md"));
    pages
}

/// Paragraphs, list items and rows of a table, each on one line.
fn statements(text: &str) -> Vec<String> {
    let mut statements = vec![String::new()];
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("- ") || line.starts_with('|') {
            statements.push(String::new());
        }
        let last = statements.last_mut().expect("a statement");
        last.push_str(line);
        last.push_str(if line.is_empty() { "" } else { " " });
    }
    statements
}

/// `main` requires every job of a pull request and GitHub's own `CodeQL`. The ruleset is a
/// setting, which no test can read, so a new job fails here until somebody has asked for it.
#[test]
fn the_documents_call_every_check_of_a_pull_request_required() {
    let mut checks = jobs_of("pull_request");
    checks.push("CodeQL".to_owned());
    let verification = read("docs/operations/verification.md");
    let rule = statements(&verification)
        .into_iter()
        .find(|statement| statement.starts_with("The `main` ruleset"))
        .expect("what the ruleset requires");
    assert_eq!(
        counts(&rule),
        [checks.len()],
        "add the job to the ruleset of `main` first, then correct: {rule}"
    );
    for row in table(&verification, "| Gate | Command | Blocking |") {
        let runs_there = row[1].contains("in CI");
        assert!(!runs_there || row[2].starts_with("Yes"), "{row:?}");
    }

    let denials = [
        "not required",
        "not yet required",
        "not require",
        "not block",
    ];
    for page in pages() {
        for statement in statements(&read(&page)) {
            let named = checks.iter().find(|check| statement.contains(*check));
            let denied = denials.iter().any(|denial| statement.contains(denial))
                || (statement.contains("ruleset") && statement.contains("pending"));
            assert!(!denied || named.is_none(), "{page}: {statement}");
        }
    }
}

/// Each file is in the table once, and the table says of the right ones that a person
/// starts them.
#[test]
fn the_table_of_files_is_the_folder_of_workflows() {
    let workflows = workflows();
    let mut named = Vec::new();
    for row in table(&read(PAGE), "| File | What it does |") {
        let [name] = code(&row[0])[..] else {
            panic!("one file or pattern in a row: {row:?}");
        };
        let files: Vec<&String> = match name.split_once('*') {
            Some((start, end)) => workflows
                .keys()
                .filter(|file| file.starts_with(start) && file.ends_with(end))
                .collect(),
            None => workflows.keys().filter(|file| *file == name).collect(),
        };
        assert!(!files.is_empty(), "there is no {name}");
        for file in files {
            assert_eq!(
                row[1].contains("Started by hand"),
                events(&workflows[file]) == BTreeSet::from([BY_HAND]),
                "how {file} starts"
            );
            named.push(file.clone());
        }
    }
    named.sort();
    assert_eq!(named, workflows.keys().cloned().collect::<Vec<_>>());
}

/// "No workflow uses a stored secret."
#[test]
fn no_workflow_uses_a_stored_secret() {
    for (file, text) in workflows() {
        for use_of_one in ["secrets.", "secrets[", "secrets:", "toJSON(secrets"] {
            assert!(!text.contains(use_of_one), "{file}: {use_of_one}");
        }
    }
}

// ---------------------------------------------------------------- the commands

/// The values that an option has in a text, in order. A value ends at a space, or at the
/// quote that it began with.
fn option<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    text.split(&format!("{name} "))
        .skip(1)
        .map(|rest| match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or_default(),
            None => rest.split_whitespace().next().unwrap_or_default(),
        })
        .collect()
}

/// Whoever copies a command must ask for the signer that published releases have. The
/// publishing workflow asked for it before the files became public.
#[test]
fn the_commands_ask_for_the_signer_that_the_publishing_workflow_checked() {
    let page = read(PAGE);
    let publishing = workflows()["release-publish.yml"].clone();
    let (_, signer) = publishing.split_once("signer=\"").expect("a signer");
    let signer = signer.split('"').next().unwrap_or_default();
    for name in [
        "--certificate-identity",
        "--certificate-oidc-issuer",
        "--repo",
        "--signer-workflow",
        "--source-ref",
    ] {
        // `gh release create` of the publishing job names the repository too.
        let (_, checks) = publishing.split_once("cosign verify-blob").expect("cosign");
        let expected = option(checks, name)[0]
            .replace("${signer}", signer)
            .replace("$signer", signer)
            .replace("${GITHUB_REPOSITORY}", slug())
            .replace("$GITHUB_REPOSITORY", slug())
            .replace("${TAG}", "v$version");
        // Once for macOS and Linux, and once for Windows.
        assert_eq!(option(&page, name), [&expected; 2], "{name}");
        let left_open = expected.replace("$version", "");
        assert!(!left_open.contains('$'), "teach the test {expected}");
    }
}

/// The version is one that was released, the same in each block, and the answer shown
/// belongs to it.
#[test]
fn the_commands_use_one_version_that_has_release_notes() {
    let page = read(PAGE);
    let after = |start: &str| {
        let (_, rest) = page.split_once(start).expect("a version");
        rest.split(['\n', '\'']).next().unwrap_or_default()
    };
    let version = after("\nversion=");
    assert_eq!(version, after("\n$version = '"));
    let notes = read(&format!("release-notes/{version}.md"));
    assert!(notes.starts_with(&format!("# Ignatius {version}\n")));

    let (_, answer) = page.split_once("Verification succeeded!").expect("gh");
    let answer = answer.split("```").next().unwrap_or_default();
    let tags: Vec<&str> = answer
        .split("@refs/tags/")
        .skip(1)
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    assert_eq!(tags, vec![format!("v{version}"); 2]);
}

/// A name of a file that the release does not build would end in a 404.
#[test]
fn the_commands_download_the_archives_that_the_release_builds() {
    let release = workflows()["release.yml"].clone();
    let lines: Vec<&str> = release.lines().collect();
    let archive = below(&below(&lines, "jobs:"), "  archive:");
    let values = |field: &str| -> Vec<String> {
        below(&archive, "      matrix:")
            .iter()
            .filter_map(|line| line.trim().trim_start_matches("- ").strip_prefix(field))
            .map(|value| value.trim().to_owned())
            .collect()
    };
    let built: BTreeSet<String> = values("target:")
        .iter()
        .zip(values("format:"))
        .map(|(target, format)| format!("{target}.{format}"))
        .collect();
    assert_eq!(built.len(), 3);
    let page = read(PAGE);
    let offered: BTreeSet<String> = page
        .split("\"ignatius-$version-")
        .skip(1)
        .filter_map(|rest| rest.split_once('"').map(|(name, _)| name.to_owned()))
        .collect();
    assert_eq!(offered, built);
    let from = format!(
        "https://github.com/{}/releases/download/v$version/$part",
        slug()
    );
    assert_eq!(page.matches(&from).count(), 2);
}

/// `cargo xtask db up` and the like.
#[test]
fn the_commands_for_contributors_exist() {
    let page = read(PAGE);
    let xtask = read("xtask/src/main.rs");
    let commands: Vec<&str> = page
        .lines()
        .filter_map(|line| line.strip_prefix("cargo xtask "))
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .collect();
    assert!(!commands.is_empty());
    for command in commands {
        let words: Vec<&str> = command.split(' ').collect();
        assert!(xtask.contains(&format!("{words:?} =>")), "{command}");
    }
}

// ---------------------------------------------------------------- the pictures

/// The tags of a picture in order. Panics when one does not close, when a value has no
/// quotes, or when a bare `&` or `<` stands in a text.
fn tags<'a>(file: &str, picture: &'a str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut open: Vec<&str> = Vec::new();
    let mut rest = picture.trim_end();
    while let Some(start) = rest.find('<') {
        let (text, after) = rest.split_at(start);
        assert!(!text.contains('>'), "{file}: a bare > in {text}");
        assert!(!open.is_empty() || text.is_empty(), "{file}: {text}");
        for entity in text.split('&').skip(1) {
            let known = ["amp;", "lt;", "gt;"].iter().any(|e| entity.starts_with(e));
            assert!(known, "{file}: a bare & in {text}");
        }
        let (tag, after) = after[1..].split_once('>').expect("a whole tag");
        rest = after;
        if let Some(name) = tag.strip_prefix('/') {
            assert_eq!(open.pop(), Some(name), "{file} closes another tag");
            assert!(!open.is_empty() || rest.is_empty(), "{file} has two roots");
            continue;
        }
        let name = tag.split([' ', '/']).next().unwrap_or_default();
        assert!(name.chars().all(char::is_alphanumeric), "{file}: <{tag}>");
        let values: Vec<&str> = tag.trim_end_matches('/').split('"').collect();
        assert!(values.len() % 2 == 1, "{file}: a quote is open in <{tag}>");
        for before in values.iter().step_by(2).take(values.len() / 2) {
            assert!(before.starts_with(' ') || before.contains(' '), "{file}");
            assert!(before.ends_with('='), "{file}: <{tag}>");
        }
        found.push(tag);
        if !tag.ends_with('/') {
            open.push(name);
        }
    }
    assert!(
        open.is_empty() && rest.is_empty(),
        "{file}: {open:?} {rest}"
    );
    found
}

/// A picture that is not well-formed shows as a broken one, and the title and the
/// description are all that a screen reader has when somebody opens the file itself.
#[test]
fn every_picture_is_whole_and_says_what_it_shows() {
    let on_disk: BTreeSet<String> = std::fs::read_dir(repository(PICTURES))
        .expect("the pictures")
        .map(|entry| entry.expect("a picture").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    let pictures = pictures();
    let expected: BTreeSet<String> = pictures.iter().map(|(file, _)| file.clone()).collect();
    assert_eq!(on_disk, expected);

    for (file, picture) in &pictures {
        let tags = tags(file, picture);
        assert!(tags[0].starts_with("svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(tags[0].contains(" role=\"img\""), "{file}");
        for (part, least) in [("title", 2), ("desc", 12)] {
            let (_, rest) = picture
                .split_once(&format!("<{part} id=\""))
                .unwrap_or_else(|| panic!("{file} has no {part}"));
            let (id, rest) = rest.split_once("\">").expect("an id");
            let words = rest.split('<').next().unwrap_or_default();
            assert!(words.split_whitespace().count() >= least, "{file}: {words}");
            let named = option(
                &tags[0].replace("labelledby=\"", "labelledby \""),
                "labelledby",
            )
            .iter()
            .any(|ids| ids.split(' ').any(|named| named == id));
            assert!(named, "{file} does not lead a screen reader to its {part}");
        }
    }
}

/// GitHub blocks scripts and everything from outside, so a picture that needs one is
/// broken there. Somebody who opens the file elsewhere must be safe too.
#[test]
fn no_picture_runs_a_script_or_asks_another_address() {
    for (file, picture) in pictures() {
        for tag in tags(&file, &picture) {
            let name = tag.split([' ', '/']).next().unwrap_or_default();
            for active in ["script", "foreignObject", "image", "use", "a", "iframe"] {
                assert_ne!(name, active, "{file}");
            }
            for attribute in tag.split(' ').skip(1) {
                assert!(!attribute.starts_with("on"), "{file}: {attribute}");
                assert!(!attribute.contains("href="), "{file}: {attribute}");
            }
        }
        let own = picture.replacen("xmlns=\"http://www.w3.org/2000/svg\"", "", 1);
        for outside in ["://", "\"//", "data:", "@import", "@font-face", "<!", "<?"] {
            assert!(!own.contains(outside), "{file}: {outside}");
        }
        assert_eq!(own.matches("url(").count(), own.matches("url(#").count());
    }
}

/// Only what CSS moves can be stopped by the media query, so nothing else may move.
#[test]
fn every_motion_stops_for_a_reader_who_asked_for_less() {
    let mut moving = 0;
    for (file, picture) in pictures() {
        for tag in tags(&file, &picture) {
            assert!(!tag.starts_with("animate") && !tag.starts_with("set "));
            assert!(!tag.contains("style=\"") || !tag.contains("animation"));
        }
        let Some((_, style)) = picture.split_once("<style>") else {
            assert!(!picture.contains("animation"), "{file}");
            continue;
        };
        let style = style.split("</style>").next().unwrap_or_default();
        assert!(!style.contains("transition"), "{file}");
        let (before, reduced) = style
            .split_once("@media (prefers-reduced-motion: reduce) {")
            .unwrap_or_else(|| panic!("{file} has no rule for less motion"));
        for line in before.lines().filter(|line| line.contains("animation")) {
            let selector = line.split('{').next().unwrap_or_default().trim();
            let stopped = format!("{selector} {{ animation: none; }}");
            assert!(reduced.contains(&stopped), "{file}: {selector} goes on");
            moving += 1;
        }
    }
    assert!(moving > 0, "nothing moves, so this test looks at nothing");
}

/// The four versions of a picture tell the same, whichever a browser takes.
#[test]
fn the_dark_and_the_light_picture_say_the_same() {
    let pictures: BTreeMap<String, String> = pictures().into_iter().collect();
    for name in NAMES {
        for shape in ["narrow", "wide"] {
            let light = drawn(&pictures[&format!("{name}-{shape}-light.svg")]);
            assert!(!light.is_empty());
            let dark = drawn(&pictures[&format!("{name}-{shape}-dark.svg")]);
            assert_eq!(light, dark, "{name}-{shape}");
        }
        for version in VERSIONS {
            assert_eq!(
                description(&pictures[&format!("{name}-{version}.svg")]),
                description(&pictures[&format!("{name}-wide-light.svg")])
            );
        }
    }
}

/// GitHub takes the first `<source>` that fits, so the order counts as well.
#[test]
fn the_page_offers_all_four_versions_of_each_picture() {
    let page = read(PAGE);
    let shown: Vec<&str> = page
        .split("<picture>\n")
        .skip(1)
        .map(|rest| rest.split("</picture>").next().unwrap_or_default())
        .collect();
    let mut named = BTreeSet::new();
    for block in &shown {
        let (_, name) = block.split_once("../assets/pipeline/").expect("a picture");
        let name = name.split('-').next().unwrap_or_default();
        named.insert(name);
        let mut expected = String::new();
        for (media, version) in [
            (
                "(max-width: 768px) and (prefers-color-scheme: dark)",
                "narrow-dark",
            ),
            ("(max-width: 768px)", "narrow-light"),
            ("(prefers-color-scheme: dark)", "wide-dark"),
        ] {
            writeln!(
                expected,
                "  <source media=\"{media}\" srcset=\"../assets/pipeline/{name}-{version}.svg\" />"
            )
            .expect("a line");
        }
        write!(
            expected,
            "  <img src=\"../assets/pipeline/{name}-wide-light.svg\" alt=\""
        )
        .expect("a line");
        let (_, alt) = block
            .split_once(&expected)
            .unwrap_or_else(|| panic!("{name}: expected\n{expected}\nfound\n{block}"));
        let alt = alt.split('"').next().unwrap_or_default();
        assert!(alt.split_whitespace().count() >= 12, "{name}: {alt}");
    }
    assert_eq!(named, BTreeSet::from(NAMES));
    assert_eq!(shown.len(), NAMES.len());
}

// ---------------------------------------------------------------- links and prose

/// The anchors that GitHub gives the headings of a page.
fn anchors(markdown: &str) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = BTreeSet::new();
    let mut fenced = false;
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced = !fenced;
        }
        let title = line.trim_start_matches('#');
        if fenced || title == line || !title.starts_with(' ') {
            continue;
        }
        // Of a link, only its words count.
        let mut words = String::new();
        let mut rest = title.trim();
        while let Some((before, after)) = rest.split_once("](") {
            words.push_str(before);
            rest = after.split_once(')').map_or("", |(_, after)| after);
        }
        words.push_str(rest);
        let anchor: String = words
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect();
        let mut unique = anchor.clone();
        let mut again = 0;
        while !found.insert(unique.clone()) {
            again += 1;
            unique = format!("{anchor}-{again}");
        }
    }
    found
}

/// Where the links and the pictures of a page lead.
fn links(markdown: &str) -> Vec<&str> {
    ["](", "src=\"", "srcset=\""]
        .iter()
        .flat_map(|start| markdown.split(start).skip(1))
        .filter_map(|rest| rest.split([')', '"', ' ']).next())
        .collect()
}

fn resolves(page: &str, link: &str) -> Result<(), String> {
    let (path, anchor) = link.split_once('#').unwrap_or((link, ""));
    let folder = Path::new(page).parent().expect("a folder");
    let target = if path.is_empty() {
        repository(page)
    } else {
        repository("").join(folder).join(path)
    };
    if !target.exists() {
        return Err(format!("{page}: {link} leads nowhere"));
    }
    let text = || std::fs::read_to_string(&target).unwrap_or_default();
    if anchor.is_empty() || anchors(&text()).contains(anchor) {
        return Ok(());
    }
    Err(format!("{page}: {link} names no heading"))
}

#[test]
fn every_link_of_the_page_leads_somewhere() {
    let page = read(PAGE);
    let own: Vec<&str> = links(&page)
        .into_iter()
        .filter(|link| !link.starts_with("https://"))
        .collect();
    assert!(own.len() > 30, "{own:?}");
    for link in own {
        resolves(PAGE, link).unwrap_or_else(|error| panic!("{error}"));
    }
}

/// A renamed heading breaks the links of the pages that send a reader here.
#[test]
fn the_pages_that_lead_here_name_a_heading_that_exists() {
    for page in [
        "README.md",
        "CONTRIBUTING.md",
        "SECURITY.md",
        "docs/operations/release.md",
        "docs/operations/verification.md",
    ] {
        let text = read(page);
        let here: Vec<&str> = links(&text)
            .into_iter()
            .filter(|link| {
                link.split('#')
                    .next()
                    .unwrap_or_default()
                    .ends_with("pipeline.md")
            })
            .collect();
        assert!(!here.is_empty(), "{page} does not lead to the guide");
        for link in here {
            resolves(page, link).unwrap_or_else(|error| panic!("{error}"));
        }
    }
}

/// The constitution's rule for prose, on the page and in what the pictures say.
#[test]
fn neither_the_page_nor_a_picture_has_a_long_dash() {
    let mut texts = pictures();
    texts.push((PAGE.to_owned(), read(PAGE)));
    for (file, text) in texts {
        for dash in ["\u{2013}", "\u{2014}", "&#", "&mdash;", "&ndash;"] {
            assert!(!text.contains(dash), "{file}: {dash}");
        }
    }
}

// ---------------------------------------------------------------- the generator

fn python() -> Option<&'static str> {
    let found = ["python3", "python"].into_iter().find(|name| {
        Command::new(name)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success() && output.stdout.starts_with(b"Python 3"))
    });
    if found.is_none() {
        // Cargo hides what a passing test says, so on GitHub, which has Python, a skip fails.
        assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "no Python 3");
        eprintln!("skipping: Python 3 is needed to draw the pictures again");
    }
    found
}

fn generate(python: &str, root: &Path, arguments: &[&str]) -> Output {
    Command::new(python)
        .arg("-B")
        .arg(root.join(GENERATOR))
        .args(arguments)
        .output()
        .expect("the generator starts")
}

/// The pictures as this checkout has them, so on Windows also with its line endings.
#[test]
fn the_pictures_are_the_ones_that_the_generator_draws() {
    let Some(python) = python() else { return };
    let output = generate(python, &repository(""), &["--check"]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
}

/// `--check` has to notice a changed, a missing and a converted file, and change nothing.
#[test]
fn the_check_of_the_generator_notices_a_file_that_differs() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().expect("a folder");
    let copy = root.path().join(GENERATOR);
    std::fs::create_dir_all(copy.parent().expect("a folder")).expect("a folder");
    std::fs::write(&copy, read(GENERATOR)).expect("the generator");
    let drawn = generate(python, root.path(), &[]);
    assert!(drawn.status.success(), "{drawn:?}");
    assert!(generate(python, root.path(), &["--check"]).status.success());

    let picture = root.path().join(PICTURES).join("checks-wide-dark.svg");
    let good = std::fs::read_to_string(&picture).expect("a picture");
    let edited = good.replacen("Linux", "Minix", 1);
    let converted = good.replace('\n', "\r\n");
    for bad in [Some(edited), Some(converted), None] {
        match &bad {
            Some(text) => std::fs::write(&picture, text).expect("a file"),
            None => std::fs::remove_file(&picture).expect("no file"),
        }
        let output = generate(python, root.path(), &["--check"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains("checks-wide-dark.svg"), "{said}");
        assert_eq!(said.lines().count(), 1, "{said}");
        assert_eq!(std::fs::read_to_string(&picture).ok(), bad);
    }
}
