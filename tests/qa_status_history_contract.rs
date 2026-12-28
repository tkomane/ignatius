//! QA contract: the status is one short page, its history is an archive that keeps every
//! entry, and a new entry is a file of its own. Whoever follows a link or an instruction
//! has to arrive there. Nothing here needs the git history, and line endings do not count.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

const PAGE: &str = "docs/status.md";
const ARCHIVE: &str = "docs/status/archive";
const ENTRIES: &str = "docs/status/entries";
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: impl AsRef<Path>) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

/// The names in a folder of the repository, as they are spelled there.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root().join(folder))
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| {
            let name = entry.expect("a directory entry").file_name();
            name.into_string().expect("a name in UTF-8")
        })
        .collect();
    names.sort();
    names
}

/// Every Markdown file in a folder and below it.
fn markdown_below(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for name in names(folder) {
        let path = folder.join(&name);
        if root().join(&path).is_dir() {
            files.extend(markdown_below(&path));
        } else if name.ends_with(".md") {
            files.push(path);
        }
    }
    files
}

/// A repository path without `..`, so that it reads the same on every platform.
fn joined(folder: &Path, link: &str) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in Path::new(link).components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

/// Whether a path exists with this exact spelling. macOS and Windows would also open
/// another one, which GitHub and Linux do not.
fn exists(path: &Path) -> bool {
    let mut folder = PathBuf::new();
    path.components().all(|part| {
        let name = part.as_os_str().to_str().expect("a name in UTF-8");
        let found = root().join(&folder).is_dir() && names(&folder).iter().any(|it| it == name);
        folder.push(name);
        found
    })
}

/// The text without its code blocks. Their lines stay as empty ones.
fn without_code_blocks(text: &str) -> String {
    let mut fence: Option<&str> = None;
    text.lines()
        .map(|line| {
            let start = line.trim_start();
            let mark = ["```", "~~~"].into_iter().find(|it| start.starts_with(it));
            match (fence, mark) {
                (None, Some(_)) => fence = mark,
                (Some(open), Some(found)) if open == found => fence = None,
                (None, None) => return format!("{line}\n"),
                _ => {}
            }
            "\n".to_owned()
        })
        .collect()
}

/// Splits a text into prose and the content of its code spans.
fn prose_and_code(text: &str) -> (String, Vec<String>) {
    let text = without_code_blocks(text);
    let (mut prose, mut code) = (String::new(), Vec::new());
    let mut rest = text.as_str();
    while let Some(start) = rest.find('`') {
        let (before, marked) = rest.split_at(start);
        prose.push_str(before);
        let inside = marked.trim_start_matches('`');
        let mark = &marked[..marked.len() - inside.len()];
        // A span ends at a mark of the same length, in the same paragraph.
        let paragraph = &inside[..inside.find("\n\n").unwrap_or(inside.len())];
        let mut end = None;
        let mut from = 0;
        while let Some(at) = paragraph[from..].find('`').map(|at| at + from) {
            let after = paragraph[at..].trim_start_matches('`');
            let length = paragraph.len() - at - after.len();
            if length == mark.len() {
                end = Some(at);
                break;
            }
            from = at + length;
        }
        if let Some(end) = end {
            code.push(inside[..end].to_owned());
            rest = &inside[end + mark.len()..];
        } else {
            prose.push_str(mark);
            rest = inside;
        }
    }
    prose.push_str(rest);
    (prose, code)
}

/// The targets of the links in a text that stay in the repository.
fn local_links(text: &str) -> Vec<String> {
    let (prose, _) = prose_and_code(text);
    let inline = prose
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split([')', ' ', '\n']).next());
    let references = prose.lines().filter_map(|line| {
        let (label, target) = line.trim_start().strip_prefix('[')?.split_once("]: ")?;
        (!label.contains(']')).then(|| target.split_whitespace().next())?
    });
    inline
        .chain(references)
        .map(|link| link.trim_matches(['<', '>']))
        .filter(|link| !link.contains("://") && !link.starts_with("mailto:"))
        .map(str::to_owned)
        .collect()
}

