# Builds the MiniBoard firmware in QMK's Docker image and puts the .hex in firmware\build.
#
# Usage: .\firmware\build.ps1
#
# The first run fetches QMK into firmware\qmk_firmware. Every run applies
# qmk-raw-hid.patch, which makes Raw HID messages 8 bytes on V-USB boards.

$Keymap = "raw"

$ErrorActionPreference = "Stop"
$QmkCommit = "261e936c14c7b732a2fd6c9bd2a5ac4f405a987f"
$Image = "ghcr.io/qmk/qmk_cli@sha256:b7d7fa8fb4432b569931de5ad59098cb788f440ed61a62c5126746b71aee0f4a"

$root = $PSScriptRoot
$qmk = Join-Path $root "qmk_firmware"
$patch = Join-Path $root "qmk-raw-hid.patch"

function Invoke-Git {
    git @args
    if ($LASTEXITCODE -ne 0) { throw "git $($args -join ' ') failed." }
}

if (-not (Test-Path $qmk)) {
    Write-Host "Fetching QMK $($QmkCommit.Substring(0, 8))..."
    Invoke-Git -c core.autocrlf=false init -q $qmk
    Invoke-Git -C $qmk remote add origin https://github.com/qmk/qmk_firmware.git
    Invoke-Git -C $qmk fetch -q --depth 1 origin $QmkCommit
    Invoke-Git -C $qmk -c core.autocrlf=false checkout -q FETCH_HEAD
    Invoke-Git -C $qmk -c core.autocrlf=false submodule update -q --init --depth 1 lib/vusb lib/printf lib/lufa
}

# Apply the patch unless it already is.
git -C $qmk apply --reverse --check $patch 2>$null
if ($LASTEXITCODE -ne 0) {
    Invoke-Git -C $qmk apply $patch
    Write-Host "Applied qmk-raw-hid.patch."
}

Write-Host "Building keymap '$Keymap' (this takes several minutes)..."
docker run --rm `
    -v "${qmk}:/qmk_firmware" `
    -v "$(Join-Path $root 'keyboards\miniboard'):/qmk_firmware/keyboards/miniboard" `
    -w /qmk_firmware $Image qmk compile -kb miniboard -km $Keymap
if ($LASTEXITCODE -ne 0) { throw "Build failed; the compiler's messages are above." }

$hex = "miniboard_$Keymap.hex"
New-Item -ItemType Directory -Force (Join-Path $root "build") | Out-Null
Copy-Item (Join-Path $qmk $hex) (Join-Path $root "build\$hex") -Force
Write-Host "Built firmware\build\$hex"
