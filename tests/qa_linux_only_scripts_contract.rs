//! QA contract: a script that only ever runs on Ubuntu is tried on Linux only.
//!
//! The jobs that sign and publish use its Bash and its tools. A Mac has others, and
//! GitHub's Macs hide that, because GitHub adds to them. So a test of such a script can be
//! green on every pull request and fail on the owner's Mac after the merge (issue 506).
//! A test that returns early elsewhere still counts as passed there, so it must not be
//! compiled there at all.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const WORKFLOWS: [&str; 2] = ["release-sign", "release-publish"];
const ON_LINUX: &str = "#[cfg(target_os = \"linux\")]";
/// In two parts, so that this file does not look like one that starts a program.
const STARTS_A_PROGRAM: &str = concat!("Command", "::new(");

fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

/// Every Rust file below a folder.
fn sources(folder: &str) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    let mut open = vec![repository(folder)];
    while let Some(directory) = open.pop() {
        for entry in std::fs::read_dir(&directory).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                open.push(path);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let text = read(&path);
                found.insert(path, text);
            }
        }
    }
    found
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The names of the steps in the two workflows that run a script.
fn script_steps() -> BTreeSet<String> {
    let mut steps = BTreeSet::new();
    for workflow in WORKFLOWS {
        let text = read(&repository(&format!(".github/workflows/{workflow}.yml")));
        let before = steps.len();
        for step in text.split("\n      - ").skip(1) {
            let name = step.lines().next().and_then(|at| at.strip_prefix("name: "));
            if step.contains("\n        run: ") {
                steps.insert(name.expect("a script without a name").to_owned());
            }
        }
        assert!(steps.len() > before, "{workflow} runs no script");
    }
    steps
}

/// What another system compiles: the text without the items that are for Linux alone.
/// Only that one attribute counts. A wider condition lets a Mac in.
fn elsewhere(text: &str) -> String {
    if text
        .lines()
        .any(|line| line == "#![cfg(target_os = \"linux\")]")
    {
        return String::new();
    }
    let mut kept = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line.trim_start() != ON_LINUX {
            kept.push_str(line);
            kept.push('\n');
            continue;
        }
        // rustfmt puts the end of an item below its start. An end that is taken too early
        // leaves some of the item in the text, which is refused and not overlooked.
        let own = indentation(line);
        let mut open = false;
        for line in lines.by_ref() {
            let word = line.trim_start();
            let level = indentation(line);
            let closes = level <= own && word == "}";
            let ends = level == own && !open && line.ends_with(['}', ';', ',']);
            if closes || ends {
                break;
            }
            open |= level == own && line.ends_with('{');
        }
    }
    kept
}

/// The items at the left margin, each under the name that others use for it.
fn items(text: &str) -> Vec<(String, String)> {
    let mut found = vec![(String::new(), String::new())];
    for line in text.lines() {
        let start = line.strip_prefix("pub ").unwrap_or(line);
        let start = start.strip_prefix("async ").unwrap_or(start);
        let name = start.split_once(' ').and_then(|(kind, rest)| {
            let kinds = [
                "fn",
                "const",
                "static",
                "mod",
                "struct",
                "enum",
                "trait",
                "type",
                "use",
                "impl",
                "macro_rules!",
            ];
            let of = rest.split_once(" for ").map_or(rest, |(_, of)| of);
            let of = if kind == "impl" { of } else { rest };
            kinds.contains(&kind).then(|| words(of).next())?
        });
        if let Some(name) = name {
            found.push((name.to_owned(), String::new()));
        }
        let (_, text) = found.last_mut().expect("an item");
        text.push_str(line);
        text.push('\n');
    }
    found
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !(letter.is_alphanumeric() || letter == '_'))
        .filter(|word| !word.is_empty())
}

/// What a file would do on another system with a script of the two workflows. `support`
/// has the helpers that several files share, by the name of their module.
fn faults(text: &str, steps: &BTreeSet<String>, support: &[(String, String)]) -> Vec<String> {
    let text = elsewhere(text);
    let mut faults = Vec::new();
    // By its name, however the workflow was found.
    for step in steps {
        if text.contains(&format!("\"{step}\"")) {
            faults.push(format!("takes the step {step:?}"));
        }
    }
    // Or every step in turn. An item is judged with all that it uses in this file.
    let mut by_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let own = items(&text);
    for (name, body) in own.iter().chain(support) {
        by_name.entry(name).or_default().push(body);
    }
    for (name, body) in &own {
        let mut seen = BTreeSet::from([name.as_str()]);
        let mut open = vec![body.as_str()];
        let (mut reads, mut starts) = (false, false);
        while let Some(body) = open.pop() {
            reads |= WORKFLOWS.iter().any(|workflow| body.contains(workflow));
            starts |= body.contains(STARTS_A_PROGRAM);
            for word in words(body) {
                if let Some(bodies) = by_name.get(word)
                    && seen.insert(word)
                {
                    open.extend(bodies);
                }
            }
        }
        if reads && starts {
            faults.push(format!("{name:?} reads the workflow and starts a program"));
        }
    }
    faults
}

