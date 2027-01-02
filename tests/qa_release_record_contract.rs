//! QA contract: a release record may say "ready" or "published" only when it is true,
//! and the evidence behind a published version stays in the repository unchanged.
//!
//! The records here are the real published one with one thing wrong at a time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, OnceLock};

use ignatius::clipboard::base64_encode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[path = "support/own_repository.rs"]
mod own_repository;

const RC1: &str = "0.1.0-rc.1";
const RC1_EVIDENCE: &str = "release-evidence/runs/0.1.0-rc.1/51764200261-1";

/// Each version that was published, with the SHA-256 of the files that GitHub offers
/// for it, under the names they have in the repository. They were copied from GitHub,
/// not from the repository. The archives and licence texts are not kept here.
const PUBLISHED: [(&str, &str); 5] = [
    (
        RC1, // As GitHub reported them on 25 December 2026.
        "\
cb80dcfa2719e8393f4f701d71d6cadf0aeef8f467ddd7dec8016e569f899512  SHA256SUMS
47668231f5a51b866c7668168c3fad2c4a27717b831f92463fe8bf79c6609e60  aarch64-apple-darwin.cdx.json
f78bbc4e9f86a027fa835115dd54acb9d6b393937205219b86d1ab92072d8dc6  ignatius-0.1.0-rc.1-aarch64-apple-darwin.tar.gz.intoto.jsonl
5c557ec0f0a0e90abfa7ee6279c07f6e4d589cdddf8d25a4049127dc01324ae2  ignatius-0.1.0-rc.1-aarch64-apple-darwin.tar.gz.sigstore.json
3e89c1f55d248158626b5a4c19177d16235bc44388678ebdee9cca56e7ac44b6  ignatius-0.1.0-rc.1-x86_64-pc-windows-msvc.zip.intoto.jsonl
1baa08055c1c14d552ec553fa4b3fb4a4a5bd071a28932fffb65c85d97a47d7f  ignatius-0.1.0-rc.1-x86_64-pc-windows-msvc.zip.sigstore.json
fce02cfec38bf4e7ea09f428eabf31fc0d4b15263e0de7480b33fd1871ea52cc  ignatius-0.1.0-rc.1-x86_64-unknown-linux-gnu.tar.gz.intoto.jsonl
acddc8df2de077143f8923095a8e7d2310c8d39af4e6e7ddb84cc37acf315cc7  ignatius-0.1.0-rc.1-x86_64-unknown-linux-gnu.tar.gz.sigstore.json
bbe2efffe77dd44cbdee71e15af35dba2187ff3aafc8e57c89d05662b49a76e7  index.json
062f90fe2978d998df06dc03de7fd732ea575e302b1544a636729cb506f5a045  release-manifest.json
4b5e0c65725c30fa8370ab0cb0fee17af8350685e629bcd33f56de5730228152  release-record.json
39b5290db820da8f6dae9ccddce5253f5ef5a91203a0ec212913f38fb1648951  runtime/aarch64-apple-darwin.json
35fec9379b40044d54eac4b41c8dced63ccacaa0befe1f8984c0a309b1eaddb1  runtime/x86_64-pc-windows-msvc.json
f74b173f0e1574c2979d40d8fec4a7c9618459a9a8986feb236f3fd73ce48dc4  runtime/x86_64-unknown-linux-gnu.json
70ed2786338f0aad23f409104a43acd85ba75fda96ab9fdca93e8d0c0f8bd66c  trust-verification-summary.json
3ac3c247186f402a3bf5ff455219b97f5f231a4efada80b7ded1eb49ef133484  x86_64-pc-windows-msvc.cdx.json
429330d0343ff151e70b7f0d77393cf707eee5cca7cfcabc9574f8a67a62740f  x86_64-unknown-linux-gnu.cdx.json
",
    ),
    (
        "0.1.0-rc.2", // As GitHub reported them on 27 December 2026.
        "\
89051ac552dab264ca994ac16cb13e1cfaa64315b2ce2ae1fc8abfba57067375  SHA256SUMS
0c0f58b1cb22176fbb49550bee883dd5abb1f1bc51d6b8246ff675a330e1c212  aarch64-apple-darwin.cdx.json
2ae380daeb4f92d6fbbcffcee6ffdabf153dddc46ddf85ef13a0f9a88364da57  ignatius-0.1.0-rc.2-aarch64-apple-darwin.tar.gz.intoto.jsonl
944e8becefee0c30c7a704b9abd3df81dca3c5c243fd5f80492bd0303c493c3a  ignatius-0.1.0-rc.2-aarch64-apple-darwin.tar.gz.sigstore.json
6a998006b1827d7a6961f6d25136d29a6d98203c635efb8e661ada777899735c  ignatius-0.1.0-rc.2-x86_64-pc-windows-msvc.zip.intoto.jsonl
5e94c7415ea81efbb203fa70dcd3d14377a6479d866054ce07cd8e9596ac7aa9  ignatius-0.1.0-rc.2-x86_64-pc-windows-msvc.zip.sigstore.json
ee1b20ced0dfb9aac73d6dbeb55bff17ad8c9ed10f23853b5ae68a8a6a8232e3  ignatius-0.1.0-rc.2-x86_64-unknown-linux-gnu.tar.gz.intoto.jsonl
f8bf409c3c57c6a8b24d64169e80a2d12167bd8a89cea7e5dc89a11082604d4e  ignatius-0.1.0-rc.2-x86_64-unknown-linux-gnu.tar.gz.sigstore.json
ab76df17de91af66326ca05d94dd36922bed9eac0dde5c47f959faab725350fe  index.json
02988e785169f3ca59b941fc6dbd4626f553190be7a5b492e1e24f0f1ec6bc66  release-manifest.json
ecaa331af8ddc3425ff9925a9430b99c137795a3353989dbf6823f7c527bf8c2  release-record.json
717aeb859d5d98991ebe2705c28f44db74bb62391d6be228193faec5ea415525  runtime/aarch64-apple-darwin.json
b33bf560fea759207f7195b6bb1d10ab719d96c058a0e4475d977843567f0630  runtime/x86_64-pc-windows-msvc.json
87fca0bc681eb8d28540e3e0f3c3131f101b3087dc256b0ded7248529f40ba6e  runtime/x86_64-unknown-linux-gnu.json
4c2e5f88647a44c17cf2eb659437984259c2a3ce3703ad0be58f85fa3f542370  trust-verification-summary.json
44f5f1394e957f7b5c9f2425dfb6b1b105ba555df971cecbaa14a4dc77f7f051  x86_64-pc-windows-msvc.cdx.json
40162a3483de1abb9da903627eee540117b3cad4130f49943d043f68a4712237  x86_64-unknown-linux-gnu.cdx.json
",
    ),
    (
        "0.1.0-rc.3", // As GitHub reported them on 28 December 2026.
        "\
269e94f378b43c4209bc0023c6080a39a9d24304a0820a26b569e0c6efa24f14  SHA256SUMS
f2ce9d820cb1a9c182ceab418a5b9cf83a637ab03cb2a2dd588424eb609a0d56  aarch64-apple-darwin.cdx.json
788d798b3300dff768c4cf9abaf161b4cc058cff37fa326013e9f163ca33495b  ignatius-0.1.0-rc.3-aarch64-apple-darwin.tar.gz.intoto.jsonl
4a53460ff60cf960b5344d4c82a5b46279797e8930d692536dcf54e29b5f0674  ignatius-0.1.0-rc.3-aarch64-apple-darwin.tar.gz.sigstore.json
ade167de14c58d8f79b3d31cc218cd6b7dc814b9ffdcf99573767452e84078c3  ignatius-0.1.0-rc.3-x86_64-pc-windows-msvc.zip.intoto.jsonl
188ad2ea8ac6f161adb9cf4175a730ebbef11bc97206067e8227d355272322ba  ignatius-0.1.0-rc.3-x86_64-pc-windows-msvc.zip.sigstore.json
aeb1445a84a8961502fcb01c9b4e0873947f7c8a873ff0fa3c829e2710e76c05  ignatius-0.1.0-rc.3-x86_64-unknown-linux-gnu.tar.gz.intoto.jsonl
e1c37d824932495d6f69bde84ae058cc8ffabf57968ae9eb02d28f0f9f6340cf  ignatius-0.1.0-rc.3-x86_64-unknown-linux-gnu.tar.gz.sigstore.json
83279cd5def109a3e91516f13a4f0c3125d233b9317e8ab8a7ca4ccc036376f7  index.json
2f0b39e385ac73af91aa9f0dea8df8d8ad857cd69a1be286f5f25e3071aa4637  release-manifest.json
6cb191a7d97d3d467157d59a6143d4992927b6356a7b96b8ca7d9b5fecb0f18f  release-record.json
09195df2851844b2f6e1468ace23dd06dff4d8a9841f06218ab73951b441000f  runtime/aarch64-apple-darwin.json
b3e44690502ac1ebf5e5b0427dcbd8f733992b8001651f8deae6e26612e08339  runtime/x86_64-pc-windows-msvc.json
a0ed0bd9b6d5b71e1126b9476868feee3b69a5d88e9ce8db89df8e07eb1de9c5  runtime/x86_64-unknown-linux-gnu.json
55c3c463e9fb9d4aca377e0d56097de493f7e29b92babbf829cca405474651ae  trust-verification-summary.json
c0d333271691901f32e66c54a8e4a575bd10bdd96119adad81d95a5a87070d9c  x86_64-pc-windows-msvc.cdx.json
e2c7b4730bfb05865d6184e951eac55b9d61466be3ed24eb76a1aef7308db4b2  x86_64-unknown-linux-gnu.cdx.json
",
    ),
    (
        "0.1.0-rc.5", // As GitHub reported them on 30 December 2026.
        "\
470ef07d57510e9dbc55ed245c530164efa583841cd224791b68eb5dd8cff6e6  SHA256SUMS
75e05839c814a0866e6fda637f65561f545723bf784f4672cda16482df1a60b2  aarch64-apple-darwin.cdx.json
56b8baba30db73f6a80c02c0f5bc34cc1afe68b0589d5e88f0ede4f8a33bdeea  ignatius-0.1.0-rc.5-aarch64-apple-darwin.tar.gz.intoto.jsonl
50974b5a8e5de575b8cc2a0a27d5922c4050f715e0e452f2c84950ab976e166f  ignatius-0.1.0-rc.5-aarch64-apple-darwin.tar.gz.sigstore.json
2d417ed81054d9f1911133b97ad02edacbbcc9328d904f1b264af3a958f488e5  ignatius-0.1.0-rc.5-x86_64-pc-windows-msvc.zip.intoto.jsonl
56acfa6e0212062f54c834f965da9998a4e80b6a7a86663bf6b81320b5ea64c1  ignatius-0.1.0-rc.5-x86_64-pc-windows-msvc.zip.sigstore.json
f0292ce30ede2f410b6a8cf4a03b1a9e29df9556f2f0e8189b9e7ff06e8a2950  ignatius-0.1.0-rc.5-x86_64-unknown-linux-gnu.tar.gz.intoto.jsonl
8e28667cbdbe2d024c92180c88080c1f4483e247229dc958cb7c85c8a2567286  ignatius-0.1.0-rc.5-x86_64-unknown-linux-gnu.tar.gz.sigstore.json
cb8dd967b2b6cd8c617fe65a99d37e42af5b556a78d0e3fa5de71ffc9789e996  index.json
e8bafeb4a027dbb26347cb92fdc869a3ebba02b0976956c7bcc647a645b26f81  release-manifest.json
45d6fbc2850b2c1a61ef8f65de41e9ac63fc88042f8b84ca0a504433e878af66  release-record.json
839243e940d0ee38260a0acc4929325c7d67fa87bba8b8e6489f1cb80cb4ff11  runtime/aarch64-apple-darwin.json
3377402fbe03fe372d65469c72af79ae5946beabb60a4557f728367ea24dc91f  runtime/x86_64-pc-windows-msvc.json
6391263df4db9928b7c3335383bb0b33c591fe2a39928c0be77e0d909d5f3af4  runtime/x86_64-unknown-linux-gnu.json
8848381cd82ccaa894ed73c94a2e069672d90df36641e99188a41f25a1ac70d5  trust-verification-summary.json
5d06fffbbd119e7963ce82651913bb2d6386cebf661dc6fc0900cc3f3a4704b5  x86_64-pc-windows-msvc.cdx.json
9f2f3354c23e12a35c2c8136762639432e635cac56f631d6dc19d96b05ffa00b  x86_64-unknown-linux-gnu.cdx.json
",
    ),
    (
        "0.1.0-rc.6", // As GitHub reported them on 2 January 2027.
        "\
ee718b81ae76bb3db805930e7cb1ba4b70f1f0c6ca449c3ebc3f6d414b9b8c67  SHA256SUMS
893a547f703a68316a3b55ef1ab077d3901000ae1794f9118a9a764d2b3f89fe  aarch64-apple-darwin.cdx.json
6e61f685e0d7d6dfbe7ced67678275d88f3e3c3f824cdfa4656f340a28331d38  ignatius-0.1.0-rc.6-aarch64-apple-darwin.tar.gz.intoto.jsonl
c0b8b184359e47b444227fcc8b05844c9e5c4d350708e1a6473923a57e293280  ignatius-0.1.0-rc.6-aarch64-apple-darwin.tar.gz.sigstore.json
724b2266733baf197fd2d487063b8646adb9ee552763960841ff4172a0d4dba7  ignatius-0.1.0-rc.6-x86_64-pc-windows-msvc.zip.intoto.jsonl
c4cf882f756d7544c542e7f6cb4022cdd1267904b52c23d258ebf6d345077569  ignatius-0.1.0-rc.6-x86_64-pc-windows-msvc.zip.sigstore.json
2c976121fa7418fe5c4c49e1ef84b845057be57767b9b7f8860cd5e156ef53d4  ignatius-0.1.0-rc.6-x86_64-unknown-linux-gnu.tar.gz.intoto.jsonl
5d46c3219d4ccba3d0adc827e3ba946a3784f81f3aa173b1d97a1a91db814fe6  ignatius-0.1.0-rc.6-x86_64-unknown-linux-gnu.tar.gz.sigstore.json
8e28fd0e7113c399117d1dc442015b6c4bce05b7fe893b6c6e6ed367fff16d05  index.json
38e634dd8bfaa32132d615d0d83a0416cbcd25497d83134a63de200240304bfc  release-manifest.json
49decf8cee8013b558646ef391d91f562da4f9b44cc06293149aae5ce8e2e674  release-record.json
f4980319d16d18322cef7cdd16437a621f8285f391224f975fce37e2e90f9005  runtime/aarch64-apple-darwin.json
36634c9fd69ea34dac8df1897a23eec032a278baeb4ebfa6f914c10551f71e7c  runtime/x86_64-pc-windows-msvc.json
81d90997a589b6ea5917b8b96314ce9337dd344405c006ca7f5221a84e1b0b21  runtime/x86_64-unknown-linux-gnu.json
536d032b1c11e35fa1695ef340537c3beb2658c39b8cb5c1b80f1e35c3ac336a  trust-verification-summary.json
f143ec607181b285c42c06bc90b5bf73718cea09d865692172cc889866404891  x86_64-pc-windows-msvc.cdx.json
f74ba3798159252445c174a3ce94cab4ef9b513d170bf917b6be6dd06b442fdf  x86_64-unknown-linux-gnu.cdx.json
",
    ),
];

fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn parse(path: &Path) -> Value {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_else(|| panic!("no {key}"))
}

fn files_below(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(directory) = open.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        for entry in entries {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                open.push(path);
            } else {
                let name = path.strip_prefix(root).expect("below the root");
                found.insert(name.to_str().expect("UTF-8").replace('\\', "/"));
            }
        }
    }
    found
}

fn digests_below(root: &Path) -> BTreeMap<String, String> {
    files_below(root)
        .into_iter()
        .map(|name| {
            let digest = Sha256::digest(std::fs::read(root.join(&name)).expect("evidence"));
            let digest = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            (name, digest)
        })
        .collect()
}

/// Names and sums from lines as `sha256sum` writes them.
fn sums(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .map(|line| line.split_once("  ").expect("sum and name"))
        .map(|(sum, name)| (name.to_owned(), sum.to_owned()))
        .collect()
}

/// The folder of the evidence of each version in the catalogue that was published.
/// One that is withdrawn later stays in this list.
fn published_evidence(catalogue: &Value) -> BTreeMap<String, String> {
    let records = catalogue["records"].as_array().expect("records");
    records
        .iter()
        .filter(|record| record.get("publication_evidence").is_some())
        .map(|record| {
            let index = text(&record["evidence_reference"], "path");
            let folder = index.strip_suffix("/index.json").expect("an index");
            (
                text(record, "product_version").to_owned(),
                folder.to_owned(),
            )
        })
        .collect()
}

