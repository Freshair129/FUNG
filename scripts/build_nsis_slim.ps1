[CmdletBinding()]
param(
    # Whisper model folders (under .venv-whisper\models) to leave out of the installer.
    [string[]]$ExcludeModels = @('large-v3-turbo'),
    # Build only the staged runtime copy and stop (no installer).
    [switch]$StageOnly
)

# Builds the NSIS installer without the large Whisper model(s).
#
# makensis is a 32-bit program. With the 1.6 GB large-v3-turbo model inside
# .venv-whisper (2.1 GB in total) it fails with "error mmapping datablock";
# the same installer script compiles when that one file is left out. The MSI
# build is not affected and keeps the full runtime.
#
# This script copies .venv-whisper to .venv-whisper-slim without the excluded
# model folders, then builds with src-tauri\tauri.nsis-slim.conf.json, which
# swaps the bundled runtime folder for the copy. The slim installer has no
# Whisper turbo model: Thai live meetings use OpenThai Edge when it is staged,
# and any feature that needs the excluded model reports that it is missing.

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

$excludeDirs = @($ExcludeModels | ForEach-Object { Join-Path $runtime "models\$_" })
$robocopyArgs = @($runtime, $slim, '/E', '/NFL', '/NDL', '/NJH', '/NJS', '/NP')
if ($excludeDirs.Count -gt 0) { $robocopyArgs += '/XD'; $robocopyArgs += $excludeDirs }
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
