#!/bin/bash
# macOS gate for Orbit: fmt, clippy and tests. Run on a Mac:  bash scripts/mac-check.sh
set -euo pipefail
cd "$(dirname "$0")/../src"
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
echo "mac-check: ok ($(sw_vers -productVersion), $(uname -m))"
