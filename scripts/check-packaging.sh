#!/usr/bin/env bash
set -Eeuo pipefail
export LC_ALL=C

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"

spec=packaging/enya-panel.spec
desktop_file=packaging/enya-panel.desktop
service_file=packaging/enya-daemon.service
icon_sizes=(32 48 64 128 256 512)

fail() {
  echo "error: $*" >&2
  exit 1
}

for tool in desktop-file-validate rpmspec systemd-analyze file cmp node; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing required tool: $tool"
done

require_file() {
  [ -f "$1" ] || fail "missing $1"
}

require_file LICENSE
require_file "$spec"
require_file "$desktop_file"
require_file "$service_file"
for size in "${icon_sizes[@]}"; do
  require_file "packaging/icons/hicolor/${size}x${size}/apps/enya-panel.png"
done

desktop-file-validate "$desktop_file" || fail "desktop entry validation failed: $desktop_file"

tmp_service=$(mktemp --suffix=.service)
trap 'rm -f "$tmp_service"' EXIT
sed 's|^ExecStart=.*|ExecStart=/bin/true|' "$service_file" >"$tmp_service"
systemd-analyze verify "$tmp_service" || fail "systemd unit verification failed: $service_file"

for size in "${icon_sizes[@]}"; do
  icon="packaging/icons/hicolor/${size}x${size}/apps/enya-panel.png"
  info=$(file -b "$icon")
  case $info in
    *"${size} x ${size}"*) ;;
    *) fail "$icon is not ${size}x${size}: $info" ;;
  esac
done

cmp packaging/icons/hicolor/512x512/apps/enya-panel.png apps/desktop/src-tauri/icons/icon.png ||
  fail "512x512 icon differs from apps/desktop/src-tauri/icons/icon.png"

grep -q 'Copyright (c) 2026 lounya' LICENSE || fail "LICENSE is missing the copyright line"

rpmspec -P "$spec" >/dev/null || fail "$spec does not parse"

spec_version=$(rpmspec -q --srpm --qf '%{VERSION}' "$spec")

# Version of the [package] table, not of any dependency requirement.
cargo_toml_version() {
  awk '
    /^\[/ { in_package = ($0 == "[package]"); next }
    in_package && /^version[[:space:]]*=/ {
      line = $0
      sub(/^version[[:space:]]*=[[:space:]]*"/, "", line)
      sub(/".*$/, "", line)
      print line
      exit
    }
  ' "$1"
}

lock_version() {
  awk -v want="$2" '
    /^\[\[package\]\]/ { matched = 0; next }
    /^name = "/ {
      name = $0
      sub(/^name = "/, "", name)
      sub(/"$/, "", name)
      matched = (name == want)
      next
    }
    matched && /^version = "/ {
      version = $0
      sub(/^version = "/, "", version)
      sub(/"$/, "", version)
      print version
      exit
    }
  ' "$1"
}

json_version() {
  local file=$1 value
  shift
  value=$(node -e '
    const fs = require("fs");
    let value = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
    for (const key of process.argv.slice(2)) {
      value = value == null ? value : value[key];
    }
    if (typeof value !== "string") process.exit(2);
    process.stdout.write(value);
  ' "$file" "$@") || fail "cannot read version '$*' from $file"
  printf '%s' "$value"
}

mismatches=0
check_version() {
  local label=$1 actual=$2
  if [ "$actual" != "$spec_version" ]; then
    printf 'version mismatch: %s has %s, expected %s\n' \
      "$label" "${actual:-<missing>}" "$spec_version" >&2
    mismatches=1
  fi
}

cli_version=$(cargo_toml_version crates/enya-cli/Cargo.toml)
daemon_version=$(cargo_toml_version crates/enya-daemon/Cargo.toml)
tauri_crate_version=$(cargo_toml_version apps/desktop/src-tauri/Cargo.toml)
package_json_version=$(json_version apps/desktop/package.json version)
package_lock_version=$(json_version apps/desktop/package-lock.json version)
# packages[""] is npm's record for the root package itself.
package_lock_root_version=$(json_version apps/desktop/package-lock.json packages "" version)
tauri_conf_version=$(json_version apps/desktop/src-tauri/tauri.conf.json version)
# src-tauri is outside the workspace, so the two lockfiles cover different members.
lock_cli_version=$(lock_version Cargo.lock enya-cli)
lock_daemon_version=$(lock_version Cargo.lock enya-daemon)
lock_panel_version=$(lock_version apps/desktop/src-tauri/Cargo.lock enya-panel)

check_version "$spec" "$spec_version"
check_version crates/enya-cli/Cargo.toml "$cli_version"
check_version crates/enya-daemon/Cargo.toml "$daemon_version"
check_version apps/desktop/src-tauri/Cargo.toml "$tauri_crate_version"
check_version apps/desktop/package.json "$package_json_version"
check_version apps/desktop/package-lock.json "$package_lock_version"
check_version 'apps/desktop/package-lock.json packages[""].version' "$package_lock_root_version"
check_version apps/desktop/src-tauri/tauri.conf.json "$tauri_conf_version"
check_version Cargo.lock:enya-cli "$lock_cli_version"
check_version Cargo.lock:enya-daemon "$lock_daemon_version"
check_version apps/desktop/src-tauri/Cargo.lock:enya-panel "$lock_panel_version"

[ "$mismatches" -eq 0 ] || fail "version cross-check failed"

echo "packaging checks passed"
