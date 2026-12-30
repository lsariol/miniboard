# Builds MiniBoard's installer and update files, as the release workflow does.
#
# Usage: .\package.ps1 [-Version 1.0.0] [-Out <folder>] [-NoBuild]
#
# Needs vpk, Velopack's packaging tool: install the .NET 8 SDK, then run
# "dotnet tool install -g vpk --version 1.3.39-g8d2844f". The other tools are downloaded.
# Writes MiniBoard-win-Setup.exe, a portable zip and the update files to -Out,
# .dev\releases by default.
param([string]$Version = "", [string]$Out = "", [switch]$NoBuild)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (-not $Version) {
    $line = Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    $Version = $line.Matches[0].Groups[1].Value
}
if (-not $Out) { $Out = Join-Path $PSScriptRoot ".dev\releases" }

if (-not (Get-Command vpk -ErrorAction SilentlyContinue)) {
    throw "vpk not found. Install the .NET 8 SDK, then: dotnet tool install -g vpk --version 1.3.39-g8d2844f"
}
$tools = @{}
foreach ($name in "inlay", "cargo-about") {
    $tools[$name] = & "$PSScriptRoot\installer\get-tool.ps1" $name
    if ($LASTEXITCODE -ne 0) { throw "$name is missing; the reason is above." }
}

if (-not $NoBuild) {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "Build failed; the compiler's messages are above." }
}

# A DLL Windows doesn't bring, such as Visual C++'s runtime, would keep MiniBoard from starting.
$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    # -all also finds an installation that its setup calls incomplete.
    $dumpbin = & $vswhere -all -latest -products * -find "VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe" | Select-Object -Last 1
}
if (-not $dumpbin) { throw "dumpbin.exe not found. Install Visual Studio's C++ build tools." }
$dlls = & $dumpbin /nologo /dependents "target\release\miniboard.exe" |
    ForEach-Object { if ($_ -match '^\s+(\S+\.dll)$') { $Matches[1] } }
if (-not $dlls) { throw "dumpbin didn't say which DLLs miniboard.exe needs." }
$foreign = $dlls | Where-Object {
    $file = Join-Path $env:SystemRoot "System32\$_"
    # Names that start this way are Windows' own, and stand for other files.
    $_ -notlike "api-ms-win-*" -and
        -not ((Test-Path $file) -and (Get-AuthenticodeSignature $file).IsOSBinary)
}
if ($foreign) { throw "miniboard.exe needs $($foreign -join ', '), which isn't part of Windows. Link it statically; see .cargo\config.toml." }

# Only the program and the license notices go in the package: the icon and the firmware are
# built into the program.
$stage = Join-Path $PSScriptRoot ".dev\package"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item "target\release\miniboard.exe" $stage
$notices = Join-Path $stage "third-party-licenses.html"
& "$($tools['cargo-about'])\cargo-about.exe" generate --locked -c installer\about.toml installer\licenses.hbs -o $notices
if ($LASTEXITCODE -ne 0) { throw "The license notices couldn't be made; cargo-about's messages are above." }
# cargo-about only knows Rust's packages, so the firmware's license is filled in here.
$license = [Net.WebUtility]::HtmlEncode([IO.File]::ReadAllText("$PSScriptRoot\firmware\LICENSE"))
[IO.File]::WriteAllText($notices, [IO.File]::ReadAllText($notices).Replace("FIRMWARE-LICENSE", $license))
# The installer contains software of its own, whose notices come with Inlay.
Copy-Item "$($tools['inlay'])\inlay-setup-licenses.txt" (Join-Path $stage "installer-licenses.txt")

& "$($tools['inlay'])\inlay.exe" package --source $stage --version $Version --out $Out
if ($LASTEXITCODE -ne 0) { throw "Packaging failed; Inlay's messages are above." }
Write-Host "Packaged MiniBoard $Version in $Out" -ForegroundColor Green
