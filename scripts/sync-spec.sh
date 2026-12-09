#!/bin/sh
# Huginn Client — the native, Discord-like desktop client for the Huginn network.
# Copyright (C) 2026 Artemii Fedotov (n45037)
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU Affero General Public License as published
# by the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU Affero General Public License for more details.
#
# You should have received a copy of the GNU Affero General Public License
# along with this program.  If not, see <https://www.gnu.org/licenses/>.

# Vendors a pinned huginn-protocol snapshot into spec/.
#
# Usage:
#   ./scripts/sync-spec.sh [snapshot-directory]
#   SPEC_SOURCE=../protocol/dist/spec-snapshot ./scripts/sync-spec.sh
#
# The source must be a snapshot produced by huginn-protocol's
# `make snapshot` target. The builder script owns the directory set; this
# client only copies it verbatim and records the version.

set -eu

root_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
source_dir=${1:-${SPEC_SOURCE:-../protocol/dist/spec-snapshot}}
case "$source_dir" in
    /*) ;;
    *) source_dir="$root_dir/$source_dir" ;;
esac

if [ ! -d "$source_dir" ]; then
    echo "sync-spec: snapshot not found at $source_dir" >&2
    echo "sync-spec: run 'make snapshot' in the huginn-protocol repository first" >&2
    exit 1
fi

if [ ! -f "$source_dir/SPEC_VERSION" ]; then
    echo "sync-spec: $source_dir/SPEC_VERSION is missing" >&2
    echo "sync-spec: the source must be a huginn-protocol snapshot, not the repository root" >&2
    exit 1
fi

if [ ! -f "$source_dir/manifest.json" ]; then
    echo "sync-spec: $source_dir/manifest.json is missing" >&2
    echo "sync-spec: the source must be a huginn-protocol snapshot, not the repository root" >&2
    exit 1
fi

if ! grep -q '"name": "huginn-protocol-spec"' "$source_dir/manifest.json"; then
    echo "sync-spec: $source_dir/manifest.json is not a huginn-protocol snapshot" >&2
    exit 1
fi

version=$(tr -d '\r\n' < "$source_dir/SPEC_VERSION")
if [ -z "$version" ]; then
    echo "sync-spec: SPEC_VERSION is empty" >&2
    exit 1
fi

target_dir="$root_dir/spec"
staging_dir="$root_dir/.spec-staging"

rm -rf "$staging_dir"
mkdir -p "$staging_dir"
cp -R "$source_dir"/. "$staging_dir"/
find "$staging_dir" -name '.DS_Store' -type f -delete

if [ ! -f "$staging_dir/SPEC_VERSION" ]; then
    echo "sync-spec: copied snapshot lost SPEC_VERSION" >&2
    rm -rf "$staging_dir"
    exit 1
fi

rm -rf "$target_dir"
mv "$staging_dir" "$target_dir"
printf '%s\n' "$version" > "$root_dir/SPEC_VERSION"

if command -v sha256sum >/dev/null 2>&1; then
    manifest_hash=$(sha256sum "$target_dir/manifest.json" | awk '{print $1}')
else
    manifest_hash=$(shasum -a 256 "$target_dir/manifest.json" | awk '{print $1}')
fi
tag=$(git -C "$source_dir/../.." describe --tags --exact-match HEAD 2>/dev/null || true)
commit=$(git -C "$source_dir/../.." rev-parse HEAD 2>/dev/null || true)
cat > "$root_dir/SPEC_SOURCE" <<EOF
spec_version: $version
source_repository: huginn-protocol
source_tag: ${tag:-unknown}
source_commit: ${commit:-unknown}
manifest_sha256: $manifest_hash
EOF

echo "sync-spec: vendored huginn-protocol $version into spec/"
echo "sync-spec: manifest sha256 $manifest_hash"