/// The headings of a level, without the marks.
fn headings(text: &str, level: usize) -> Vec<String> {
    let mark = format!("{} ", "#".repeat(level));
    without_code_blocks(text)
        .lines()
        .filter_map(|line| line.strip_prefix(&mark))
        .map(|title| title.trim().to_owned())
        .collect()
}

/// The anchors that GitHub gives to the headings of a page. A repeated one gets a number.
fn anchors(text: &str) -> BTreeSet<String> {
    let mut seen = BTreeMap::new();
    without_code_blocks(text)
        .lines()
        .filter_map(|line| {
            let title = line.trim_start_matches('#');
            let level = line.len() - title.len();
            ((1..=6).contains(&level) && title.starts_with(' ')).then(|| title.trim())
        })
        .map(|title| {
            let anchor: String = title
                .to_lowercase()
                .chars()
                .filter(|letter| letter.is_alphanumeric() || " -_".contains(*letter))
                .map(|letter| if letter == ' ' { '-' } else { letter })
                .collect();
            let count = seen.entry(anchor.clone()).or_insert(0);
            *count += 1;
            match *count {
                1 => anchor,
                more => format!("{anchor}-{}", more - 1),
            }
        })
        .collect()
}

/// Why a link in a file leads nowhere, or nothing when it arrives.
fn broken(file: &Path, link: &str) -> Option<String> {
    let (path, anchor) = link.split_once('#').unwrap_or((link, ""));
    let folder = file.parent().expect("a folder");
    let target = if path.is_empty() {
        file.to_path_buf()
    } else {
        match joined(folder, path) {
            Some(target) => target,
            None => return Some(format!("{}: {link} leaves the repository", file.display())),
        }
    };
    if !exists(&target) {
        return Some(format!("{}: {link} does not exist", file.display()));
    }
    let markdown = target.extension().is_some_and(|it| it == "md");
    (markdown && !anchor.is_empty() && !anchors(&read(&target)).contains(anchor))
        .then(|| format!("{}: {link} has no such heading", file.display()))
}

/// The dates in a heading, as year, month and day: `25 December 2026` or `2026-12-25`.
fn dates(heading: &str) -> Vec<(u32, u32, u32)> {
    let words: Vec<&str> = heading
        .split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '-')
        .collect();
    let written = words.windows(3).filter_map(|it| {
        let month = MONTHS.iter().position(|month| *month == it[1])?;
        let month = u32::try_from(month).ok()? + 1;
        Some((it[2].parse().ok()?, month, it[0].parse().ok()?))
    });
    let numbers = words.iter().filter_map(|word| iso_date(word));
    written.chain(numbers).collect()
}

/// A day that the calendar has, written `YYYY-MM-DD` with nothing around it.
fn iso_date(text: &str) -> Option<(u32, u32, u32)> {
    let digits = |part: &str, length: usize| -> Option<u32> {
        (part.len() == length && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse().ok())?
    };
    let mut parts = text.split('-');
    let year = digits(parts.next()?, 4)?;
    let month = digits(parts.next()?, 2)?;
    let day = digits(parts.next()?, 2)?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (parts.next().is_none() && (1..=last).contains(&day)).then_some((year, month, day))
}

/// What is wrong with an entry file, or nothing when it follows the rule.
fn entry_fault(name: &str, text: &str) -> Option<String> {
    let title = name.get(10..).and_then(|it| it.strip_suffix(".md"));
    let title = title.and_then(|it| it.strip_prefix('-')).unwrap_or("");
    let short = !title.is_empty()
        && title.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        });
    let Some((year, month, day)) = name.get(..10).and_then(iso_date).filter(|_| short) else {
        return Some(format!("{name}: not YYYY-MM-DD-short-title.md"));
    };
    let ending = format!(" - {day} {} {year}", MONTHS[month as usize - 1]);
    let first = text.lines().next().unwrap_or("");
    let named = first
        .strip_prefix("# ")
        .and_then(|it| it.strip_suffix(&ending))
        .is_some_and(|it| !it.trim().is_empty());
    if !named {
        return Some(format!("{name}: the first line is not `# Title{ending}`"));
    }
    if headings(text, 1).len() != 1 {
        return Some(format!("{name}: a file holds one entry"));
    }
    let content = text.lines().skip(1).any(|line| !line.trim().is_empty());
    (!content).then(|| format!("{name}: only a heading"))
}