/// `cargo xtask` hands its own program to the tests. Without it, cargo builds one,
/// one test at a time.
fn release_task(args: &[&str]) -> Output {
    static ONE_AT_A_TIME: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = ONE_AT_A_TIME
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut command = match std::env::var_os("IGNATIUS_XTASK_BIN") {
        Some(program) => Command::new(program),
        None => {
            let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()));
            cargo.args(["--locked", "xtask"]);
            cargo
        }
    };
    command
        .arg("release")
        .args(args)
        .current_dir(repository())
        .output()
        .expect("run the release task")
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The repository's catalogue beside a copy of its evidence, to be spoiled.
struct Copy {
    folder: tempfile::TempDir,
    catalogue: Value,
}

impl Copy {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("temporary folder");
        for name in files_below(&repository().join("release-evidence/runs")) {
            let target = folder.path().join("release-evidence/runs").join(&name);
            std::fs::create_dir_all(target.parent().expect("parent")).expect("folder");
            let source = repository().join("release-evidence/runs").join(&name);
            std::fs::copy(source, target).expect("copy");
        }
        let catalogue = parse(&repository().join("release-notes/catalog.json"));
        Self { folder, catalogue }
    }

    fn write(&self, name: &str, catalogue: &Value) -> PathBuf {
        let path = self.folder.path().join(name);
        std::fs::write(&path, serde_json::to_vec_pretty(catalogue).expect("JSON")).expect("write");
        path
    }

    /// The published record with one change, before or after the other records.
    fn validate(&self, last: bool, change: &dyn Fn(&mut Value)) -> Output {
        let mut catalogue = self.catalogue.clone();
        let records = catalogue["records"].as_array_mut().expect("records");
        let place = records
            .iter()
            .position(|record| record["product_version"] == RC1)
            .expect("the published version is in the catalogue");
        let mut record = records.remove(place);
        change(&mut record);
        let place = if last { records.len() } else { 0 };
        assert!(
            !records.is_empty(),
            "there is another record to stand beside"
        );
        records.insert(place, record);
        let path = self.write("catalog.json", &catalogue);
        release_task(&["validate", path.to_str().expect("UTF-8")])
    }

    fn accepts(&self, label: &str, change: &dyn Fn(&mut Value)) {
        for last in [false, true] {
            let output = self.validate(last, change);
            let text = said(&output);
            assert!(output.status.success(), "{label}, last {last}: {text}");
            assert!(text.contains("Release record: valid ("), "{label}: {text}");
        }
    }

    /// Refused in both places, and for the reason given.
    fn refuses(&self, reason: &str, label: &str, change: &dyn Fn(&mut Value)) {
        for last in [false, true] {
            let output = self.validate(last, change);
            let text = said(&output);
            assert_eq!(
                output.status.code(),
                Some(1),
                "{label}, last {last}: {text}"
            );
            assert!(text.contains(reason), "{label}, last {last}: {text}");
            assert!(!text.contains(" 0 issue"), "{label}: {text}");
        }
    }
}

