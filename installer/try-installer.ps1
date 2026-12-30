# Installs, starts and uninstalls MiniBoard, and checks that nothing stays behind. It deletes
# MiniBoard's settings, so it refuses to run on a PC that has MiniBoard.
#
# Usage: installer\try-installer.ps1 -Setup <MiniBoard-win-Setup.exe> -Version <1.0.0>
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = "Stop"

$folder = Join-Path $env:LOCALAPPDATA "Programs\MiniBoard"
$log = Join-Path $env:LOCALAPPDATA "MiniBoard\miniboard.log"
$windows = "HKCU:\Software\Microsoft\Windows\CurrentVersion"
$entry = "$windows\Uninstall\MiniBoard"

function Stop-Trying([string]$Message) {
    Write-Host $Message -ForegroundColor Red
    Get-Content (Join-Path $env:TEMP "MiniBoard-setup.log"), $log -Tail 40 -ErrorAction SilentlyContinue
    exit 1
}

# Everything MiniBoard has on a PC.
function Find-Traces {
    @(
        $folder
        (Join-Path $env:LOCALAPPDATA "MiniBoard")
        (Join-Path $env:APPDATA "MiniBoard")
        (Join-Path ([Environment]::GetFolderPath("Programs")) "MiniBoard.lnk")
        $entry
    ) | Where-Object { Test-Path -LiteralPath $_ }
    if (Get-ItemProperty "$windows\Run" -Name MiniBoard -ErrorAction SilentlyContinue) { "$windows\Run, value MiniBoard" }
    Get-Process miniboard -ErrorAction SilentlyContinue | ForEach-Object { "process $($_.Id), $($_.Path)" }
}

# Waits up to half a minute for something to be true.
function Wait-Until([scriptblock]$Condition) {
    foreach ($try in 1..60) {
        if (& $Condition) { return $true }
        Start-Sleep -Milliseconds 500
    }
    $false
}

function Invoke-Silently([string]$Program, [string[]]$Arguments) {
    $process = Start-Process $Program -ArgumentList $Arguments -PassThru
    # Reading the handle now keeps the exit code readable later.
    $null = $process.Handle
    if (-not $process.WaitForExit(180000)) {
        $process.Kill()
        Stop-Trying "$Program didn't end within three minutes."
    }
    if ($process.ExitCode -ne 0) { Stop-Trying "$Program ended with code $($process.ExitCode)." }
}

$traces = @(Find-Traces)
if ($traces) {
    Write-Host "MiniBoard is or was on this PC, so this check won't run. Found:" -ForegroundColor Red
    $traces
    exit 1
}

Invoke-Silently $Setup @("--silent")
$installed = (Get-ItemProperty $entry -ErrorAction SilentlyContinue).DisplayVersion
if ($installed -ne $Version) { Stop-Trying "Installed apps shows version '$installed', not $Version." }
$startup = (Get-ItemProperty "$windows\Run" -Name MiniBoard -ErrorAction SilentlyContinue).MiniBoard
if ($startup -ne "`"$folder\MiniBoard.exe`"") { Stop-Trying "MiniBoard doesn't start with Windows. Its entry: '$startup'." }
foreach ($file in "third-party-licenses.html", "installer-licenses.txt") {
    if (-not (Test-Path "$folder\current\$file")) { Stop-Trying "$file isn't installed." }
}
Write-Host "Installed"

Start-Process "$folder\MiniBoard.exe"
if (-not (Wait-Until { (Test-Path $log) -and (Select-String -Path $log -Pattern "info Started" -Quiet) })) {
    Stop-Trying "MiniBoard didn't start."
}
Start-Sleep 5
$processes = @(Get-Process miniboard -ErrorAction SilentlyContinue)
if ($processes.Count -ne 1) { Stop-Trying "$($processes.Count) MiniBoards are running, not one." }
if (Select-String -Path $log -Pattern "Crash" -Quiet) { Stop-Trying "MiniBoard crashed." }
Write-Host "Started, and still running"

# This also stops MiniBoard, as it does for a person who uninstalls it while it runs.
Invoke-Silently "$folder\Uninstall.exe" @("--silent", "--delete-data")
if (-not (Wait-Until { -not (Find-Traces) })) {
    Stop-Trying "Uninstalling left something behind: $((Find-Traces) -join '; ')"
}
Write-Host "Stopped and uninstalled, with nothing left behind" -ForegroundColor Green
