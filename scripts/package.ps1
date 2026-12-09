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

# Builds a release binary and a Windows zip under dist\.
#
# Usage:
#   .\scripts\package.ps1
#   $env:TARGET = "x86_64-pc-windows-msvc"; .\scripts\package.ps1
#   $env:OUT_DIR = "C:\tmp\huginn-dist"; .\scripts\package.ps1
#
# The archive contains the binary, README.md, LICENSE, and
# THIRD_PARTY_NOTICES.md. The script does not sign or upload anything.

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$outDir = if ($env:OUT_DIR) { $env:OUT_DIR } else { Join-Path $root "dist" }
$target = $env:TARGET

$version = $env:VERSION
if (-not $version) {
    $inSection = $false
    foreach ($line in Get-Content (Join-Path $root "Cargo.toml")) {
        if ($line -match '^\[workspace\.package\]') {
            $inSection = $true
            continue
        }
        if ($line -match '^\[') {
            $inSection = $false
        }
        if ($inSection -and $line -match '^\s*version\s*=\s*"([^"]+)"') {
            $version = $Matches[1]
            break
        }
    }
}
if (-not $version) {
    throw "package: could not read the workspace version"
}

$cargoArgs = @("build", "--release", "-p", "huginn-client")
if ($target) {
    $cargoArgs += @("--target", $target)
}
& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) {
    throw "package: cargo build failed"
}

$targetDir = if ($env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR
} else {
    Join-Path $root "target"
}
if (-not [System.IO.Path]::IsPathRooted($targetDir)) {
    $targetDir = Join-Path $root $targetDir
}
$binary = if ($target) {
    Join-Path $targetDir "$target\release\huginn-client.exe"
} else {
    Join-Path $targetDir "release\huginn-client.exe"
}
if (-not (Test-Path $binary)) {
    throw "package: built binary not found at $binary"
}

if (-not (Test-Path $outDir)) {
    New-Item -ItemType Directory -Path $outDir | Out-Null
}
$sumsPath = Join-Path $outDir "SHA256SUMS"
if (Test-Path $sumsPath) {
    Remove-Item $sumsPath
}

$platformSuffix = if ($target) {
    $target
} else {
    $architecture = switch ($env:PROCESSOR_ARCHITECTURE) {
        "AMD64" { "x86_64" }
        "ARM64" { "aarch64" }
        default { $env:PROCESSOR_ARCHITECTURE.ToLower() }
    }
    "windows-$architecture"
}

$staging = Join-Path $outDir "huginn-client-$version-$platformSuffix"
if (Test-Path $staging) {
    Remove-Item -Recurse -Force $staging
}
New-Item -ItemType Directory -Path $staging | Out-Null
Copy-Item $binary (Join-Path $staging "huginn-client.exe")
Copy-Item (Join-Path $root "README.md") (Join-Path $staging "README.md")
Copy-Item (Join-Path $root "LICENSE") (Join-Path $staging "LICENSE")
Copy-Item (Join-Path $root "THIRD_PARTY_NOTICES.md") (Join-Path $staging "THIRD_PARTY_NOTICES.md")

$archiveName = "huginn-client-$version-$platformSuffix.zip"
$archive = Join-Path $outDir $archiveName
if (Test-Path $archive) {
    Remove-Item $archive
}
Compress-Archive -Path (Join-Path $staging "*") -DestinationPath $archive
Remove-Item -Recurse -Force $staging

$hash = (Get-FileHash -Algorithm SHA256 -Path $archive).Hash.ToLower()
"$hash  $archiveName" | Set-Content -Encoding ascii $sumsPath

Write-Host "package: wrote $archive"
Write-Host "package: wrote $sumsPath"