fn remove(value: &mut Value, key: &str) {
    let removed = value.as_object_mut().expect("object").remove(key);
    assert!(removed.is_some(), "the published record has {key}");
}

fn history(states: &[&str]) -> Value {
    states
        .windows(2)
        .map(|pair| json!({"from": pair[0], "to": pair[1]}))
        .collect()
}

#[test]
fn a_true_record_is_valid_wherever_it_stands() {
    let copy = Copy::new();
    copy.accepts("published", &|_| {});
    copy.accepts("ready", &|record| {
        record["status"] = json!("ready");
        record["state_history"] = history(&["draft", "candidate", "ready"]);
        remove(record, "publication_evidence");
    });
    // SECURITY.md answers a bad release with this state.
    copy.accepts("withdrawn", &|record| {
        record["status"] = json!("withdrawn");
        record["state_history"] =
            history(&["draft", "candidate", "ready", "published", "withdrawn"]);
        record["blockers"] = json!(["Withdrawn: a reason"]);
    });
}

type Change = Box<dyn Fn(&mut Value)>;

fn set(path: &'static str, value: Value) -> Change {
    Box::new(move |record| {
        *record.pointer_mut(path).expect("the record has this field") = value.clone();
    })
}

fn without(path: &'static str, key: &'static str) -> Change {
    Box::new(move |record| remove(record.pointer_mut(path).expect("path"), key))
}

