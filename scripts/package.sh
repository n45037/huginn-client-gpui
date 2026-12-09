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

# Builds a release binary and a platform package under dist/.
#
# Usage:
#   ./scripts/package.sh
#   TARGET=aarch64-apple-darwin ./scripts/package.sh
#   OUT_DIR=/tmp/huginn-dist ./scripts/package.sh
#
# macOS: dist/Huginn.app plus a zip archive.
# Linux and other Unix hosts: a tar.gz archive.
# Artifacts include README.md, LICENSE, and THIRD_PARTY_NOTICES.md.
# The script does not sign, notarize, or upload anything.

set -eu

root_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
out_dir=${OUT_DIR:-"$root_dir/dist"}
target=${TARGET:-}

workspace_version() {
    awk '
        /^\[workspace\.package\]$/ { in_section = 1; next }
        /^\[/ { in_section = 0 }
        in_section && $1 == "version" {
            value = $3
            gsub(/"/, "", value)
            print value
            exit
        }
    ' "$root_dir/Cargo.toml"
}

version=${VERSION:-$(workspace_version)}
if [ -z "$version" ]; then
    echo "package: could not read the workspace version" >&2
    exit 1
fi

host_os=$(uname -s | tr '[:upper:]' '[:lower:]')
host_arch=$(uname -m)
case "$host_os" in
    darwin) platform_os=macos ;;
    linux) platform_os=linux ;;
    *) platform_os=$host_os ;;
esac
case "$host_arch" in
    amd64) platform_arch=x86_64 ;;
    arm64) platform_arch=aarch64 ;;
    *) platform_arch=$host_arch ;;
esac

if [ -n "$target" ]; then
    platform_suffix=$target
    cargo_target_args="--target $target"
else
    platform_suffix="$platform_os-$platform_arch"
    cargo_target_args=""
fi

# shellcheck disable=SC2086
cargo build --release -p huginn-client $cargo_target_args

target_dir=${CARGO_TARGET_DIR:-"$root_dir/target"}
case "$target_dir" in
    /*) ;;
    *) target_dir="$root_dir/$target_dir" ;;
esac
if [ -n "$target" ]; then
    binary="$target_dir/$target/release/huginn-client"
else
    binary="$target_dir/release/huginn-client"
fi
if [ ! -x "$binary" ]; then
    echo "package: built binary not found at $binary" >&2
    exit 1
fi

mkdir -p "$out_dir"
rm -f "$out_dir/SHA256SUMS"

copy_notices() {
    destination=$1
    cp "$root_dir/README.md" "$destination/README.md"
    cp "$root_dir/LICENSE" "$destination/LICENSE"
    cp "$root_dir/THIRD_PARTY_NOTICES.md" "$destination/THIRD_PARTY_NOTICES.md"
}

checksum() {
    archive=$1
    if command -v sha256sum >/dev/null 2>&1; then
        (cd "$out_dir" && sha256sum "$archive" >> SHA256SUMS)
    else
        (cd "$out_dir" && shasum -a 256 "$archive" >> SHA256SUMS)
    fi
}

if [ "$host_os" = "darwin" ] && [ -z "$target" ]; then
    app_dir="$out_dir/Huginn.app"
    contents="$app_dir/Contents"
    rm -rf "$app_dir"
    mkdir -p "$contents/MacOS" "$contents/Resources"
    cp "$binary" "$contents/MacOS/huginn-client"
    chmod 755 "$contents/MacOS/huginn-client"
    copy_notices "$contents/Resources"
    printf 'APPL????' > "$contents/PkgInfo"
    cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Huginn</string>
    <key>CFBundleExecutable</key>
    <string>huginn-client</string>
    <key>CFBundleIdentifier</key>
    <string>dev.huginn.client</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Huginn</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.social-networking</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSCameraUsageDescription</key>
    <string>Huginn uses the camera when you enable video.</string>
    <key>NSMicrophoneUsageDescription</key>
    <string>Huginn uses the microphone for voice channels.</string>
</dict>
</plist>
PLIST
    archive="huginn-client-$version-$platform_suffix.zip"
    rm -f "$out_dir/$archive"
    if command -v ditto >/dev/null 2>&1; then
        ditto -c -k --sequesterRsrc --keepParent "$app_dir" "$out_dir/$archive"
    else
        (cd "$out_dir" && zip -qr "$archive" "Huginn.app")
    fi
else
    staging="$out_dir/huginn-client-$version-$platform_suffix"
    rm -rf "$staging"
    mkdir -p "$staging"
    cp "$binary" "$staging/huginn-client"
    chmod 755 "$staging/huginn-client"
    copy_notices "$staging"
    archive="huginn-client-$version-$platform_suffix.tar.gz"
    rm -f "$out_dir/$archive"
    tar -czf "$out_dir/$archive" -C "$out_dir" "huginn-client-$version-$platform_suffix"
    rm -rf "$staging"
fi

checksum "$archive"
echo "package: wrote $out_dir/$archive"
echo "package: wrote $out_dir/SHA256SUMS"
