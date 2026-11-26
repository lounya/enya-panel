#!/usr/bin/env bash
set -euo pipefail
cd apps/desktop
npm run generate
npm run check
npm run test
npm run build
cd src-tauri
cargo check
