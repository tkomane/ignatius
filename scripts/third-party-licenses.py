#!/usr/bin/env python3
"""Write the licence texts of every crate compiled into a release binary.

The licences of these crates ask for their copyright and permission notices to
travel with a binary. The list is the normal dependency graph of the three
release targets. Texts come from the locked crate sources that Cargo already has.

    python3 scripts/third-party-licenses.py          write THIRD_PARTY_LICENSES.txt
    python3 scripts/third-party-licenses.py --check  fail when it is out of date
"""

import argparse
import json
import subprocess
import sys
from pathlib import Path

TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
)
ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "THIRD_PARTY_LICENSES.txt"
PREFIXES = ("license", "licence", "copying", "copyright", "notice", "unlicense")
RULE = "=" * 78

HEADER = """\
Third-party licences for Ignatius

Written by scripts/third-party-licenses.py from Cargo.lock. Do not edit.

The crates below are compiled into the macOS, Windows or Linux binary, or into
all three. Where a crate offers a choice that includes the MIT licence, its MIT
text is given. THIRD_PARTY_NOTICES.md adds the notices for the C code in
aws-lc-sys, for the bundled font and for the changed copy of tokio-postgres.

The binaries also contain the Rust standard library, copyright The Rust Project
Developers, under MIT or Apache-2.0: https://github.com/rust-lang/rust

The source of each crate, including those under MPL-2.0, is at
https://crates.io/crates/<name>/<version>
"""


def cargo(*arguments):
    result = subprocess.run(
        ("cargo", *arguments), cwd=ROOT, stdout=subprocess.PIPE, check=True
    )
    return result.stdout.decode("utf-8")


def shipped():
    """The (name, version) of each crate the feature resolver links in."""
    crates = set()
    for target in TARGETS:
        tree = cargo(
            "tree", "--locked", "--package", "ignatius", "--target", target,
            "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}",
        )  # fmt: skip
        for line in tree.splitlines():
            if line:
                name, version = line.split()[:2]
                crates.add((name, version.removeprefix("v")))
    return {crate for crate in crates if crate[0] != "ignatius"}


def texts(package):
    """The licence files that a copy of this crate has to carry."""
    directory = Path(package["manifest_path"]).parent
    files = sorted(
        path
        for path in directory.iterdir()
        if path.is_file() and path.name.lower().startswith(PREFIXES)
    )
    offered = package["license"].replace("/", " OR ")
    if " AND " not in offered and "MIT" in offered.split():
        # Any one licence of the choice is enough, and MIT needs no other file.
        mit = [path for path in files if "mit" in path.name.lower()]
        files = mit or files
    return [
        "\n".join(line.rstrip() for line in path.read_text("utf-8").splitlines()).strip()
        for path in files
    ]


def render():
    metadata = json.loads(cargo("metadata", "--locked", "--format-version", "1"))
    packages = {(item["name"], item["version"]): item for item in metadata["packages"]}
    listing, without, by_text = [], [], {}
    for crate in sorted(shipped()):
        package = packages[crate]
        label = " ".join(crate)
        if not package["license"]:
            sys.exit(f"third-party licences: {label} declares no licence")
        listing.append(f"{label}: {package['license']}")
        found = texts(package)
        for text in found:
            by_text.setdefault(text, []).append(label)
        if not found:
            authors = ", ".join(package["authors"]) or "the authors named at its repository"
            without.append(f"{label}: {package['license']}, by {authors}\n  {package['repository']}")

    parts = [HEADER, "Crates\n\n" + "\n".join(listing) + "\n"]
    if without:
        parts.append(
            "These crates are published without a licence file. The licence they declare\n"
            "applies, and the standard texts are among those below.\n\n"
            + "\n".join(without)
            + "\n"
        )
    for text, crates in sorted(by_text.items(), key=lambda item: item[1]):
        parts.append(f"{', '.join(crates)}\n\n{text}\n")
    return f"\n{RULE}\n".join(parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="write nothing")
    check = parser.parse_args().check
    expected = render().encode("utf-8")
    if not check:
        OUTPUT.write_bytes(expected)
    elif not OUTPUT.is_file() or OUTPUT.read_bytes() != expected:
        sys.exit(
            "third-party licences: THIRD_PARTY_LICENSES.txt does not match Cargo.lock.\n"
            "Run: python3 scripts/third-party-licenses.py"
        )


if __name__ == "__main__":
    main()
