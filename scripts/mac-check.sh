#!/bin/bash
# macOS gate for Orbit: fmt, clippy and tests. Run on a Mac:  bash scripts/mac-check.sh
# All three always run, so one failure never hides the next.
set -euo pipefail
cd "$(dirname "$0")/../src"
export MACOSX_DEPLOYMENT_TARGET=13.0
failed=""
cargo fmt --all -- --check || failed="$failed fmt"
cargo clippy --workspace --all-targets --keep-going -- -D warnings || failed="$failed clippy"
cargo test --workspace --no-fail-fast || failed="$failed tests"
[ -z "$failed" ] || { echo "mac-check: fail ($failed )" >&2; exit 1; }
echo "mac-check: ok ($(sw_vers -productVersion), $(uname -m))"
