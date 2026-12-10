#Requires -Version 7.4
param(
    [Parameter(Mandatory)][string[]]$ProfileDirectory,
    [Parameter(Mandatory)][string]$MergedProfile,
    [string]$RepoRoot = (Join-Path $PSScriptRoot '../..'),
    [string]$ClangCl = 'clang-cl.exe',
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path -LiteralPath $RepoRoot).Path
$files = @(foreach ($dir in $ProfileDirectory) {
    Get-ChildItem -LiteralPath $dir -Filter '*.profraw' -File | Where-Object Length -gt 0
})
if (!$files) { throw 'No nonempty LLVM profiles found.' }
$output = [IO.Path]::GetFullPath($MergedProfile)
if (Test-Path -LiteralPath $output) { throw 'Choose a new merged profile path.' }
Push-Location -LiteralPath $RepoRoot
try {
    $sysroot = & rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the selected Rust toolchain.' }
    $profdata = Join-Path $sysroot 'lib/rustlib/x86_64-pc-windows-msvc/bin/llvm-profdata.exe'
    if (!(Test-Path -LiteralPath $profdata -PathType Leaf)) { throw 'Install llvm-tools for the pinned Rust toolchain.' }
    & $profdata merge --failure-mode=any -o $output @($files.FullName)
    if ($LASTEXITCODE -ne 0) { throw 'llvm-profdata could not merge the supplied profiles.' }
    & "$PSScriptRoot/Build-Zen3.ps1" -Mode ProfileUse -RepoRoot $RepoRoot -ClangCl $ClangCl -Offline:$Offline -ProfileData $output
} finally {
    Pop-Location
}