/// The history moved two folders down, and its text is no use when its links stay behind.
#[test]
fn every_link_on_the_status_page_and_in_its_history_arrives() {
    let mut files = markdown_below(Path::new("docs/status"));
    files.push(PathBuf::from(PAGE));
    let (mut faults, mut links) = (Vec::new(), 0);
    for file in &files {
        for link in local_links(&read(file)) {
            links += 1;
            faults.extend(broken(file, &link));
        }
    }
    assert_eq!(faults, Vec::<String>::new());
    assert!(links > 150, "only {links} links were found");

    // The search has to see a wrong file, a wrong heading and a wrong spelling.
    let page = Path::new(PAGE);
    for link in [
        "status/archive/2026-08.md",
        "status/archive/2026-12.md#no-such-entry",
        "Status/archive/2026-12.md",
        "../../outside.md",
        "#no-such-heading",
    ] {
        assert!(broken(page, link).is_some(), "{link}");
    }
    let text = "[a](x.md) `[b](code.md)` [`c`](y.md#z)\n```\n[d](block.md)\n```\n[e]: w.md\n";
    assert_eq!(local_links(text), ["x.md", "y.md#z", "w.md"]);
}

/// Specifications, plans and instructions name entries, by link or by path. An entry that
/// moved again, or a link that still expects it on the page, fails here.
#[test]
fn every_way_into_the_status_arrives() {
    let mut files: Vec<PathBuf> = names(Path::new(""))
        .into_iter()
        .filter(|name| name.ends_with(".md"))
        .map(PathBuf::from)
        .collect();
    for folder in [".github", ".opencode", ".specify", "docs", "specs"] {
        files.extend(markdown_below(Path::new(folder)));
    }
    let (mut faults, mut links, mut paths) = (Vec::new(), 0, 0);
    for file in &files {
        let text = read(file);
        let folder = file.parent().expect("a folder");
        for link in local_links(&text) {
            let path = link.split('#').next().expect("a path");
            let Some(target) = joined(folder, path) else {
                continue;
            };
            if !path.is_empty() && (target == Path::new(PAGE) || target.starts_with("docs/status"))
            {
                links += 1;
                faults.extend(broken(file, &link));
            }
        }
        for path in prose_and_code(&text).1 {
            if path.starts_with("docs/status") && !path.contains(['Y', ' ']) {
                paths += 1;
                if !exists(Path::new(&path)) {
                    faults.push(format!("{}: `{path}` does not exist", file.display()));
                }
            }
        }
    }
    assert_eq!(faults, Vec::<String>::new());
    assert!(links > 120, "only {links} links were found");
    assert!(paths > 100, "only {paths} paths were found");
}

#[test]
fn every_entry_is_a_file_that_carries_its_own_date() {
    let files = names(Path::new(ENTRIES));
    let faults: Vec<String> = files
        .iter()
        .filter_map(|name| entry_fault(name, &read(Path::new(ENTRIES).join(name))))
        .collect();
    assert_eq!(faults, Vec::<String>::new());
    assert!(!files.is_empty());

    let good = "# A title - 5 January 2027\n\n- **What changed**: a thing.\n";
    assert_eq!(entry_fault("2027-01-05-a-title.md", good), None);
    for (name, text) in [
        ("2027-1-5-a-title.md", good),
        ("2027-02-30-a-title.md", good),
        ("2027-01-05.md", good),
        ("2027-01-05-A-Title.md", good),
        ("2027-01-05-a title.md", good),
        ("2027-01-05-a-title.txt", good),
        ("notes.md", good),
        ("2027-01-06-a-title.md", good),
        (
            "2027-01-05-a-title.md",
            "## A title - 5 January 2027\n\ntext\n",
        ),
        (
            "2027-01-05-a-title.md",
            "# A title - 05 January 2027\n\ntext\n",
        ),
        ("2027-01-05-a-title.md", "# A title - 5 January 2027\n"),
        ("2027-01-05-a-title.md", ""),
    ] {
        assert!(entry_fault(name, text).is_some(), "{name}: {text}");
    }
    let two = format!("{good}\n# Another - 5 January 2027\n\ntext\n");
    assert!(entry_fault("2027-01-05-a-title.md", &two).is_some());
}

