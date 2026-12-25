use super::{is_tagged_for, json_u64, source_identity};
use serde_json::Value;

fn number(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON number")
}

#[test]
fn json_u64_accepts_exact_integer_decimal_and_exponent_spellings() {
    assert_eq!(json_u64(&number("23.0")), Some(23));
    assert_eq!(json_u64(&number("23e0")), Some(23));
    assert_eq!(json_u64(&number("18446744073709551615.0")), Some(u64::MAX));
}

#[test]
fn json_u64_rejects_fractional_negative_and_overflow_values() {
    assert_eq!(json_u64(&number("23.1")), None);
    assert_eq!(json_u64(&number("-1.0")), None);
    assert_eq!(json_u64(&number("18446744073709551616")), None);
}

fn lock_fixture() -> &'static str {
    "version = 4\n\
     \n\
     [[package]]\n\
     name = \"zebra\"\n\
     version = \"2.0.0\"\n\
     source = \"registry+https://github.com/rust-lang/crates.io-index\"\n\
     checksum = \"abc\"\n\
     \n\
     [[package]]\n\
     name = \"apple\"\n\
     version = \"1.0.0\"\n\
     dependencies = [\n\
      \"zebra\",\n\
     ]\n"
}

#[test]
fn sbom_parses_packages_sorted_with_purls() {
    use super::{canonical_sbom_bytes, parse_lockfile};
    use std::path::Path;
    let crates = parse_lockfile(lock_fixture(), Path::new("Cargo.lock")).expect("parse");
    assert_eq!(crates.len(), 2);
    assert_eq!(crates[0].name, "apple");
    assert_eq!(crates[1].name, "zebra");

    let bytes = canonical_sbom_bytes("ignatius", "0.1.0", &crates);
    let first = canonical_sbom_bytes("ignatius", "0.1.0", &crates);
    assert_eq!(bytes, first, "the same lockfile must yield the same bytes");
    let text = String::from_utf8(bytes).expect("utf-8");
    assert!(text.contains("\"bomFormat\": \"CycloneDX\""), "{text}");
    assert!(text.contains("\"specVersion\": \"1.5\""), "{text}");
    assert!(text.contains("pkg:cargo/apple@1.0.0"), "{text}");
    assert!(text.contains("pkg:cargo/zebra@2.0.0"), "{text}");
    assert!(
        text.find("pkg:cargo/apple").unwrap() < text.find("pkg:cargo/zebra").unwrap(),
        "components stay sorted: {text}"
    );
    assert!(!text.contains("serialNumber"), "no randomness: {text}");
}

#[test]
fn sbom_rejects_a_lockfile_it_cannot_fully_cover() {
    use super::parse_lockfile;
    use std::path::Path;
    let path = Path::new("Cargo.lock");
    assert!(parse_lockfile("[[package]]\nname = \"only\"\n", path).is_err());
    assert!(
        parse_lockfile(
            "[[package]]\nname = \"a\"\nversion = \"1\"\nmagic = \"x\"\n",
            path
        )
        .is_err()
    );
    assert!(parse_lockfile(
        "[[package]]\nname = \"a\"\nversion = \"1\"\n[[package]]\nname = \"a\"\nversion = \"1\"\n",
        path
    )
    .is_err());
    assert!(
        parse_lockfile(
            "[[package]]\nname = \"a\"\nversion = \"1\"\ndependencies = [\n",
            path
        )
        .is_err()
    );
    assert!(parse_lockfile("", path).is_err());
}

fn sbom_scratch_dir(case: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ignatius-sbom-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst),
        case
    ));
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

