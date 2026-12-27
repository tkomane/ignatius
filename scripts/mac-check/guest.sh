#!/bin/bash
# Runs inside the throwaway virtual machine of mac-check.sh, which sends it there.
#
# It gets one commit of main ready, then runs that commit's own tests. Its last line is
# the answer. Without one there is no result: getting ready can fail for reasons that
# say nothing about the code, such as the network.
set -uo pipefail

repository="$1"
commit="$2"
# rustup 1.29.4, and what https://static.rust-lang.org lists as its SHA-256.
RUSTUP="https://static.rust-lang.org/rustup/archive/1.29.4/aarch64-apple-darwin/rustup-init"
RUSTUP_SHA256="217d1f3386b158fa54c14e234bf59b060abfb955d511e2603e94ace0467796f8"
TEST_SECONDS=7200

not_ready() {
  echo "mac-check: not ready, $1"
  exit 1
}

cd "$HOME" || not_ready "no home folder"
[[ "$(id -u)" != 0 ]] || not_ready "these tests need an ordinary user"

echo "mac-check step: getting ready"
sw_vers
uname -m
git clone --quiet "$repository" ignatius || not_ready "the repository did not arrive"
cd ignatius || not_ready "no checkout"
# A pull request's commit is not in this clone unless it was merged.
git merge-base --is-ancestor "$commit" origin/main || not_ready "$commit is not on main"
git checkout --quiet --detach "$commit" || not_ready "$commit cannot be checked out"

curl -fsSL --retry 5 -o "$HOME/rustup-init" "$RUSTUP" || not_ready "rustup did not arrive"
echo "$RUSTUP_SHA256  $HOME/rustup-init" | shasum -a 256 --check --quiet || not_ready "rustup is not the reviewed one"
chmod +x "$HOME/rustup-init"
"$HOME/rustup-init" -y --quiet --no-modify-path --profile minimal --default-toolchain none ||
  not_ready "rustup did not install"
export PATH="$HOME/.cargo/bin:$PATH"
# The commit's own rust-toolchain.toml says which compiler.
rustup toolchain install || not_ready "the compiler did not arrive"
cargo fetch --locked || not_ready "the crates did not arrive"
[[ -f scripts/mac-check/tests.sh ]] || not_ready "$commit is older than this check"

# From here on nothing is downloaded, so a failure is about the code.
export CARGO_NET_OFFLINE=true
# At the time limit everything that the tests started ends. One program left behind would
# hold the output open, and the answer would never arrive.
# shellcheck disable=SC2016 # The variables are Perl's.
limit='my $seconds = shift; my $tests = fork // exit 1;
  if (!$tests) { setpgrp; exec @ARGV or exit 127 }
  $SIG{ALRM} = sub { kill "KILL", -$tests }; alarm $seconds;
  waitpid $tests, 0; my $failed = $?; kill "KILL", -$tests; exit($failed ? 1 : 0)'
if perl -e "$limit" "$TEST_SECONDS" bash scripts/mac-check/tests.sh; then
  echo "mac-check answer: passed"
else
  echo "mac-check answer: failed"
fi