/// The archive is closed. An entry that is taken out changes a number here, and so does
/// one that is added to it by habit.
#[test]
fn the_archive_keeps_every_entry_in_its_month() {
    let expected = [
        ("2026-09.md", 26),
        ("2026-10.md", 2),
        ("2026-11.md", 113),
        ("2026-12.md", 220),
        ("undated.md", 7),
    ];
    assert_eq!(names(Path::new(ARCHIVE)), expected.map(|(name, _)| name));
    for (name, count) in expected {
        let text = read(Path::new(ARCHIVE).join(name));
        let titles = headings(&text, 2);
        assert_eq!(
            titles.len(),
            count,
            "{ARCHIVE}/{name} is closed: a new entry is a file in {ENTRIES}"
        );
        let distinct: BTreeSet<_> = titles.iter().collect();
        assert_eq!(distinct.len(), count, "{name} holds an entry twice");
        for title in &titles {
            let months: Vec<String> = dates(title)
                .into_iter()
                .map(|(year, month, _)| format!("{year}-{month:02}.md"))
                .collect();
            if name == "undated.md" {
                assert!(months.is_empty(), "{name}: {title}");
            } else {
                assert_eq!(months, [name], "{title}");
            }
        }
    }
}

#[test]
fn the_page_holds_no_entry_and_leads_to_all_of_them() {
    let page = read(PAGE);
    for level in 1..=6 {
        for title in headings(&page, level) {
            assert!(dates(&title).is_empty(), "an entry on the page: {title}");
        }
    }
    assert_eq!(dates("Wave 9 - 2 March 2027"), [(2027, 3, 2)]);
    assert_eq!(dates("Wave 9 - 2027-03-02"), [(2027, 3, 2)]);

    let links: BTreeSet<String> = local_links(&page).into_iter().collect();
    assert!(links.contains("status/entries/"));
    for name in names(Path::new(ARCHIVE)) {
        let link = format!("status/archive/{name}");
        assert!(links.contains(&link), "the page does not lead to {link}");
    }
}

/// The page is all that most readers see, so what it says is open has to be what the
/// task files say, and its version the one that is built.
#[test]
fn the_page_names_the_version_and_the_open_tasks() {
    let page = read(PAGE);
    let version = format!(
        "The version in `Cargo.toml` is `{}`.",
        env!("CARGO_PKG_VERSION")
    );
    assert!(page.contains(&version), "{version}");

    let (_, section) = page.split_once("\n## Not done\n").expect("a section");
    let section = section.split("\n## ").next().expect("its text");
    let listed: BTreeSet<(String, String)> = section
        .lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .flat_map(|row| {
            let (feature, rest) = row.split_once('`').expect("a feature");
            let tasks = rest.split('|').next().expect("its tasks");
            let number = feature.split('-').next().expect("a number").to_owned();
            tasks
                .split(',')
                .map(move |task| (number.clone(), task.trim().to_owned()))
                .collect::<Vec<_>>()
        })
        .collect();

    let mut open = BTreeSet::new();
    for feature in names(Path::new("specs")) {
        let file = Path::new("specs").join(&feature).join("tasks.md");
        // ADR-0012 closed this feature without building it, and the page says so.
        if feature == "001a-libpq-migration" || !root().join(&file).is_file() {
            continue;
        }
        let number = feature.split('-').next().expect("a number");
        for line in without_code_blocks(&read(&file)).lines() {
            if let Some(task) = line.trim_start().strip_prefix("- [ ] ") {
                let task = task.split([' ', ':']).next().expect("a task");
                open.insert((number.to_owned(), task.to_owned()));
            }
        }
    }
    assert_eq!(listed, open, "the page and the task files disagree");
}

