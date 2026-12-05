# Builds MiniBoard and installs it to %LOCALAPPDATA%\Programs\MiniBoard, then starts it.
# Run again after any change; a running copy is stopped first.
$ErrorActionPreference = "Stop"

$built = Join-Path $PSScriptRoot "target\release\miniboard.exe"
$dir   = Join-Path $env:LOCALAPPDATA "Programs\MiniBoard"
$exe   = Join-Path $dir "miniboard.exe"
# Earlier versions had the flasher as a program of its own; it is now in the settings window.
$oldFlasher = Join-Path $dir "miniboard-flasher.exe"

# Stop whichever copy is running, installed or built here, since Windows won't replace a
# running program. Any copy can tell the running one to quit.
$quitter = @($exe, $built) | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($quitter) {
    & $quitter quit 2>$null
    $deadline = (Get-Date).AddSeconds(10)
    while ((Get-Process miniboard -ErrorAction SilentlyContinue | Where-Object { $_.Path -in $exe, $built }) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 200
    }
}

cargo build --release --manifest-path (Join-Path $PSScriptRoot "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "Build failed; nothing was installed." }

New-Item -ItemType Directory -Force $dir | Out-Null
try {
    Copy-Item $built $exe -Force
    if (Test-Path $oldFlasher) { Remove-Item $oldFlasher -Force }
} catch {
    throw "Could not replace the installed files: close the MiniBoard settings window and the old firmware flasher, then run this again."
}
Start-Process $exe
Write-Host "Installed and started $exe" -ForegroundColor Green
