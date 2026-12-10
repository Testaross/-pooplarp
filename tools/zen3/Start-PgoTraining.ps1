#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName = 'Start')]
param(
    [Parameter(Mandatory)][string]$ProfileDirectory,
    [Parameter(Mandatory, ParameterSetName = 'Start')][string]$InstallRoot,
    [Parameter(ParameterSetName = 'Start')][string]$TrainingExecutable,
    [Parameter(ParameterSetName = 'Start')][ValidateRange(0, 14400)][int]$DurationSeconds = 0,
    [Parameter(ParameterSetName = 'Start')][string[]]$TitleArguments = @('-skipToIIS'),
    [Parameter(ParameterSetName = 'Stop')][switch]$Stop
)
$ErrorActionPreference = 'Stop'
$profile = [IO.Path]::GetFullPath($ProfileDirectory)
$stopFile = Join-Path $profile 'stop.requested'
if ($Stop) {
    if (!(Test-Path -LiteralPath (Join-Path $profile 'training.pid') -PathType Leaf)) { throw 'No training session at this path.' }
    New-Item -ItemType File -Path $stopFile -Force | Out-Null
    return
}

$root = (Resolve-Path -LiteralPath $InstallRoot).Path
if (!$TrainingExecutable) { $TrainingExecutable = Join-Path $root 'bin/larp-pgo-training.exe' }
$exe = (Resolve-Path -LiteralPath $TrainingExecutable).Path
if ((Split-Path -Parent $exe) -ne (Join-Path $root 'bin')) { throw 'Place the training executable beside larp.exe so it can find the runtime dependencies.' }
if (Get-Process larp,larp-pgo-training -ErrorAction SilentlyContinue) { throw 'Close the existing game before collecting a profile.' }
$gameDir = (Get-Content -LiteralPath (Join-Path $root 'game-dir.txt') -TotalCount 1).Trim()
$game = (Resolve-Path -LiteralPath (Join-Path $gameDir 'game_scarlett_master.exe')).Path
if (Test-Path -LiteralPath $profile) { throw 'Choose a new profile directory for each run.' }
New-Item -ItemType Directory -Path $profile | Out-Null

$start = [Diagnostics.ProcessStartInfo]::new($exe)
$start.WorkingDirectory = $root
$start.UseShellExecute = $false
$start.Environment['LLVM_PROFILE_FILE'] = Join-Path $profile 'larp-%p-%m.profraw'
$start.Environment['LARP_PGO_STOP_FILE'] = $stopFile
$start.Environment['LARP_CACHE_DIR'] = Join-Path $root 'cache'
$start.Environment['LARP_DATA_DIR'] = Join-Path $root 'data'
foreach ($arg in (@('run', $game, '--execute', '--console', 'series-x', '--') + $TitleArguments)) {
    $start.ArgumentList.Add($arg)
}
$process = [Diagnostics.Process]::Start($start)
Set-Content -LiteralPath (Join-Path $profile 'training.pid') -Value $process.Id
Write-Host "Training PID $($process.Id). To stop cleanly, run this script again with -Stop -ProfileDirectory '$profile'."
if ($DurationSeconds -gt 0 -and !$process.WaitForExit($DurationSeconds * 1000)) {
    New-Item -ItemType File -Path $stopFile -Force | Out-Null
    if (!$process.WaitForExit(60000)) { throw 'The game is still shutting down. Leave it open to allow the LLVM profile to flush.' }
} else {
    $process.WaitForExit()
}
if ($process.ExitCode -ne 0) { throw "Training process exited with code $($process.ExitCode)." }
$files = @(Get-ChildItem -LiteralPath $profile -Filter '*.profraw' -File | Where-Object Length -gt 0)
if (!$files) { throw 'The process exited without a usable LLVM profile.' }
$files
