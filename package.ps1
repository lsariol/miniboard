# Builds MiniBoard's installer and update files, as the release workflow does.
#
# Usage: .\package.ps1 [-Version 0.1.0] [-Out <folder>]
#
# Needs vpk, Velopack's packaging tool: install the .NET 8 SDK, then run
# "dotnet tool install -g vpk --version 1.3.39-g8d2844f". Writes MiniBoard-win-Setup.exe,
# a portable zip and the update files to -Out, .dev\releases by default.
param([string]$Version = "", [string]$Out = "")
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (-not $Version) {
    $line = Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    $Version = $line.Matches[0].Groups[1].Value
}
if (-not $Out) { $Out = Join-Path $PSScriptRoot ".dev\releases" }

$vpk = (Get-Command vpk -ErrorAction SilentlyContinue).Source
if (-not $vpk -and (Test-Path "$env:USERPROFILE\.dotnet\tools\vpk.exe")) {
    $vpk = "$env:USERPROFILE\.dotnet\tools\vpk.exe"
}
if (-not $vpk) {
    throw "vpk not found. Install the .NET 8 SDK, then: dotnet tool install -g vpk --version 1.3.39-g8d2844f"
}

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw "Build failed; the compiler's messages are above." }

# Only the program goes in the package: the icon and the firmware are built into it.
$stage = Join-Path $PSScriptRoot ".dev\package"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item "target\release\miniboard.exe" $stage

& $vpk pack `
    --packId MiniBoard `
    --packVersion $Version `
    --packDir $stage `
    --mainExe miniboard.exe `
    --packTitle MiniBoard `
    --runtime win-x64 `
    --packAuthors Mobasity `
    --icon assets\miniboard.ico `
    --shortcuts StartMenuRoot `
    --outputDir $Out `
    --yes
if ($LASTEXITCODE -ne 0) { throw "vpk pack failed; its messages are above." }

Write-Host "Packaged MiniBoard $Version in $Out" -ForegroundColor Green