/// Faults that the page listed and that are repaired, each as the whole sentence that
/// stood there, or as its first part where the rest is still open. What was repaired is
/// held by `qa_streaming_and_stops_contract.rs`, `qa_silent_keys_contract.rs`,
/// `qa_shared_keys_and_drops_contract.rs`, `qa_profile_values_contract.rs` and
/// `qa_notice_remarks_contract.rs`.
const REPAIRED: [&str; 11] = [
    "`listen` shows nothing until the wait ends, and keeps only the newest 500 notifications \
     without saying that it dropped older ones.",
    "A wrong `--output` path is noticed only at the end, and what arrived is then lost.",
    "`export` to standard output holds the whole result in memory.",
    "`Ctrl+C` during `restore-drill` can leave the scratch database behind.",
    "`Ctrl+K d` with nothing selected does nothing and does not say why.",
    "The same was found for `y`, `n` and `:`.",
    "At 80x24 the key guide does not say that it has more keys",
    "Paging through an inheritance parent can miss a row that shares its key with another.",
    "An object dropped while a report runs can end the report with an error.",
    "Profiling a routine uses its defaults or `NULL`, not the values that were typed.",
    "The detail and hint of a notice never reach the result of a routine.",
];

/// The repaired faults that a text still states, wherever its lines break.
fn repaired_faults(text: &str) -> Vec<&'static str> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    REPAIRED
        .into_iter()
        .filter(|fault| text.contains(fault))
        .collect()
}

/// Who reads that a command loses notifications or that a key is silent works around it,
/// or repairs it a second time. A merge that keeps both sides brings such a line back.
/// Only the old sentences are refused, so a gap can go, and a new one can come.
#[test]
fn the_page_states_no_fault_that_is_repaired() {
    assert_eq!(repaired_faults(&read(PAGE)), Vec::<&str>::new());

    let wrapped = "- `export` to standard output holds the whole\n  result in memory. More.\n";
    assert_eq!(repaired_faults(wrapped), [REPAIRED[2]]);
    for honest in [
        "- `Ctrl+C` during `restore-drill` can leave the scratch database behind when the\n  \
         server is lost.\n",
        "- The Pub/Sub screen keeps only the newest 500 notifications without saying that it\n  \
         dropped older ones.\n",
        "- Paging through an inheritance parent can miss a row that shares its key with\n  \
         another in one foreign child that gives no `ctid`.\n",
    ] {
        assert_eq!(repaired_faults(honest), Vec::<&str>::new(), "{honest}");
    }
}

/// An agent reads only one or two of these files, so each has to send an entry to the
/// same place, and none may still send it to the page.
#[test]
fn the_instructions_agree_on_where_an_entry_goes() {
    let line = |file: &str| read(file).split_whitespace().collect::<Vec<_>>().join(" ");
    for file in [
        "AGENTS.md",
        "CLAUDE.md",
        "CONTRIBUTING.md",
        ".github/pull_request_template.md",
        ".specify/memory/constitution.md",
        "docs/operations/agent-orchestration.md",
        "docs/operations/agent-playbook.md",
        "docs/product/feature-train.md",
        PAGE,
    ] {
        assert!(line(file).contains("`docs/status/entries/"), "{file}");
    }
    for file in ["AGENTS.md", "CLAUDE.md", PAGE] {
        let text = line(file);
        assert!(
            text.contains("`docs/status/entries/YYYY-MM-DD-short-title.md`"),
            "{file}: the name of an entry"
        );
        assert!(
            text.contains("200 lines or 16 KiB"),
            "{file}: the limit of the page"
        );
    }
    let constitution = line(".specify/memory/constitution.md");
    let (_, rules) = constitution.split_once("-->").expect("the report");
    assert!(rules.contains("in under 200 lines"));
    assert!(rules.contains("a dated file of its own in `docs/status/entries/`"));
}
