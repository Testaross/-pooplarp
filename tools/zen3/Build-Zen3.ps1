#Requires -Version 7.4
param(
    [ValidateSet('Release', 'Training', 'ProfileUse')][string]$Mode = 'Release',
    [string]$ProfileData,
    [string]$RepoRoot = (Join-Path $PSScriptRoot '../..'),
    [string]$ClangCl = 'clang-cl.exe',
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path -LiteralPath $RepoRoot).Path
$compiler = (Get-Command $ClangCl -CommandType Application -ErrorAction Stop).Source
$target = 'x86_64-pc-windows-msvc'
$buildDir = Join-Path $RepoRoot "target/zen3-$($Mode.ToLowerInvariant())"
$features = 'zen3-defaults'
if ($Mode -eq 'Training') {
    $features += ',pgo-gen'
} elseif ($Mode -eq 'ProfileUse') {
    if (!$ProfileData) { throw 'Supply a merged LLVM profile with -ProfileData.' }
}

# Cargo's encoded flags preserve individual arguments even when a path has spaces.
$rustArgs = @('-C', 'target-cpu=znver3', '-C', 'target-feature=+avx2,+fma,+bmi2')
if ($Mode -eq 'Training') { $rustArgs += "-Cprofile-generate=$buildDir" }
if ($Mode -eq 'ProfileUse') { $rustArgs += "-Cprofile-use=$((Resolve-Path -LiteralPath $ProfileData).Path)" }
$settings = @{
    CARGO_ENCODED_RUSTFLAGS = ($rustArgs -join [char]31)
    CARGO_TARGET_DIR = $buildDir
    CC_x86_64_pc_windows_msvc = $compiler
    CXX_x86_64_pc_windows_msvc = $compiler
    CFLAGS_x86_64_pc_windows_msvc = '/O2 /clang:-march=znver3'
    CXXFLAGS_x86_64_pc_windows_msvc = '/O2 /clang:-march=znver3'
}
$previous = @{}
foreach ($name in $settings.Keys) {
    $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    [Environment]::SetEnvironmentVariable($name, $settings[$name], 'Process')
}
Push-Location -LiteralPath $RepoRoot
try {
    $cargoArgs = @('build', '--locked', '--target', $target, '--profile', 'zen3', '-p', 'larp', '--features', $features)
    if ($Offline) { $cargoArgs += '--offline' }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed ($LASTEXITCODE)." }
    $output = Join-Path $buildDir "$target/zen3"
    foreach ($name in 'larp.exe', 'larp.pdb') {
        if (!(Test-Path -LiteralPath (Join-Path $output $name) -PathType Leaf)) { throw "Build did not produce $name." }
    }
    Write-Output $output
} finally {
    Pop-Location
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
    }
}
