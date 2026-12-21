<#
.SYNOPSIS
    Prepares a Windows machine to run HomeDeck Server: picks the machine profile, writes
    deploy\.env, creates the data and secrets folders and the internal secrets.

.DESCRIPTION
    Starts nothing and downloads nothing. Safe to run again: an existing .env, configuration
    file or secret is kept unless -Force is given (and a secret is never overwritten).

    Machine profiles (deploy\machines\):
      nvidia  an NVIDIA card: speech on the card, a local model through Ollama
      cpu     no NVIDIA card: speech on the processor, models through the cloud APIs only
      light   a machine short of memory: cpu, without pictures and documents (vision), smaller
              memory limits; chosen by -Machine light, and offered when auto finds under 12 GB

.PARAMETER Machine
    auto (default: an NVIDIA card answering nvidia-smi means nvidia, else cpu; under 12 GB of
    memory a question offers light), nvidia, cpu or light.

.PARAMETER DataDir
    The data folder (spec §5.1). Default: D:\homedeck-data if D: exists, else C:\homedeck-data.

.PARAMETER SecretsDir
    One file per secret, readable only by the current user. Default: C:\homedeck\secrets.

.PARAMETER Force
    Rewrite deploy\.env even if it exists.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File server\deploy\setup.ps1
#>
[CmdletBinding()]
param(
    [ValidateSet('auto', 'nvidia', 'cpu', 'light')] [string] $Machine = 'auto',
    [string] $DataDir = '',
    [string] $SecretsDir = 'C:\homedeck\secrets',
    [switch] $Force
)

$ErrorActionPreference = 'Stop'
$deploy = $PSScriptRoot

function Find-Gpu {
    $smi = Get-Command nvidia-smi -ErrorAction SilentlyContinue
    if (-not $smi) { return $null }
    # Windows PowerShell turns a program's redirected stderr into an error that 'Stop' throws.
    $ErrorActionPreference = 'Continue'
    $line = & $smi.Source --query-gpu=name,memory.total --format=csv,noheader,nounits 2>$null |
        Select-Object -First 1
    if ($LASTEXITCODE -ne 0 -or -not $line) { return $null }
    $parts = $line -split ','
    [pscustomobject]@{ Name = $parts[0].Trim(); MemoryMb = [int]$parts[-1].Trim() }
}

function Read-EnvFile([string] $Path) {
    $values = [ordered]@{}
    foreach ($line in Get-Content -LiteralPath $Path -Encoding UTF8) {
        if ($line -match '^\s*([A-Z0-9_]+)=(.*)$') { $values[$Matches[1]] = $Matches[2] }
    }
    $values
}

function Set-EnvValue([string[]] $Lines, [string] $Key, [string] $Value) {
    $found = $false
    $out = foreach ($line in $Lines) {
        if ($line -match "^\s*$Key=") { $found = $true; "$Key=$Value" } else { $line }
    }
    if (-not $found) { $out = @($out) + "$Key=$Value" }
    , $out
}

function New-Secret {
    $bytes = New-Object byte[] 32
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    -join ($bytes | ForEach-Object { $_.ToString('x2') })
}

# --- The machine -------------------------------------------------------------------------
$gpu = Find-Gpu
$memoryGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
if ($Machine -eq 'auto') { $Machine = if ($gpu) { 'nvidia' } else { 'cpu' } }
if ($Machine -eq 'cpu' -and $memoryGb -lt 12 -and [Environment]::UserInteractive) {
    Write-Host "This machine has $memoryGb GB of memory. The light profile switches off pictures and"
    Write-Host 'documents (they are marked skipped, with the reason) and lowers every memory limit.'
    $answer = Read-Host 'Use the light profile? [y/N]'
    if ($answer -match '^(y|yes)$') { $Machine = 'light' }
}
$threads = [Environment]::ProcessorCount
Write-Host "Machine: $Machine profile; $threads threads, $memoryGb GB of memory" -NoNewline
if ($gpu) { Write-Host "; $($gpu.Name), $($gpu.MemoryMb) MB" } else { Write-Host '; no NVIDIA card' }
if ($Machine -eq 'nvidia' -and -not $gpu) {
    Write-Warning 'The nvidia profile was asked for, but nvidia-smi does not answer on this machine.'
}

