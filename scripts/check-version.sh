#!/usr/bin/env bash
# Fails if the files that carry the version disagree. Give a tag to check it too:
#   ./scripts/check-version.sh v3.0.0
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n '/^\[workspace\.package\]/,/^\[workspace\.dependencies\]/s/^version = "\(.*\)"/\1/p' Cargo.toml)
status=0
fail() {
  echo "$1" >&2
  status=1
}

[[ $version =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-(alpha|beta|rc)\.[1-9][0-9]*)?$ ]] ||
  fail "Cargo.toml: '$version' is not a version this project uses, see docs/RELEASING.md"

for file in app/tauri.conf.json plugin/manifest.json ui/package.json; do
  grep -qF "\"version\": \"$version\"" "$file" || fail "$file: expected version $version"
done

# Arch versions cannot contain '-', so PKGBUILD follows stable versions only.
if [[ $version != *-* ]]; then
  grep -qxF "pkgver=$version" packaging/arch/PKGBUILD || fail "packaging/arch/PKGBUILD: expected pkgver=$version"
fi

if [[ $# -gt 0 && $1 != "v$version" ]]; then
  fail "tag $1 does not match version $version"
fi

((status == 0)) && echo "version $version: ok"
exit "$status"
