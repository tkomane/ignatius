#!/bin/bash
# The macOS tests, for the owner's Apple silicon Mac. A contract test keeps them the
# same as those of .github/workflows/macos.yml.
set -euo pipefail

export CARGO_INCREMENTAL=0
export RUST_BACKTRACE=1
export RUSTFLAGS="-D warnings"
export IGNATIUS_XTASK_BIN="$PWD/target/debug/xtask"

step() {
  echo "mac-check step: $1"
}

step "Compile every workspace target"
cargo build --locked --workspace --all-targets --all-features
step "Require the Unix PTY launcher"
command -v script
step "Run every auto-discovered test target"
cargo test --locked --workspace --all-targets --all-features
step "Run documentation examples"
cargo test --locked --workspace --doc --all-features
step "Terminal refusal and startup smoke test"
ignatius=target/debug/ignatius
"$ignatius" version --verbose
"$ignatius" doctor
set +e
"$ignatius" connect "postgres://x@127.0.0.1:1/y?connect_timeout=2" >/dev/null 2>&1
connect_status=$?
"$ignatius" query "postgres://x@127.0.0.1:1/y?connect_timeout=2" -c "SELECT 1" >/dev/null 2>&1
query_status=$?
set -e
if [[ "$connect_status" -ne 2 ]]; then
  echo "expected usage exit code 2 without a terminal, got $connect_status" >&2
  exit 1
fi
if [[ "$query_status" -ne 4 ]]; then
  echo "expected connection exit code 4, got $query_status" >&2
  exit 1
fi
