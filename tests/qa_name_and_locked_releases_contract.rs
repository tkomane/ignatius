//! QA contract: what the pages say about locked releases and about the other tool with
//! the command `ignatius` stays true, and the warning comes before the command it is about.

use std::path::Path;
use std::process::Command;

/// Published before GitHub's setting was switched on, so it does not cover them.
const NOT_LOCKED: [&str; 2] = ["0.1.0-rc.1", "0.1.0-rc.2"];
const OTHER_TOOL: &str = "https://github.com/noormdev/ignatius";

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .replace("\r\n", "\n")
}

/// The list item or paragraph that holds `words`, on one line.
fn passage(path: &str, words: &str) -> String {
    let text = read(path).replace("\n- ", "\n\n- ");
    let found: Vec<String> = text
        .split("\n\n")
        .map(|block| block.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|block| block.contains(words))
        .collect();
    assert_eq!(found.len(), 1, "{path}: {words}");
    found[0].clone()
}

/// A locked release takes no more files, so all of them must be in the draft.
/// Nothing in any workflow may count on changing a release afterwards.
#[test]
fn the_publish_workflow_fills_a_draft_and_makes_it_public_last() {
    let workflow = read(".github/workflows/release-publish.yml");
    let at = |words: &str| {
        assert_eq!(workflow.matches(words).count(), 1, "{words}");
        workflow.find(words).expect("counted")
    };
    let create = at("gh release create ");
    let draft = at(" --draft ");
    let files = at(" assets/*\n");
    let compared = at("--jq '.assets[] ");
    let public = at("-F draft=false");
    assert!(create < draft && draft < files, "the files go to a draft");
    assert!(files < compared && compared < public, "public comes last");
    assert!(!workflow[public..].contains("gh "), "nothing follows");

    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    for entry in std::fs::read_dir(folder).expect("workflows") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("workflow");
        for change in ["release upload", "release edit", "release delete"] {
            assert!(!text.contains(change), "{}: {change}", path.display());
        }
    }
}

/// The three places that say what the setting covers name the same two versions, and
/// both were published before it.
#[test]
fn the_pages_agree_on_the_versions_that_are_not_locked() {
    let catalogue: serde_json::Value =
        serde_json::from_str(&read("release-notes/catalog.json")).expect("JSON");
    let records = catalogue["records"].as_array().expect("records");
    for version in NOT_LOCKED {
        let record = records
            .iter()
            .find(|record| record["product_version"] == version)
            .unwrap_or_else(|| panic!("no record of {version}"));
        assert_eq!(record["status"], "published", "{version}");
    }

    for (path, words) in [
        ("SECURITY.md", "GitHub's immutable releases are on since"),
        (
            "docs/operations/release.md",
            "GitHub's immutable releases are switched on since",
        ),
    ] {
        let text = passage(path, words);
        assert!(text.contains("28 December 2026"), "{path}: {text}");
        assert_eq!(text.matches("`0.1.0").count(), 2, "{path}: {text}");
        for version in NOT_LOCKED {
            assert!(text.contains(&format!("`{version}`")), "{path}: {text}");
        }
    }
    let status = read("docs/status.md");
    assert!(!status.contains("switch on immutable releases"));
}

#[test]
fn the_install_guide_warns_before_the_command_that_replaces_the_other_tool() {
    let guide = read("docs/operations/release.md");
    let link = "ln -sfn \"$install_root/ignatius\" \"$HOME/.local/bin/ignatius\"";
    let (before, _) = guide.split_once(link).expect("the install block");
    let (_, section) = before
        .rsplit_once("\n### macOS and Linux\n")
        .expect("the section");
    for words in [OTHER_TOOL, "`type -a ignatius`", "replaces"] {
        assert!(section.contains(words), "{words}");
    }
    let page = read("docs/product/landscape.md");
    assert!(page.contains(OTHER_TOOL));
}

/// The README tells the two apart by what this one prints.
#[test]
fn the_readme_tells_the_two_tools_apart_by_what_this_one_prints() {
    let text = passage("README.md", "has the command `ignatius` and can install");
    for words in [
        "`cargo xtask install --dir PATH`",
        "`type -a ignatius`",
        "`ignatius version` of this one answers `Ignatius` and a version number",
    ] {
        assert!(text.contains(words), "{words}");
    }
    assert!(read("xtask/src/main.rs").contains("[\"--dir\", dir] =>"));

    let output = Command::new(env!("CARGO_BIN_EXE_ignatius"))
        .arg("version")
        .output()
        .expect("ignatius version");
    assert!(output.status.success());
    let printed = String::from_utf8(output.stdout).expect("UTF-8");
    assert_eq!(
        printed.trim_end(),
        concat!("Ignatius ", env!("CARGO_PKG_VERSION"))
    );
}
