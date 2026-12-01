#!/usr/bin/env bash
set -Eeuo pipefail
export LC_ALL=C

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"

release=${RELEASE-1}
spec=packaging/enya-panel.spec
rpm_topdir=$repo_root/target/rpm
sources=$rpm_topdir/SOURCES

fail() {
  echo "error: $*" >&2
  exit 1
}

[[ $release =~ ^[0-9]+$ ]] || fail "RELEASE must be a number, got '${release}'"

for tool in cargo npm node rpmbuild desktop-file-validate; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing required tool: $tool"
done

userunitdir=$(rpm --eval '%{_userunitdir}' 2>/dev/null || true)
if [ -z "$userunitdir" ] || [ "$userunitdir" = '%{_userunitdir}' ]; then
  fail "%{_userunitdir} is not defined by the installed rpm macros"
fi

bash scripts/check-packaging.sh

cargo build --release --locked -p enya-cli -p enya-daemon
(cd apps/desktop && npm ci && npx tauri build --no-bundle -- --locked)

binaries=(
  target/release/enya
  target/release/enya-daemon
  apps/desktop/src-tauri/target/release/enya-panel
)
for binary in "${binaries[@]}"; do
  [ -x "$binary" ] || fail "missing or non-executable binary: $binary"
done

cmp packaging/icons/hicolor/512x512/apps/enya-panel.png apps/desktop/src-tauri/icons/icon.png ||
  fail "512x512 icon differs from apps/desktop/src-tauri/icons/icon.png"

rm -rf "$sources"
mkdir -p "$sources/icons"
cp "${binaries[@]}" "$sources/"
cp packaging/enya-panel.desktop packaging/enya-daemon.service LICENSE "$sources/"
cp -a packaging/icons/hicolor "$sources/icons/hicolor"

version=$(rpmspec -q --srpm --qf '%{VERSION}' "$spec")

rpmbuild -bb "$spec" \
  --define "_topdir $rpm_topdir" \
  --define "_sourcedir $sources" \
  --define "build_release $release"

mapfile -t rpms < <(find "$rpm_topdir/RPMS" -type f -name "enya-panel-${version}-${release}.*.rpm")
[ "${#rpms[@]}" -gt 0 ] || fail "no rpm built for version ${version} release ${release}"

for rpm in "${rpms[@]}"; do
  echo "$rpm"
done
