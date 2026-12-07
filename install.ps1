# Builds MiniBoard and puts it in .dev\install, then starts it.
# Run again after any change; a running copy is stopped first.
$ErrorActionPreference = "Stop"

$built = Join-Path $PSScriptRoot "target\release\miniboard.exe"
$dir   = Join-Path $PSScriptRoot ".dev\install"
$exe   = Join-Path $dir "miniboard.exe"

# Stop whichever copy is running, since Windows won't replace a running program. Any copy
# can tell the running one to quit, and waits until it has.
$quitter = @($exe, $built) | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($quitter) {
    Start-Process $quitter -ArgumentList quit -Wait -WindowStyle Hidden
}

cargo build --release --manifest-path (Join-Path $PSScriptRoot "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "Build failed; nothing was installed." }

New-Item -ItemType Directory -Force $dir | Out-Null
try {
    Copy-Item $built $exe -Force
} catch {
    throw "Could not replace $exe`: close the MiniBoard settings window, then run this again."
}
Start-Process $exe
Write-Host "Installed and started $exe" -ForegroundColor Green