#[test]
fn a_record_that_says_published_and_is_not_is_refused() {
    let copy = Copy::new();
    let zeros = "0".repeat(64);
    let rc2_index = format!(
        "{}/index.json",
        published_evidence(&copy.catalogue)["0.1.0-rc.2"]
    );
    let cases: Vec<(&str, &str, Change)> = vec![
        (
            "without verified signature evidence",
            "no signature",
            set("/artefacts/1/signature_status", json!("not-configured")),
        ),
        (
            "without verified provenance evidence",
            "no provenance",
            set("/artefacts/2/provenance_status", json!("missing")),
        ),
        (
            "checksum does not match the release artefact",
            "another checksum",
            set("/artefacts/0/checksum", json!(zeros)),
        ),
        (
            "size_bytes does not match the release artefact",
            "another size",
            set("/artefacts/0/size_bytes", json!(1)),
        ),
        (
            "requires complete evidence",
            "incomplete evidence",
            set("/evidence_reference/status", json!("incomplete")),
        ),
        (
            "evidence_reference.path does not exist",
            "evidence that is not there",
            set(
                "/evidence_reference/path",
                json!("release-evidence/runs/0.1.0-rc.1/1-1/index.json"),
            ),
        ),
        (
            // Real and complete, and of the version that replaced this one.
            "bundle.product_version does not match",
            "the evidence of another published version",
            set("/evidence_reference/path", json!(rc2_index)),
        ),
        (
            "requires owner authorization",
            "no authorization",
            without("", "authorization_reference"),
        ),
        (
            "authorization_reference is not a controlled reference",
            "an authorization in free words",
            set("/authorization_reference", json!("the owner said yes")),
        ),
        (
            "requires verified publication evidence",
            "no publication evidence",
            without("", "publication_evidence"),
        ),
        (
            "requires verified publication evidence",
            "a publication that was only seen",
            set("/publication_evidence/status", json!("observed")),
        ),
        (
            "publication_evidence.product_version does not match",
            "the publication of another version",
            set("/publication_evidence/product_version", json!("0.1.0-rc.2")),
        ),
        (
            "publication_evidence.source_revision does not match",
            "the publication of another source",
            set(
                "/publication_evidence/source_revision",
                json!("a".repeat(40)),
            ),
        ),
        (
            "requires a clean source state",
            "a modified source",
            set("/source_state", json!("modified")),
        ),
        (
            "source_revision does not match",
            "another source",
            set("/source_revision", json!("a".repeat(40))),
        ),
        (
            "build_identity does not match",
            "another build",
            set("/build_identity", json!("ci/1-1")),
        ),
        (
            "blockers[0]: still open",
            "an open blocker",
            Box::new(|record| record["blockers"] = json!(["still open"])),
        ),
        (
            "missing supported target: x86_64-pc-windows-msvc",
            "a target left out everywhere",
            Box::new(|record| {
                for list in ["artefacts", "target_rows"] {
                    let rows = record[list].as_array_mut().expect("list");
                    rows.retain(|row| row["target"] != "x86_64-pc-windows-msvc");
                }
            }),
        ),
        (
            "does not cover the release artefact set exactly",
            "a target called out of scope",
            Box::new(|record| {
                record["artefacts"].as_array_mut().expect("list").remove(0);
                let row = &mut record["target_rows"][0];
                remove(row, "artefact_name");
                row["coverage"] = json!("out-of-scope");
                row["blocked_reason"] = json!("not built");
            }),
        ),
        (
            "is not an allowed transition",
            "published without having been ready",
            Box::new(|record| {
                record["state_history"] = history(&["draft", "candidate", "published"]);
            }),
        ),
    ];
    for (reason, label, change) in &cases {
        copy.refuses(reason, label, change);
    }
}

#[test]
fn only_a_known_state_with_its_own_history_is_valid() {
    let copy = Copy::new();
    for status in ["draft", "candidate", "blocked", "ready", "withdrawn"] {
        let change = set("/status", json!(status));
        copy.refuses("state_history does not end at status", status, &change);
    }
    // Nothing leads to a draft, so a catalogue never holds one.
    copy.refuses("not an allowed transition", "a draft", &|record| {
        record["status"] = json!("draft");
        record["state_history"] = history(&["draft", "draft"]);
    });
    copy.refuses("status is not recognised", "shipped", &|record| {
        record["status"] = json!("shipped");
        record["state_history"] = history(&["draft", "candidate", "shipped"]);
    });
    copy.refuses("status is required", "no status", &|record| {
        remove(record, "status");
    });
    copy.refuses("status must be text", "a list", &|record| {
        record["status"] = json!(["published"]);
    });
}

#[test]
fn evidence_that_was_changed_no_longer_carries_the_record() {
    let copy = Copy::new();
    let path = copy.folder.path().join(RC1_EVIDENCE).join("index.json");
    let original = parse(&path);
    let zeros = "0".repeat(64);
    for (pointer, value, reason) in [
        (
            "/inventory_status",
            json!("missing"),
            "inventory_status is not verified",
        ),
        (
            "/source_revision",
            json!("a".repeat(40)),
            "bundle.source_revision does not match",
        ),
        (
            "/artefacts/2/checksum",
            json!(zeros),
            "checksum does not match",
        ),
    ] {
        let mut index = original.clone();
        *index.pointer_mut(pointer).expect("field") = value;
        std::fs::write(&path, index.to_string()).expect("write");
        copy.refuses(reason, pointer, &|_| {});
    }
    std::fs::remove_file(&path).expect("remove");
    copy.refuses("path does not exist", "no index", &|_| {});
}