fn support() -> Vec<(String, String)> {
    let files = sources("tests/support").into_iter();
    files
        .map(|(path, text)| {
            let name = path.file_stem().expect("a name").to_string_lossy();
            (name.into_owned(), text)
        })
        .collect()
}

/// The reason for the rule. A job on another system would need its tests there.
#[test]
fn the_jobs_that_sign_and_publish_run_on_ubuntu_alone() {
    for workflow in WORKFLOWS {
        let text = read(&repository(&format!(".github/workflows/{workflow}.yml")));
        let (_, jobs) = text.split_once("\njobs:\n").expect("jobs");
        let names = jobs
            .lines()
            .filter(|line| indentation(line) == 2 && !line.starts_with("  #"))
            .count();
        let ubuntu = jobs
            .lines()
            .filter(|line| line.starts_with("    runs-on: ubuntu-"))
            .count();
        assert!(names > 0 && names == ubuntu, "{workflow}: {ubuntu}/{names}");
    }
}

#[test]
fn no_script_of_those_jobs_is_tried_on_another_system() {
    let (steps, support) = (script_steps(), support());
    let mut on_linux = 0;
    let mut wrong = Vec::new();
    for folder in ["tests", "xtask"] {
        for (path, text) in sources(folder) {
            for fault in faults(&text, &steps, &support) {
                wrong.push(format!("{}: {fault}", path.display()));
            }
            // The same search has to find the tests that are there.
            let everywhere = text.replace(ON_LINUX, "");
            on_linux += usize::from(!faults(&everywhere, &steps, &support).is_empty());
        }
    }
    assert!(
        wrong.is_empty(),
        "put {ON_LINUX} on these:\n{}",
        wrong.join("\n")
    );
    assert!(on_linux >= 3, "only {on_linux} files try such a script");
}

/// The ways in which such a test can be written, each with and without the attribute.
#[test]
fn the_search_notices_each_way_to_run_such_a_script() {
    let (steps, support) = (script_steps(), support());
    let step = steps.first().expect("a step");
    let start = STARTS_A_PROGRAM;
    let [sign, publish] = WORKFLOWS;
    let shared = concat!("own_", "repository");
    let count = |text: &str| faults(text, &steps, &support).len();
    let samples = [
        // By name, with a helper from elsewhere.
        format!("#[test]\nfn a() {{\n    helper(\"{step}\");\n}}\n"),
        // All in one place.
        format!("#[test]\nfn a() {{\n    let w = \"{sign}.yml\";\n    {start}\"bash\");\n}}\n"),
        // The workflow and the shell each in a helper, below a module.
        format!(
            "const W: &str = \"{publish}.yml\";\nfn w() -> &'static str {{\n    W\n}}\nfn sh() {{\n    {start}\"sh\");\n}}\nmod steps {{\n    use super::{{sh, w}};\n    #[test]\n    fn a() {{\n        w();\n        sh();\n    }}\n}}\n"
        ),
        // The shell in a module that several files share.
        format!(
            "#[path = \"support/{shared}.rs\"]\nmod {shared};\n#[test]\nfn a() {{\n    {shared}::command(\"bash\").arg(\"{sign}.yml\");\n}}\n"
        ),
    ];
    for sample in &samples {
        assert!(count(sample) > 0, "overlooked:\n{sample}");
        assert_eq!(
            count(&format!("#![cfg(target_os = \"linux\")]\n{sample}")),
            0
        );
        // Not enough: each of these is compiled on a Mac, or is no attribute.
        for other in [
            "#[cfg(unix)]",
            "#[cfg(not(windows))]",
            "#[cfg(any(target_os = \"linux\", target_os = \"macos\"))]",
            "// #[cfg(target_os = \"linux\")]",
        ] {
            let other = sample.replace("#[test]", &format!("{other}\n#[test]"));
            assert!(count(&other) > 0, "overlooked:\n{other}");
        }
        let right = sample.replace("#[test]", &format!("{ON_LINUX}\n#[test]"));
        let right = right.replace("mod steps", &format!("{ON_LINUX}\nmod steps"));
        assert_eq!(count(&right), 0, "refused:\n{right}");
        // What follows a test for Linux is still looked at.
        let next = sample.replace("fn a()", "fn b()");
        assert!(count(&format!("{right}{next}")) > 0, "hidden:\n{next}");
    }
    // To read the workflow, or to start another program beside that, is fine anywhere.
    let apart = format!(
        "#[test]\nfn a() {{\n    read(\"{sign}.yml\");\n}}\n#[test]\nfn b() {{\n    {start}\"git\");\n}}\n"
    );
    assert_eq!(count(&apart), 0);
}
