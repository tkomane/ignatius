//! QA contract: one rule decides what is merged, and every place that tells a
//! person, an agent or GitHub what to do has to follow it. These tests compare the
//! places with each other and with what acts on them, not a file with itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const PLAYBOOK: &str = "docs/operations/agent-playbook.md";
const CONSTITUTION: &str = ".specify/memory/constitution.md";
const VERIFICATION: &str = "docs/operations/verification.md";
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

/// Every file below a directory, sorted.
fn files_below(directory: &str) -> Vec<PathBuf> {
    fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
        let entries = std::fs::read_dir(root().join(directory))
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        for entry in entries {
            let entry = entry.expect("a directory entry");
            let path = directory.join(entry.file_name());
            if entry.file_type().expect("a file type").is_dir() {
                collect(&path, files);
            } else {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    collect(Path::new(directory), &mut files);
    files.sort();
    files
}

/// Every Markdown file that gives instructions, with its text. Specifications, the
/// changelog and the status say what was done, so they stay as they are. So do the
/// dated sections of the verification document. Its other sections are rules.
fn instructions() -> Vec<(PathBuf, String)> {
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
        files.extend(files_below(directory).into_iter().filter(|path| {
            path.extension().is_some_and(|extension| extension == "md")
                && path != Path::new("docs/status.md")
                && !path.starts_with("docs/status")
        }));
    }
    files
        .into_iter()
        .map(|file| {
            let mut text = read(&file);
            if file == Path::new(VERIFICATION) {
                let mut dated = false;
                text = text
                    .lines()
                    .filter(|line| {
                        if line.starts_with("## ") {
                            dated = line.contains("2026");
                        }
                        !dated
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            (file, text)
        })
        .collect()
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

/// The sentences of a text, so that a limit in one does not cover for the next.
fn sentences(text: &str) -> Vec<String> {
    statements(text)
        .iter()
        .flat_map(|statement| statement.split(". ").map(str::to_owned))
        .collect()
}

/// Whether a sentence lets a pull request in because of QA or the checks. One that
/// only holds a merge back does not.
fn allows_a_merge(sentence: &str) -> bool {
    // The permissions of a role are not a sentence about pull requests.
    let sentence = sentence.replace("git merge", "");
    let because = [
        "green",
        "gates pass",
        "checks pass",
        "qa check",
        "sign-off",
        "signs off",
        "signed off",
        "signed it off",
    ];
    let holds_back = [
        "never merge",
        "do not merge",
        "holds the merge",
        "waits for the owner",
    ];
    sentence.contains("merge")
        && because.iter().any(|words| sentence.contains(words))
        && !holds_back.iter().any(|words| sentence.contains(words))
}

/// Whoever reads only one of these files must not learn there that green checks are
/// enough, or that they are enough for a pull request of a stranger or a bot. The
/// search covers every instruction, so a new file is covered as well.
#[test]
fn only_the_owners_own_pull_request_is_merged_on_qa() {
    let mut with_the_rule = Vec::new();
    for (file, text) in instructions() {
        for sentence in sentences(&text) {
            // "Review rules" are those between agents.
            let asks = sentence.replace("review rules", "");
            if ["pull request", "owner", "review"]
                .iter()
                .all(|words| asks.contains(words))
            {
                assert!(
                    [" not ", " no ", " without "]
                        .iter()
                        .any(|word| sentence.contains(word)),
                    "{} asks the owner for a review:{sentence}",
                    file.display()
                );
            }
            if !allows_a_merge(&sentence) {
                continue;
            }
            assert!(
                ["qa engineer", "qa check", "sign-off"]
                    .iter()
                    .any(|words| sentence.contains(words)),
                "{} allows a merge without QA:{sentence}",
                file.display()
            );
            assert!(
                ["owner's own", "owner's github account"]
                    .iter()
                    .any(|words| sentence.contains(words)),
                "{} allows a merge of anyone's pull request:{sentence}",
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
        QA_ROLE,
        "docs/operations/agent-orchestration.md",
        "docs/product/feature-train.md",
    ] {
        assert!(
            with_the_rule.iter().any(|found| found == Path::new(file)),
            "{file} no longer says when a pull request is merged"
        );
    }
}

/// The other half of the rule. A file that says how to merge also says what becomes of
/// the rest, and nothing gives a bot or an outsider a shorter way in.
#[test]
fn everyone_elses_pull_request_waits_for_the_owner() {
    let others = ["anyone else", "someone else", "the owner did not open"];
    for (file, text) in instructions() {
        let statements = statements(&text);
        let waits = statements.iter().any(|statement| {
            others.iter().any(|words| statement.contains(words))
                && statement.contains("waits for the owner")
        }) || statements
            .iter()
            .any(|statement| statement.contains("the owner then decides whether to merge"));
        let template = file == Path::new(".github/pull_request_template.md");
        if template
            || sentences(&text)
                .iter()
                .any(|sentence| allows_a_merge(sentence))
        {
            assert!(waits, "{}: anyone else's has to wait", file.display());
        }
        for statement in &statements {
            // "PR #121" is a report of one that was merged, not an instruction.
            let report = statement
                .split('#')
                .skip(1)
                .any(|rest| rest.starts_with(|letter: char| letter.is_ascii_digit()));
            let bot = [" bot ", " bot's ", "dependabot", "renovate"]
                .iter()
                .any(|words| statement.contains(words));
            let short_way = ["auto-merge", "automerge", "auto merge"]
                .iter()
                .any(|words| statement.contains(words));
            if !report && (short_way || (bot && statement.contains("merge"))) {
                assert!(
                    statement.contains("waits for the owner"),
                    "{} lets a bot's or an outsider's in:{statement}",
                    file.display()
                );
            }
        }
    }
    // The agents that merge read these. They name Dependabot, because its pull requests
    // look like the project's own.
    for file in ["AGENTS.md", "CLAUDE.md", CONSTITUTION, PLAYBOOK] {
        assert!(
            statements(&read(file)).iter().any(|statement| {
                statement.contains("dependabot") && statement.contains("waits for the owner")
            }),
            "{file}: Dependabot"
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

/// The account that owns the repository, from the address that the crate publishes.
fn owner() -> &'static str {
    env!("CARGO_PKG_REPOSITORY")
        .strip_prefix("https://github.com/")
        .and_then(|path| path.split('/').next())
        .expect("a repository on GitHub")
}

/// `CODEOWNERS` is the one thing GitHub acts on: it asks the owner for a review of a
/// pull request that someone else opened, and never asks an author. The account there,
/// the one in the instructions and the owner of the repository have to be the same.
#[test]
fn github_asks_the_owner_about_everyone_elses_pull_request() {
    // GitHub reads the first of the three places that has the file, and no other.
    for unread in ["CODEOWNERS", "docs/CODEOWNERS"] {
        assert!(!root().join(unread).exists(), "{unread} beside .github");
    }
    let owners = read(".github/CODEOWNERS");
    let active: Vec<Vec<&str>> = owners
        .lines()
        .map(|line| line.split('#').next().expect("a line"))
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|words| !words.is_empty())
        .collect();
    // The last pattern that matches a file decides, so a second line could take
    // files away from the owner.
    let account = format!("@{}", owner());
    assert_eq!(active, [["*", account.as_str()]], "every file, the owner");

    for file in ["AGENTS.md", "CLAUDE.md", PLAYBOOK] {
        assert!(
            read(file).contains(&format!("GitHub account** (`{}`)", owner()))
                || read(file).contains(&format!("GitHub account (`{}`)", owner())),
            "{file} does not say which account is the owner's"
        );
    }
    let dependabot = read(".github/dependabot.yml");
    assert!(
        !dependabot
            .lines()
            .any(|line| line.trim().starts_with("reviewers:")),
        "CODEOWNERS is the one place that says who reviews"
    );
}

/// What in a workflow or script would let a pull request in without the owner. The
/// text has to be in lower case.
fn lets_a_pull_request_in(text: &str) -> Option<&'static str> {
    // "gh  pr \<newline> merge" is the same command.
    let text = text
        .replace("\\\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let merge_request = text
        .match_indices("/pulls/")
        .any(|(start, _)| {
            text[start..]
                .split([' ', '"', '\''])
                .next()
                .is_some_and(|path| path.ends_with("/merge") || path.ends_with("/reviews"))
        })
        .then_some("a request that merges or reviews");
    merge_request.or_else(|| {
        [
            "gh pr merge",
            "gh pr review",
            "auto-merge",
            "automerge",
            "auto_merge",
            "mergepullrequest",
            "addpullrequestreview",
            "submitpullrequestreview",
            "pulls.merge",
            "pulls.createreview",
            "pulls.submitreview",
            "hub merge",
            "pull-requests: write",
            "permissions: write-all",
            "pull_request_target",
            "workflow_run:",
            "[workflow_run",
            "- workflow_run",
        ]
        .into_iter()
        .find(|words| text.contains(words))
    })
}

/// The rule is a text that people and agents follow. Nothing that runs by itself may
/// merge, approve or switch on auto-merge, or run a stranger's code with the rights of
/// the repository. `tests/workflow_contract.rs` holds the rights of each workflow.
#[test]
fn nothing_that_runs_by_itself_lets_a_pull_request_in() {
    let mut workflows = 0;
    for directory in [".github", ".githooks", "scripts", "xtask/src"] {
        for file in files_below(directory) {
            // Prose is held by the tests above.
            if file.extension().is_some_and(|extension| extension == "md") {
                continue;
            }
            let bytes = std::fs::read(root().join(&file)).expect("a file");
            let text = String::from_utf8_lossy(&bytes)
                .replace("\r\n", "\n")
                .to_lowercase();
            assert_eq!(lets_a_pull_request_in(&text), None, "{}", file.display());
            workflows += usize::from(file.starts_with(".github/workflows"));
        }
    }
    assert!(workflows > 0, "no workflow was read");

    // The search has to find what it looks for.
    for bad in [
        "run: gh pr merge --auto \"$url\"",
        "gh pr \\\n  review --approve 1",
        "gh api -x put repos/o/r/pulls/$n/merge -f sha=$h",
        "gh api \"repos/o/r/pulls/7/reviews\" -f event=approve",
        "on:\n  workflow_run:\n    workflows: [ci]",
        "on: [push, pull_request_target]",
        "permissions:\n  pull-requests: write",
    ] {
        assert!(lets_a_pull_request_in(bad).is_some(), "{bad}");
    }
    let harmless = "git merge-base head; --jq '.workflow_runs[0]'; merge-multiple: false";
    assert_eq!(lets_a_pull_request_in(harmless), None);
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
        assert!(
            leads_to(file, "quality-assurance"),
            "{file} does not lead to the rule"
        );
    }
}

/// Whether a file has a link to a heading that starts like this. Each such link has to
/// arrive: the page is there and has the heading.
fn leads_to(file: &str, section: &str) -> bool {
    let text = read(file);
    let mut arrived = false;
    for link in text
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
    {
        let Some((path, wanted)) = link.split_once('#') else {
            continue;
        };
        if !wanted.starts_with(section) {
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
        arrived = true;
    }
    arrived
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
    let carries = |file: &str, rule: &[&str]| {
        // Line breaks and the mark of a comment do not count.
        let text = read(file)
            .replace("\n# ", " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        rule.iter().any(|words| text.contains(words))
    };
    // 1.6.0: The fire, and the way to it.
    for file in files.into_iter().filter(|file| !file.is_empty()) {
        if file.starts_with("tests/") {
            assert!(root().join(file).is_file(), "{file} is not there");
        } else {
            assert!(leads_to(file, "the-fire"), "{file} does not lead to it");
        }
    }
    // 1.5.0: where a dated entry goes. The documents that its report named keep that.
    for file in [
        "AGENTS.md",
        "CLAUDE.md",
        "CONTRIBUTING.md",
        ".github/pull_request_template.md",
        "docs/status.md",
        PLAYBOOK,
        "docs/operations/agent-orchestration.md",
        VERIFICATION,
        "docs/product/feature-train.md",
        "docs/product/acceptance.md",
        "docs/product/agent-delivery-plan.md",
    ] {
        assert!(
            carries(file, &["docs/status/entries/", "#where-a-new-entry-goes"]),
            "{file} no longer says where an entry goes"
        );
    }
    // 1.4.0: the documents that its report named keep that rule.
    for file in [
        "AGENTS.md",
        "CLAUDE.md",
        "CONTRIBUTING.md",
        ".github/pull_request_template.md",
        ".github/CODEOWNERS",
        QA_ROLE,
        PLAYBOOK,
        "docs/operations/agent-orchestration.md",
        VERIFICATION,
        "docs/product/feature-train.md",
    ] {
        assert!(
            carries(
                file,
                &[
                    "waits for the owner",
                    "wait for the owner",
                    "The owner then decides",
                ]
            ),
            "{file} no longer carries the merge rule"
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
