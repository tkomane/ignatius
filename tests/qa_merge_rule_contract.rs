//! QA contract: one rule decides what is merged, and every place that tells a
//! person, an agent or GitHub what to do has to follow it. These tests compare the
//! places with each other and with what acts on them, not a file with itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const PLAYBOOK: &str = "docs/operations/agent-playbook.md";
const CONSTITUTION: &str = ".specify/memory/constitution.md";
const QA_ROLE: &str = ".opencode/agent/qa.md";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: impl AsRef<Path>) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

/// Every Markdown file that gives instructions. Specifications, the changelog, the
/// status and the verification record say what was done, so they stay as they are.
fn instructions() -> Vec<PathBuf> {
    fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
        let entries = std::fs::read_dir(root().join(directory))
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        for entry in entries {
            let entry = entry.expect("a directory entry");
            let path = directory.join(entry.file_name());
            if entry.file_type().expect("a file type").is_dir() {
                collect(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "md") {
                files.push(path);
            }
        }
    }
    let mut files = ["AGENTS.md", "CLAUDE.md", "CONTRIBUTING.md", "README.md"]
        .map(PathBuf::from)
        .to_vec();
    for directory in [
        ".agents",
        ".claude",
        ".github",
        ".opencode",
        ".specify",
        "docs",
    ] {
        collect(Path::new(directory), &mut files);
    }
    let records = ["docs/status.md", "docs/operations/verification.md"].map(Path::new);
    files.retain(|file| !records.contains(&file.as_path()));
    files.sort();
    files
}

/// The paragraphs and list items of a text, each on one line and in lower case.
fn statements(text: &str) -> Vec<String> {
    let mut statements = vec![String::new()];
    for line in text.lines().map(str::trim) {
        let number = line.trim_start_matches(|letter: char| letter.is_ascii_digit());
        let item = line.starts_with("- ") || (number != line && number.starts_with(". "));
        if line.is_empty() || item {
            statements.push(String::new());
        }
        let last = statements.last_mut().expect("a statement");
        last.push(' ');
        last.push_str(&line.to_lowercase());
    }
    statements.retain(|statement| !statement.trim().is_empty());
    statements
}

fn headings(text: &str) -> Vec<&str> {
    let mut code = false;
    text.lines()
        .filter_map(|line| {
            code ^= line.trim_start().starts_with("```");
            let title = line.trim_start_matches('#');
            (!code && title != line).then(|| title.trim())
        })
        .collect()
}

/// The anchor that GitHub gives a heading.
fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|letter| letter.is_alphanumeric() || " -_".contains(*letter))
        .map(|letter| if letter == ' ' { '-' } else { letter })
        .collect()
}

/// Whoever reads only one of these files must not learn there that green checks are
/// enough. The search covers every instruction, so a new file is covered as well.
#[test]
fn no_instruction_merges_without_qa_or_waits_for_the_owner() {
    let mut with_the_rule = Vec::new();
    for file in instructions() {
        for statement in statements(&read(&file)) {
            if ["pull request", "owner", "review"]
                .iter()
                .all(|words| statement.contains(words))
            {
                assert!(
                    [" not ", " no ", " without "]
                        .iter()
                        .any(|word| statement.contains(word)),
                    "{} asks the owner for a review:{statement}",
                    file.display()
                );
            }
            let merges = statement.contains("merge") && !statement.contains("never merge");
            let on_checks = ["green", "gates pass", "checks pass"]
                .iter()
                .any(|words| statement.contains(words));
            if !merges || !on_checks {
                continue;
            }
            assert!(
                ["qa engineer", "sign-off"]
                    .iter()
                    .any(|words| statement.contains(words)),
                "{} allows a merge without QA:{statement}",
                file.display()
            );
            with_the_rule.push(file.clone());
        }
    }
    for file in [
        "AGENTS.md",
        "CLAUDE.md",
        "CONTRIBUTING.md",
        CONSTITUTION,
        PLAYBOOK,
        "docs/operations/agent-orchestration.md",
        "docs/product/feature-train.md",
    ] {
        assert!(
            with_the_rule.iter().any(|found| found == Path::new(file)),
            "{file} no longer says when a pull request is merged"
        );
    }
}

