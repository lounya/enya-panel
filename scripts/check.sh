#!/usr/bin/env bash
set -euo pipefail

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

if [ -d apps/desktop/node_modules ]; then
  bash scripts/check-desktop.sh
fi
