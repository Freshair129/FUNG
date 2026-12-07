[CmdletBinding()]
param(
    # Folder that holds the model files (the publisher's "onnx" folder). Nothing is downloaded.
    [Parameter(Mandatory = $true)]
    [string]$Source,
    # Folder that holds the model's LICENSE and NOTICE (defaults to the parent of -Source).
    [string]$LicenseDir,
    [switch]$Clean
)

# Stages the OpenThai Edge ASR model into the shared Whisper runtime so that
# FUNG_WHISPER_MODEL_PROFILE=openthai-edge finds it at .venv-whisper\models\openthai-edge.
# The runtime already has numpy and onnxruntime (installed with faster-whisper),
# so no packages are added. The model is licensed under the OpenThai Community
# License 1.0: LICENSE and NOTICE are copied next to it and must ship with it.

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$runtime = Join-Path $repoRoot '.venv-whisper'
$modelDir = Join-Path $runtime 'models\openthai-edge'
$required = @('encoder.onnx', 'decoder_joint.onnx', 'frontend.npz', 'meta.json', 'tokenizer.model')

if ($Clean) {
    if (Test-Path -LiteralPath $modelDir) {
        $resolvedRepo = (Resolve-Path -LiteralPath $repoRoot).Path.TrimEnd('\')
        $resolved = (Resolve-Path -LiteralPath $modelDir).Path
        if (-not $resolved.StartsWith("$resolvedRepo\", [System.StringComparison]::OrdinalIgnoreCase)) {
            throw "Refusing to remove a model folder outside the repository: $resolved"
        }
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
    Write-Host 'Removed staged OpenThai Edge model.'
    exit 0
}

if (-not (Test-Path -LiteralPath $runtime -PathType Container)) {
    throw "The Whisper runtime is not staged at $runtime. Run scripts/stage_whisper_runtime.ps1 first."
}
if (-not $LicenseDir) { $LicenseDir = Split-Path -Parent (Resolve-Path -LiteralPath $Source).Path }
foreach ($name in $required) {
    if (-not (Test-Path -LiteralPath (Join-Path $Source $name) -PathType Leaf)) {
        throw "Model file missing in ${Source}: $name"
    }
}
foreach ($name in @('LICENSE', 'NOTICE')) {
    if (-not (Test-Path -LiteralPath (Join-Path $LicenseDir $name) -PathType Leaf)) {
        throw "$name is required (OpenThai Community License) but was not found in $LicenseDir"
    }
}

New-Item -ItemType Directory -Path $modelDir -Force | Out-Null
$manifest = [ordered]@{}
foreach ($name in $required) {
    Copy-Item -LiteralPath (Join-Path $Source $name) -Destination (Join-Path $modelDir $name) -Force
    $manifest[$name] = (Get-FileHash -LiteralPath (Join-Path $modelDir $name) -Algorithm SHA256).Hash.ToLowerInvariant()
}
foreach ($name in @('LICENSE', 'NOTICE')) {
    Copy-Item -LiteralPath (Join-Path $LicenseDir $name) -Destination (Join-Path $modelDir $name) -Force
}
[System.IO.File]::WriteAllText((Join-Path $modelDir 'SHA256.json'), ($manifest | ConvertTo-Json), (New-Object System.Text.UTF8Encoding($false)))
Write-Host "Staged OpenThai Edge at $modelDir"