/// The right to merge must not grow into the right to release: each file that gives
/// the first also keeps the second for the owner.
#[test]
fn a_file_that_lets_an_agent_merge_keeps_releases_for_the_owner() {
    for file in [
        "AGENTS.md",
        "CLAUDE.md",
        CONSTITUTION,
        PLAYBOOK,
        "docs/product/feature-train.md",
    ] {
        let statements = statements(&read(file));
        let all = |words: &[&str]| {
            statements
                .iter()
                .any(|statement| words.iter().all(|word| statement.contains(word)))
        };
        assert!(all(&["sign", "check", "green"]), "{file}: the merge rule");
        assert!(
            all(&["tag", "sign", "publish", "owner authority"])
                || all(&["tagging", "signing", "publishing", "owner"])
                || all(&["tags and releases stay owner-only"]),
            "{file}: a release needs the owner"
        );
    }
}

/// GitHub asks everyone on an active line of `CODEOWNERS` for a review, whatever the
/// comments around it say. Dependabot can ask for one too.
#[test]
fn github_asks_nobody_for_a_review() {
    for file in ["CODEOWNERS", "docs/CODEOWNERS", ".github/CODEOWNERS"] {
        let Ok(owners) = std::fs::read_to_string(root().join(file)) else {
            continue;
        };
        for line in owners.lines().map(str::trim) {
            assert!(line.is_empty() || line.starts_with('#'), "{file}: {line}");
        }
    }
    let dependabot = read(".github/dependabot.yml");
    assert!(
        !dependabot
            .lines()
            .any(|line| line.trim().starts_with("reviewers:")),
        "Dependabot asks for a review"
    );
}

/// The short texts send the reader on to the full rule. A heading that is renamed
/// would leave them with a link to the top of a long page, or a name of nothing.
#[test]
fn every_pointer_to_the_rule_arrives() {
    let section = "Quality assurance on every pull request";
    for (file, heading) in [
        (PLAYBOOK, section),
        ("AGENTS.md", "Getting a change merged"),
        (".github/pull_request_template.md", "Separate QA pass"),
    ] {
        assert!(headings(&read(file)).contains(&heading), "{file}");
    }
    // Named in words, not as a link.
    for (file, heading) in [
        (QA_ROLE, section),
        (".github/CODEOWNERS", "Getting a change merged"),
        (PLAYBOOK, "Separate QA pass"),
    ] {
        assert!(read(file).contains(&format!("\"{heading}\"")), "{file}");
    }
    for file in [
        "AGENTS.md",
        "CLAUDE.md",
        PLAYBOOK,
        "docs/operations/agent-orchestration.md",
        "docs/operations/verification.md",
        "docs/product/feature-train.md",
    ] {
        let text = read(file);
        let mut arrived = 0;
        for link in text
            .split("](")
            .skip(1)
            .filter_map(|rest| rest.split(')').next())
        {
            let Some((path, wanted)) = link.split_once('#') else {
                continue;
            };
            if !wanted.starts_with("quality-assurance") {
                continue;
            }
            let target = if path.is_empty() {
                PathBuf::from(file)
            } else {
                Path::new(file).parent().expect("a directory").join(path)
            };
            let page = read(&target);
            assert!(
                headings(&page)
                    .iter()
                    .any(|heading| anchor(heading) == wanted),
                "{file} points to {link}"
            );
            arrived += 1;
        }
        assert!(arrived > 0, "{file} does not lead to the rule");
    }
}