/// The manifest tasks read such a record too, and once named each fault twice.
#[test]
fn a_false_record_reaches_no_manifest_and_each_fault_is_named_once() {
    let copy = Copy::new();
    let mut catalogue = parse(&repository().join(RC1_EVIDENCE).join("release-record.json"));
    remove(&mut catalogue["records"][0], "authorization_reference");
    let record = copy.write("record.json", &catalogue);
    let evidence = repository().join(RC1_EVIDENCE);
    let argument = |path: &Path| path.to_str().expect("UTF-8").to_owned();
    let output = release_task(&[
        "manifest",
        "verify",
        "--record",
        &argument(&record),
        "--artefact-dir",
        &argument(copy.folder.path()),
        "--manifest",
        &argument(&evidence.join("release-manifest.json")),
        "--checksums",
        &argument(&evidence.join("SHA256SUMS")),
    ]);
    let text = said(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    let faults = text.matches("requires owner authorization").count();
    assert_eq!(faults, 1, "{text}");
}

/// Every version that the catalogue calls published, now and later.
#[test]
fn every_published_record_keeps_evidence_that_agrees_with_it() {
    let output = release_task(&["validate", "release-notes/catalog.json"]);
    assert!(output.status.success(), "{}", said(&output));

    let catalogue = parse(&repository().join("release-notes/catalog.json"));
    let published: Vec<&Value> = catalogue["records"]
        .as_array()
        .expect("records")
        .iter()
        .filter(|record| record["status"] == "published")
        .collect();
    let versions: Vec<&str> = published
        .iter()
        .map(|record| text(record, "product_version"))
        .collect();
    assert!(versions.contains(&RC1), "{versions:?}");

    for record in published {
        let version = text(record, "product_version");
        let run = text(record, "build_identity")
            .strip_prefix("ci/")
            .expect("a release is built in CI");
        let place = format!("release-evidence/runs/{version}/{run}");
        let index = format!("{place}/index.json");
        assert_eq!(text(&record["evidence_reference"], "path"), index);
        let folder = repository().join(&place);

        // The record as it was published says ready. Only the publication is newer.
        let retained_path = format!("{place}/release-record.json");
        let output = release_task(&["check", &retained_path]);
        assert!(output.status.success(), "{version}: {}", said(&output));
        let mut expected = record.clone();
        remove(&mut expected, "publication_evidence");
        expected["status"] = json!("ready");
        expected["state_history"] = history(&["draft", "candidate", "ready"]);
        let retained = parse(&repository().join(&retained_path));
        assert_eq!(retained["records"], json!([expected]), "{version}");

        // The approval is one that the owner's decision record holds.
        let decision =
            repository().join("docs/architecture/decisions/0008-packaging-and-release.md");
        let decision = std::fs::read_to_string(decision).expect("ADR-0008");
        let approval = text(record, "authorization_reference");
        assert!(decision.contains(&format!("`{approval}`")), "{approval}");
        let page = format!("publication:github.com/tkomane/ignatius/releases/tag/v{version}");
        assert_eq!(text(&record["publication_evidence"], "reference"), page);

        // The index could be wrong together with the record. These were made before it.
        let artefacts = record["artefacts"].as_array().expect("artefacts");
        let listed = std::fs::read_to_string(folder.join("SHA256SUMS")).expect("SHA256SUMS");
        let recorded: BTreeMap<String, String> = artefacts
            .iter()
            .map(|item| {
                (
                    text(item, "name").to_owned(),
                    text(item, "checksum").to_owned(),
                )
            })
            .collect();
        assert_eq!(recorded, sums(&listed), "{version}");
        let output = release_task(&[
            "trust",
            "verify",
            &format!("--manifest-dir={place}"),
            &format!("--bundle-dir={place}"),
        ]);
        assert!(output.status.success(), "{version}: {}", said(&output));

        let mut files: BTreeSet<String> = [
            "SHA256SUMS",
            "index.json",
            "release-manifest.json",
            "release-record.json",
            "trust-verification-summary.json",
        ]
        .map(str::to_owned)
        .into();
        for item in artefacts {
            let (name, target) = (text(item, "name"), text(item, "target"));
            files.insert(format!("{name}.sigstore.json"));
            files.insert(format!("{name}.intoto.jsonl"));
            files.insert(format!("{target}.cdx.json"));
            files.insert(format!("runtime/{target}.json"));
            let runtime = parse(&folder.join(format!("runtime/{target}.json")));
            assert_eq!(runtime["status"], "pass", "{name}");
            assert_eq!(runtime["archive_name"], name);
            assert_eq!(runtime["build_identity"], record["build_identity"]);
            assert_eq!(runtime["source_revision"], record["source_revision"]);
        }
        assert_eq!(files_below(&folder), files, "{version}");
        let summary = parse(&folder.join("trust-verification-summary.json"));
        assert_eq!(text(&summary, "release_tag"), format!("v{version}"));
        assert_eq!(summary["signing_sha"], record["source_revision"]);
    }
}

/// Publishing a version means adding its digests here, in the pull request that
/// records it. Without them this fails.
#[test]
fn the_evidence_of_every_published_version_is_what_was_published() {
    let evidence = published_evidence(&parse(&repository().join("release-notes/catalog.json")));
    let recorded: Vec<&str> = evidence.keys().map(String::as_str).collect();
    let mut known = PUBLISHED.map(|(version, _)| version);
    known.sort_unstable();
    assert_eq!(
        recorded, known,
        "published versions, and those with digests"
    );
    for (version, published) in PUBLISHED {
        let found = digests_below(&repository().join(&evidence[version]));
        assert_eq!(found, sums(published), "{version}");
    }
}

/// A page with single spaces, so that a line can end anywhere.
fn page(path: &str) -> String {
    let text = std::fs::read_to_string(repository().join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"));
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `2026-12-28T19:36:37Z` as the pages say it, in South Africa.
fn published_words(observed_at: &str) -> String {
    let zone = chrono::FixedOffset::east_opt(2 * 3600).expect("a zone");
    let time = chrono::DateTime::parse_from_rfc3339(observed_at).expect("a time");
    let time = time.with_timezone(&zone);
    time.format("on %-d %B %Y** at %H:%M SAST").to_string()
}

/// What the release guide says of a published version and its record does not.
fn differences(guide: &str, record: &Value, evidence: &str) -> Vec<String> {
    let version = text(record, "product_version");
    let tag = format!("the tag `v{version}` on");
    let parts: Vec<&str> = guide.split("**Published ").collect();
    let part = parts.iter().find(|part| part.contains(&tag));
    let Some(part) = part.and_then(|part| part.split(" ### ").next()) else {
        return vec![format!("no passage of {version}")];
    };
    let runs = "https://github.com/tkomane/ignatius/actions/runs";
    let summary = parse(
        &repository()
            .join(evidence)
            .join("trust-verification-summary.json"),
    );
    let mut expected = vec![
        format!("{tag} `{}`", text(record, "source_revision")),
        format!("`{}`", text(record, "build_identity")),
        format!("[build]({runs}/{})", text(&summary, "candidate_run")),
        format!("[signing]({runs}/{})", text(&summary, "signing_run_id")),
        format!("ignatius/releases/tag/v{version})"),
        format!("(../../{evidence}/release-record.json)"),
    ];
    if version != RC1 {
        // The passage of the first one says "the same day".
        let observed = text(&record["publication_evidence"], "observed_at");
        expected.push(published_words(observed));
    }
    let artefacts = record["artefacts"].as_array().expect("artefacts");
    let rows = artefacts.iter().map(|item| {
        let (target, checksum) = (text(item, "target"), text(item, "checksum"));
        format!("| `{target}` | `{checksum}` |")
    });
    expected.extend(rows);
    let part = part.replace("[Build]", "[build]");
    expected.retain(|words| !part.contains(words.as_str()));
    expected
}

/// A person copies the runs, the time and the checksums into the pages by hand.
#[test]
fn the_pages_say_of_every_published_version_what_its_record_says() {
    let catalogue = parse(&repository().join("release-notes/catalog.json"));
    let evidence = published_evidence(&catalogue);
    let records = catalogue["records"].as_array().expect("records");
    let find = |version: &str| {
        let mut all = records.iter();
        all.find(|record| record["product_version"] == version)
            .expect("a record")
    };
    let guide = page("docs/operations/release.md");
    for (version, _) in PUBLISHED {
        let found = differences(&guide, find(version), &evidence[version]);
        assert_eq!(found, Vec::<String>::new(), "{version}");
    }

    // The pages that name one version name the newest.
    let (newest, _) = PUBLISHED[PUBLISHED.len() - 1];
    let record = find(newest);
    assert!(guide.contains(&format!(" the newest `{newest}` since ")));
    let build = text(record, "build_identity");
    let compatibility = page("docs/support/compatibility.md");
    let words = format!("The published archives of `{newest}` are build `{build}`.");
    assert!(compatibility.contains(&words), "{words}");
    assert!(compatibility.contains(&format!("{}/release-record.json", evidence[newest])));
    let status = page("docs/status.md");
    let words = format!("- `{newest}` has been a public test version since ");
    assert!(status.contains(&words), "{words}");
    let pipeline = page("docs/operations/pipeline.md");
    assert!(pipeline.contains(&format!(" version={newest} ")));
    assert!(pipeline.contains(&format!(" $version = '{newest}' ")));
    let signer = format!("release-sign.yml@refs/tags/v{newest} ");
    assert_eq!(pipeline.matches(&signer).count(), 2, "{signer}");
    assert!(status.contains(&format!(" `v{newest}` was built, signed, checked again ")));
    let threats = page("docs/security/threat-model.md");
    let went = threats
        .split("went through all three")
        .next()
        .expect("text");
    let went = went.rsplit("test versions ").next().expect("text");
    for (version, _) in PUBLISHED {
        assert!(went.contains(&format!("`{version}`")), "{version}: {went}");
    }

    // Every one of these facts is compared: a wrong one is noticed.
    for (pointer, wrong) in [
        ("/source_revision", json!("a".repeat(40))),
        ("/build_identity", json!("ci/1-1")),
        ("/artefacts/0/checksum", json!("0".repeat(64))),
        ("/artefacts/2/checksum", json!("0".repeat(64))),
        (
            "/publication_evidence/observed_at",
            json!("2026-12-28T19:37:36Z"),
        ),
    ] {
        let mut record = record.clone();
        *record.pointer_mut(pointer).expect("field") = wrong;
        let found = differences(&guide, &record, &evidence[newest]);
        assert_eq!(found.len(), 1, "{pointer}: {found:?}");
    }
}

/// The pages from outside the release work once said that nothing was public, days after
/// a test version was. The report in one file holds copies of the pictures.
#[test]
fn the_research_pages_do_not_deny_a_published_version() {
    let pages = [
        "docs/assets/visuals/04_postgresql_support_window.html",
        "docs/research/postgresql-terminal-landscape-2027.md",
        "docs/research/visual-architecture.html",
        "docs/research/visual-architecture.md",
        "scripts/render-demolab-visuals.py",
        "site/README.md",
        "site/index.html",
    ];
    for path in pages {
        let text = page(path).to_lowercase();
        for denial in [
            "no public release yet",
            "no packaged release yet",
            "no packaged binary yet",
            "not yet packaged",
            "current repo build",
            "/users/",
        ] {
            assert!(!text.contains(denial), "{path}: {denial}");
        }
    }

    let report = page("docs/research/visual-architecture.html");
    let pictures = files_below(&repository().join("docs/assets/visuals"));
    let pictures: Vec<&String> = pictures
        .iter()
        .filter(|name| name.ends_with(".png"))
        .collect();
    assert_eq!(pictures.len(), 4, "{pictures:?}");
    for name in pictures {
        let path = repository().join("docs/assets/visuals").join(name);
        let picture = base64_encode(&std::fs::read(path).expect("a picture"));
        let held = report.contains(&format!("data:image/png;base64,{picture}\""));
        assert!(held, "the report holds another {name}");
    }
}

/// The comparison of the evidence must see every single file, whatever is wrong with it.
#[test]
fn one_changed_missing_or_added_file_is_noticed_in_every_version() {
    let copy = Copy::new();
    let evidence = published_evidence(&copy.catalogue);
    for (version, published) in PUBLISHED {
        let published = sums(published);
        let folder = copy.folder.path().join(&evidence[version]);
        assert_eq!(digests_below(&folder), published, "{version}");
        for name in published.keys() {
            let path = folder.join(name);
            let original = std::fs::read(&path).expect("evidence");
            let mut changed = original.clone();
            *changed.last_mut().expect("not empty") ^= 1;
            std::fs::write(&path, changed).expect("write");
            assert_ne!(digests_below(&folder), published, "{version}, {name}");
            std::fs::remove_file(&path).expect("remove");
            assert_ne!(digests_below(&folder), published, "{version}, {name}");
            std::fs::write(&path, original).expect("write");
        }
        let added = folder.join("runtime/more.json");
        std::fs::write(&added, "{}").expect("write");
        assert_ne!(digests_below(&folder), published, "{version}, one more");
        std::fs::remove_file(added).expect("remove");
        assert_eq!(digests_below(&folder), published, "{version}, as it was");
    }
}

/// The tests above read the working tree. Git can store other bytes than it shows:
/// one published file was made on Windows, and a commit once dropped its CRLF.
#[test]
fn git_never_converts_retained_evidence() {
    if !repository().join(".git").exists() {
        return; // A source archive has nothing to ask.
    }
    let output = own_repository::command("git")
        .args(["ls-files", "--eol", "--", "release-evidence/runs"])
        .current_dir(repository())
        .output()
        .expect("git");
    assert!(output.status.success(), "{}", said(&output));
    let listing = said(&output);
    let mut tracked = BTreeSet::new();
    for line in listing.lines() {
        let (facts, name) = line.split_once('\t').expect("facts and a name");
        let facts: Vec<&str> = facts.split_whitespace().collect();
        let stored = facts[0].strip_prefix("i/").expect("stored");
        let shown = facts[1].strip_prefix("w/").expect("shown");
        assert_eq!(stored, shown, "{name}");
        assert!(facts.contains(&"attr/-text"), "{line}");
        tracked.insert(name.to_owned());
    }
    // A file that .gitignore hides is in this working tree and in no other.
    let evidence = published_evidence(&parse(&repository().join("release-notes/catalog.json")));
    for (version, published) in PUBLISHED {
        for name in sums(published).keys() {
            let path = format!("{}/{name}", evidence[version]);
            assert!(tracked.contains(&path), "not in git: {path}");
        }
    }
}

/// `release.yml` asks `validate` first. What that lets through now and did not
/// before must still stop at the next step, since a build makes only candidates.
#[test]
fn a_finished_record_is_no_input_for_a_new_build() {
    let copy = Copy::new();
    let ready = parse(&repository().join(RC1_EVIDENCE).join("release-record.json"));
    let mut withdrawn = ready.clone();
    withdrawn["records"][0]["status"] = json!("withdrawn");
    withdrawn["records"][0]["state_history"] = history(&["draft", "candidate", "withdrawn"]);
    let output_path = copy.folder.path().join("aggregate.json");
    for (state, catalogue) in [("ready", ready), ("withdrawn", withdrawn)] {
        let path = copy.write("record.json", &catalogue);
        let path = path.to_str().expect("UTF-8");
        let valid = release_task(&["validate", path]);
        assert!(valid.status.success(), "{state}: {}", said(&valid));
        let output = release_task(&[
            "aggregate",
            "--output",
            output_path.to_str().expect("UTF-8"),
            "--evidence-path",
            "release-evidence/runs/0.1.0-rc.1/1-1/index.json",
            "--input",
            path,
            "--input",
            path,
            "--input",
            path,
        ]);
        let text = said(&output);
        assert_eq!(output.status.code(), Some(1), "{state}: {text}");
        let reason = "must have candidate or blocked status";
        assert!(text.contains(reason), "{state}: {text}");
        assert!(!output_path.exists(), "{state}");
    }
}
