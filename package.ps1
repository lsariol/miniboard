# Builds MiniBoard's installer and update files, as the release workflow does.
#
# Usage: .\package.ps1 [-Version 0.1.0] [-Out <folder>]
#
# Needs vpk, Velopack's packaging tool (install the .NET 8 SDK, then run
# "dotnet tool install -g vpk --version 1.3.39-g8d2844f"), and Inno Setup 6. Writes
# MiniBoard-win-Setup.exe, a portable zip and the update files to -Out, .dev\releases by default.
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

# A per-user install comes first: it's the one the release workflow puts on GitHub's machines.
$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    (Get-Command ISCC -ErrorAction SilentlyContinue).Source,
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) {
    throw "Inno Setup 6 not found. Install it from https://jrsoftware.org/isdl.php, then run this again."
}

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw "Build failed; the compiler's messages are above." }

# Only the program goes in the package: the icon and the firmware are built into it.
$stage = Join-Path $PSScriptRoot ".dev\package"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item "target\release\miniboard.exe" $stage

# Velopack makes the update files and the portable package; the installer is Inno Setup's.
& $vpk pack `
    --packId MiniBoard `
    --packVersion $Version `
    --packDir $stage `
    --mainExe miniboard.exe `
    --packTitle MiniBoard `
    --runtime win-x64 `
    --packAuthors Mobasity `
    --icon assets\miniboard.ico `
    --noInst `
    --outputDir $Out `
    --yes
if ($LASTEXITCODE -ne 0) { throw "vpk pack failed; its messages are above." }

# The installer puts the portable package's files in the folder the user picks.
$portable = Join-Path $PSScriptRoot ".dev\portable"
Remove-Item -Recurse -Force $portable -ErrorAction SilentlyContinue
Expand-Archive (Join-Path $Out "MiniBoard-win-Portable.zip") $portable

$numeric = ($Version -split '-')[0]
& $iscc /Qp "/DVersion=$Version" "/DNumericVersion=$numeric" "/DSource=$portable" "/O$Out" installer\miniboard.iss
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed; its messages are above." }

Write-Host "Packaged MiniBoard $Version in $Out" -ForegroundColor Green