# --- Folders -----------------------------------------------------------------------------
if (-not $DataDir) { $DataDir = if (Test-Path 'D:\') { 'D:\homedeck-data' } else { 'C:\homedeck-data' } }
$guard = (Get-Content -LiteralPath (Join-Path $deploy 'config\telegram.json.example') -Raw -Encoding UTF8 | ConvertFrom-Json).disk
$freeGb = try { [math]::Floor((New-Object System.IO.DriveInfo([System.IO.Path]::GetPathRoot($DataDir))).AvailableFreeSpace / 1GB) } catch { $null }
if ($null -ne $freeGb -and $freeGb -lt $guard.high_watermark_gb + 5) {
    Write-Warning "Only $freeGb GB are free on the disk of $DataDir. Below $($guard.low_watermark_gb) GB the collector deletes the oldest archive files (all but the newest $($guard.protect_recent_days) days). Choose another disk with -DataDir, or lower both watermarks in $DataDir\config\telegram.json before the first start."
}
foreach ($sub in 'archive', 'config', 'exports\digests', 'backups\postgres', 'models') {
    New-Item -ItemType Directory -Force -Path (Join-Path $DataDir $sub) | Out-Null
}
foreach ($example in Get-ChildItem -Path (Join-Path $deploy 'config') -Filter '*.example') {
    $target = Join-Path (Join-Path $DataDir 'config') ($example.Name -replace '\.example$', '')
    if (-not (Test-Path $target)) { Copy-Item $example.FullName $target; Write-Host "Written: $target" }
}

# --- Secrets -----------------------------------------------------------------------------
New-Item -ItemType Directory -Force -Path $SecretsDir | Out-Null
& icacls $SecretsDir /inheritance:r /grant:r "${env:USERNAME}:(OI)(CI)F" | Out-Null
$generated = 'pg_password', 'nats_password', 'nats_linker_password', 'internal_token', 'mcp_token', 'litellm_key'
$yours = 'tg_api_id', 'tg_api_hash', 'bot_token', 'gemini_api_key', 'groq_api_key', 'openrouter_api_key', 'mistral_api_key'
foreach ($name in $generated) {
    $file = Join-Path $SecretsDir "$name.txt"
    if (-not (Test-Path $file)) { [IO.File]::WriteAllText($file, (New-Secret)) }
}
$missing = foreach ($name in $yours) {
    $file = Join-Path $SecretsDir "$name.txt"
    if (-not (Test-Path $file)) { [IO.File]::WriteAllText($file, '') }
    if ((Get-Item $file).Length -eq 0) { "$name.txt" }
}

# --- deploy\.env -------------------------------------------------------------------------
$envFile = Join-Path $deploy '.env'
if ((Test-Path $envFile) -and -not $Force) {
    Write-Host "Kept: $envFile (run with -Force to write it again)"
} else {
    $lines = Get-Content -LiteralPath (Join-Path $deploy '.env.example') -Encoding UTF8
    $lines = Set-EnvValue $lines 'HOMEDECK_DATA' ($DataDir -replace '\\', '/')
    $lines = Set-EnvValue $lines 'HOMEDECK_SECRETS' ($SecretsDir -replace '\\', '/')
    $machineValues = Read-EnvFile (Join-Path $deploy "machines\$Machine.env")
    if (Test-Path -LiteralPath (Join-Path $deploy 'compose.storage.yaml')) {
        $machineValues['COMPOSE_FILE'] = "$($machineValues['COMPOSE_FILE']);compose.storage.yaml"
    }
    foreach ($key in $machineValues.Keys) { $lines = Set-EnvValue $lines $key $machineValues[$key] }
    [IO.File]::WriteAllLines($envFile, [string[]] $lines)
    Write-Host "Written: $envFile ($Machine profile)"
}

# --- What is left for the owner ----------------------------------------------------------
Write-Host ''
Write-Host 'Left to you:'
if ($missing) { Write-Host "  - fill these files in ${SecretsDir}: $($missing -join ', ') (an unused provider may stay empty)" }
Write-Host "  - set owner.telegram_ids in $DataDir\config\server.toml, and TAILSCALE_IP in $envFile"
Write-Host "  - put the speech models in $DataDir\models (Hugging Face):"
Write-Host '      ggerganov/whisper.cpp        ggml-large-v3-turbo-q5_0.bin'
Write-Host '      cstr/gigaam-multilingual-v2-GGUF  gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf'
Write-Host '      ggml-org/whisper-vad         ggml-silero-v6.2.0.bin'
Write-Host '  - before the first start, the search model (BAAI/bge-m3, about 2.3 GB):'
Write-Host '      docker compose --profile setup run --rm models'
if ($Machine -eq 'nvidia') {
    Write-Host '  - after the first start: docker compose exec ollama ollama pull qwen3-vl:4b'
}
Write-Host "  - then, in ${deploy}: docker compose up -d --build"