#[test]
fn sbom_generate_then_verify_round_trips_and_detects_tampering() {
    use super::{sbom_generate, sbom_verify};
    let dir = sbom_scratch_dir("round-trip");
    let lock = dir.join("Cargo.lock");
    let out = dir.join("sbom.json");
    std::fs::write(&lock, lock_fixture()).expect("fixture");
    let lock = lock.to_str().expect("utf-8").to_owned();
    let out = out.to_str().expect("utf-8").to_owned();

    sbom_generate(&[&format!("--lockfile={lock}"), &format!("--out={out}")]).expect("generate");
    sbom_verify(&[&format!("--lockfile={lock}"), &format!("--sbom={out}")]).expect("verify");

    let mut bytes = std::fs::read(&out).expect("read");
    let last = bytes.len() - 2;
    bytes[last] = if bytes[last] == b'0' { b'1' } else { b'0' };
    std::fs::write(&out, &bytes).expect("tamper");
    assert!(
        sbom_verify(&[&format!("--lockfile={lock}"), &format!("--sbom={out}")]).is_err(),
        "a changed byte must fail verification"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn base64_decode_matches_the_rfc_vectors_and_rejects_junk() {
    use super::base64_decode;
    assert_eq!(base64_decode("TQ=="), Some(b"M".to_vec()));
    assert_eq!(base64_decode("TWE="), Some(b"Ma".to_vec()));
    assert_eq!(base64_decode("TWFu"), Some(b"Man".to_vec()));
    assert_eq!(base64_decode(""), None);
    assert_eq!(base64_decode("TQ="), None);
    assert_eq!(base64_decode("T==="), None);
    assert_eq!(base64_decode("!!!!"), None);
    assert_eq!(base64_decode("TQ==TQ==".repeat(2).as_str()), None);
}

fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let mut group = 0u32;
        for byte in chunk {
            group = (group << 8) | u32::from(*byte);
        }
        group <<= 8 * (3 - chunk.len());
        for index in 0..4 {
            if index <= chunk.len() {
                text.push(ALPHABET[((group >> (18 - index * 6)) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

fn trust_fixture_dir(case: &str, digest_hex: &str, digest_b64: &str) -> std::path::PathBuf {
    use super::{ManifestArtefact, canonical_manifest_bytes, sort_manifest_artefacts};
    let dir = sbom_scratch_dir(case);
    let manifest_dir = dir.join("manifest");
    let bundle_dir = dir.join("bundles");
    std::fs::create_dir_all(&manifest_dir).expect("manifest dir");
    std::fs::create_dir_all(&bundle_dir).expect("bundle dir");
    let mut artefacts = vec![ManifestArtefact {
        name: "ignatius-0.1.0-aarch64-apple-darwin.tar.gz".to_owned(),
        target: "aarch64-apple-darwin".to_owned(),
        format: "tar.gz".to_owned(),
        size_bytes: 8,
        checksum: digest_hex.to_owned(),
    }];
    sort_manifest_artefacts(&mut artefacts);
    let manifest = canonical_manifest_bytes("0.1.0", &"ab".repeat(20), "test", &artefacts);
    std::fs::write(manifest_dir.join("release-manifest.json"), &manifest).expect("manifest");
    let bundle = format!(
        "{{\"messageSignature\":{{\"messageDigest\":{{\"algorithm\":\"SHA2_256\",\"digest\":\"{digest_b64}\"}},\"signature\":\"AAA=\"}}}}"
    );
    std::fs::write(
        bundle_dir.join("ignatius-0.1.0-aarch64-apple-darwin.tar.gz.sigstore.json"),
        &bundle,
    )
    .expect("bundle");
    let provenance = format!(
        "{{\"_type\":\"https://in-toto.io/Statement/v1\",\"subject\":[{{\"name\":\"ignatius-0.1.0-aarch64-apple-darwin.tar.gz\",\"digest\":{{\"sha256\":\"{digest_hex}\"}}}}],\"predicateType\":\"https://slsa.dev/provenance/v1\"}}\n"
    );
    std::fs::write(
        bundle_dir.join("ignatius-0.1.0-aarch64-apple-darwin.tar.gz.intoto.jsonl"),
        &provenance,
    )
    .expect("provenance");
    dir
}

fn fixture_digest() -> (String, String) {
    use sha2::Digest as _;
    let bytes = sha2::Sha256::digest(b"fixture artefact bytes");
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    (hex.clone(), base64_encode(&bytes))
}

#[test]
fn trust_verify_binds_matching_sidecars() {
    use super::trust;
    let (hex, b64) = fixture_digest();
    let dir = trust_fixture_dir("bound", &hex, &b64);
    let manifest = dir.join("manifest").to_str().expect("utf-8").to_owned();
    let bundles = dir.join("bundles").to_str().expect("utf-8").to_owned();
    trust(&[
        "verify",
        &format!("--manifest-dir={manifest}"),
        &format!("--bundle-dir={bundles}"),
    ])
    .expect("bound sidecars verify");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn trust_verify_names_missing_mismatched_and_malformed_sidecars() {
    use super::trust;
    let (hex, b64) = fixture_digest();
    let wrong = "00".repeat(32);

    let dir = trust_fixture_dir("cases", &hex, &b64);
    let manifest = dir.join("manifest").to_str().expect("utf-8").to_owned();
    let bundles = dir.join("bundles").to_str().expect("utf-8").to_owned();
    let run = || {
        trust(&[
            "verify",
            &format!("--manifest-dir={manifest}"),
            &format!("--bundle-dir={bundles}"),
        ])
    };

    std::fs::remove_file(
        dir.join("bundles/ignatius-0.1.0-aarch64-apple-darwin.tar.gz.sigstore.json"),
    )
    .expect("remove");
    assert!(run().is_err(), "a missing bundle must block");
    std::fs::write(
        dir.join("bundles/ignatius-0.1.0-aarch64-apple-darwin.tar.gz.sigstore.json"),
        format!("{{\"messageSignature\":{{\"messageDigest\":{{\"algorithm\":\"SHA2_256\",\"digest\":\"{}\"}}}}}}", base64_encode(&[0u8; 32])),
    )
    .expect("rewrite");
    let error = run().expect_err("a foreign digest must block");
    assert!(error.contains("different digest"), "{error}");

    std::fs::write(
        dir.join("bundles/ignatius-0.1.0-aarch64-apple-darwin.tar.gz.sigstore.json"),
        format!("{{\"messageSignature\":{{\"messageDigest\":{{\"algorithm\":\"SHA512\",\"digest\":\"{b64}\"}}}}}}"),
    )
    .expect("rewrite");
    assert!(run().is_err(), "an unexpected algorithm must block");

    std::fs::write(
        dir.join("bundles/ignatius-0.1.0-aarch64-apple-darwin.tar.gz.sigstore.json"),
        format!("{{\"messageSignature\":{{\"messageDigest\":{{\"algorithm\":\"SHA2_256\",\"digest\":\"{b64}\"}}}}}}"),
    )
    .expect("restore");
    std::fs::write(
        dir.join("bundles/ignatius-0.1.0-aarch64-apple-darwin.tar.gz.intoto.jsonl"),
        format!("{{\"_type\":\"https://in-toto.io/Statement/v1\",\"subject\":[{{\"digest\":{{\"sha256\":\"{wrong}\"}}}}]}}\n"),
    )
    .expect("rewrite");
    assert!(run().is_err(), "a foreign provenance subject must block");
    std::fs::remove_dir_all(&dir).ok();
}

/// A commit alone in a repository of its own, so nothing inherits this checkout.
fn repository_with_one_commit() -> (std::path::PathBuf, impl Fn(&[&str])) {
    let root = sbom_scratch_dir("source-state");
    let work = root.clone();
    let git = move |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=fixture",
                "-c",
                "user.email=fixture@example.invalid",
            ])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .current_dir(&work)
            // A git hook exports these, and they would name the real repository.
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_COMMON_DIR")
            .stdout(std::process::Stdio::null())
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(root.join("file"), "one\n").expect("tracked file");
    git(&["add", "file"]);
    git(&["commit", "--quiet", "--message=fixture"]);
    (root, git)
}

#[test]
fn a_detached_checkout_is_releasable_only_at_its_own_version_tag() {
    let (root, git) = repository_with_one_commit();
    let state = |version: &str| {
        let tagged = is_tagged_for(&root, version).expect("tags");
        let (_, state) = source_identity(&root, tagged).expect("identity");
        (tagged, state)
    };
    assert_eq!(state("0.1.0"), (false, "clean".to_owned()));

    git(&["checkout", "--quiet", "--detach"]);
    assert_eq!(state("0.1.0"), (false, "detached".to_owned()));

    // Neither a bare version nor another tag on the commit is the release tag.
    git(&["tag", "0.1.0"]);
    git(&["tag", "nightly"]);
    assert_eq!(state("0.1.0"), (false, "detached".to_owned()));
    git(&["tag", "v0.1.0"]);
    assert_eq!(state("0.1.0"), (true, "clean".to_owned()));
    assert_eq!(state("0.1.1"), (false, "detached".to_owned()));

    std::fs::write(root.join("file"), "two\n").expect("edit");
    assert_eq!(state("0.1.0"), (true, "modified".to_owned()));
    std::fs::remove_dir_all(&root).expect("remove fixture");
}
