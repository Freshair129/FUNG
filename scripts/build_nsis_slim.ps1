[CmdletBinding()]
param(
    # Model folders (under .venv-whisper\models) to leave out of the installer.
    # By default no speech model is bundled; the app downloads them on request.
    [string[]]$ExcludeModels = @('large-v3-turbo', 'openthai-edge'),
    # Build only the staged runtime copy and stop (no installer).
    [switch]$StageOnly
)

# Builds the NSIS installer without speech models.
#
# makensis is a 32-bit program. With the 1.6 GB large-v3-turbo model inside
# .venv-whisper (2.1 GB in total) it fails with "error mmapping datablock";
# the same installer script compiles when that one file is left out. The MSI
# build is not affected and keeps the full runtime.
#
# This script copies .venv-whisper to .venv-whisper-slim without the excluded
# model folders, then builds with src-tauri\tauri.nsis-slim.conf.json, which
# swaps the bundled runtime folder for the copy. The slim installer has no
# speech model: the user downloads OpenThai Edge or Whisper turbo in the app,
# and a feature that needs a missing model reports that it is missing.

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$runtime = Join-Path $repoRoot '.venv-whisper'
$slim = Join-Path $repoRoot '.venv-whisper-slim'

if (-not (Test-Path -LiteralPath $runtime)) {
    throw "Whisper runtime not found at $runtime. Stage it first."
}
$resolvedRepo = (Resolve-Path -LiteralPath $repoRoot).Path.TrimEnd('\')
if (Test-Path -LiteralPath $slim) {
    $resolvedSlim = (Resolve-Path -LiteralPath $slim).Path
    if (-not $resolvedSlim.StartsWith("$resolvedRepo\", [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to remove a folder outside the repository: $resolvedSlim"
    }
    Remove-Item -LiteralPath $resolvedSlim -Recurse -Force
}

# `powershell -File` hands a comma-separated list over as one string.
$excluded = @($ExcludeModels | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$excludeDirs = @($excluded | ForEach-Object { Join-Path $runtime "models\$_" })
$robocopyArgs = @($runtime, $slim, '/E', '/NFL', '/NDL', '/NJH', '/NJS', '/NP')

# Thousands of small files make the installer slow to unpack and scan, so the
# copy also leaves out what the app never loads: bytecode caches (Python writes
# them again on first use), library test suites, and files only used to compile
# or type-check a package. `testing` folders stay: they are public modules.
$excludeDirs += @('__pycache__', 'tests')
$robocopyArgs += '/XF'
$robocopyArgs += @('*.pyi', '*.pxd', '*.h', '*.c', '*.f', '*.f90', '*.lib', '*.pdb')
$robocopyArgs += '/XD'
$robocopyArgs += $excludeDirs
& robocopy @robocopyArgs | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy failed with code $LASTEXITCODE" }

$bytes = (Get-ChildItem -LiteralPath $slim -Recurse -File | Measure-Object Length -Sum).Sum
Write-Host ("Slim runtime staged at {0} ({1:N0} MB)" -f $slim, ($bytes / 1MB))
if ($StageOnly) { return }

Push-Location $repoRoot
try {
    & npm run tauri -- build --bundles nsis --config src-tauri/tauri.nsis-slim.conf.json
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed with code $LASTEXITCODE" }
}
finally {
    Pop-Location
}