/// An amendment names the documents that were brought in line with it. The version
/// in the report, the one in the footer and those documents have to agree.
#[test]
fn the_constitution_and_the_documents_it_names_agree() {
    let text = read(CONSTITUTION);
    let (report, body) = text.split_once("-->").expect("the Sync Impact Report");
    let after = |text: &str, label: &str| -> String {
        let (_, rest) = text.split_once(label).unwrap_or_else(|| panic!("{label}"));
        rest.split([' ', '\n', ')']).next().expect("a word").into()
    };
    assert_eq!(after(report, " -> "), after(body, "**Version**: "));
    assert_eq!(
        after(report, "(Last Amended "),
        after(body, "**Last Amended**: ")
    );
    assert!(body.contains("principal QA engineer"), "the principle");

    let (_, named) = report
        .split_once("Updated affected docs and contracts:")
        .expect("the documents");
    let named = named
        .split("- Deferred")
        .next()
        .expect("the list")
        .replace("  - ", "");
    let files: Vec<&str> = named.split([',', '\n']).map(str::trim).collect();
    for file in files.into_iter().filter(|file| !file.is_empty()) {
        let text = read(file);
        assert!(
            file.starts_with("tests/") || text.contains("QA"),
            "{file} does not carry the amended rule"
        );
    }
}

/// The permissions of a role, in order.
fn commands(front_matter: &str) -> Vec<(String, String)> {
    let (_, commands) = front_matter
        .split_once("\n  bash:\n")
        .expect("command permissions");
    commands
        .lines()
        .take_while(|line| line.starts_with("    "))
        .map(|line| {
            let (pattern, verdict) = line.rsplit_once(": ").expect("a permission");
            (pattern.trim().trim_matches('"').into(), verdict.into())
        })
        .collect()
}

/// What opencode does with a command: the last pattern that matches decides.
fn verdict<'a>(commands: &'a [(String, String)], command: &str) -> &'a str {
    let matches = |pattern: &str| match pattern.strip_suffix('*') {
        // "gh *" stands for the bare command too.
        Some(start) => command.starts_with(start) || command == start.trim_end(),
        None => command == pattern,
    };
    commands
        .iter()
        .rfind(|(pattern, _)| matches(pattern))
        .map(|(_, verdict)| verdict.as_str())
        .expect("a default")
}

/// The QA engineer may run the gate, and may not merge, release or remove a server
/// that another worker uses. A role that opencode cannot load signs nothing off.
#[test]
fn the_qa_role_can_do_its_work_and_no_more() {
    let front_matter = |file: &str| -> String {
        let text = read(file);
        let rest = text.strip_prefix("---\n").expect("front matter");
        rest.split_once("\n---\n").expect("its end").0.to_owned()
    };
    let fields = |text: &str| -> BTreeMap<String, String> {
        text.lines()
            .filter(|line| !line.starts_with(' '))
            .map(|line| line.split_once(':').expect("a field"))
            .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
            .collect()
    };
    let qa = front_matter(QA_ROLE);
    let own = fields(&qa);
    let sibling = fields(&front_matter(".opencode/agent/reviewer.md"));
    assert!(own.keys().eq(sibling.keys()), "{own:?}");
    assert_eq!(own["mode"], sibling["mode"]);
    // A plain YAML value ends at ": " and at " #".
    assert!(
        !own["description"].contains(": ") && !own["description"].contains(" #"),
        "{}",
        own["description"]
    );

    let orchestration = read("docs/operations/agent-orchestration.md");
    let rows: Vec<&str> = orchestration
        .lines()
        .filter(|line| line.starts_with("| Principal QA engineer |"))
        .collect();
    assert_eq!(rows.len(), 2, "one role and one route");
    assert!(rows[0].contains(QA_ROLE), "{}", rows[0]);
    assert!(rows[1].contains(&own["model"]), "{}", rows[1]);

    let commands = commands(&qa);
    for command in [
        "cargo --locked xtask verify",
        "cargo --locked xtask db up",
        "cargo --locked test --test cli_contract",
        "git diff main",
    ] {
        assert_eq!(verdict(&commands, command), "allow", "{command}");
    }
    for command in [
        "git push origin main",
        "git merge main",
        "git tag v0.1.0",
        "gh pr merge 1",
        "cargo publish",
        "cargo install --path .",
    ] {
        assert_eq!(verdict(&commands, command), "deny", "{command}");
    }
    for command in [
        "cargo --locked xtask db down",
        "cargo --locked xtask install",
        "cosign sign-blob archive",
        "rm -rf target",
    ] {
        assert_ne!(verdict(&commands, command), "allow", "{command}");
    }
}
