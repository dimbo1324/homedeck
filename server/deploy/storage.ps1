<#
.SYNOPSIS
    Storage in parts (docs/storage-parts.md): adds, detaches and attaches the disks the system
    writes to, and keeps the Docker mounts in step with the registry.

.DESCRIPTION
    The registry is config\storage.toml in the data folder; this script writes it only here and
    through the control API's switch. It shows every path it will create and asks before
    changing anything (-Yes skips the question). Windows PowerShell 5.1 runs it.

    add -Path E:\homedeck-part-2
        Checks the folder (new or empty, another disk than the data folder, free space),
        creates archive\, backups\, exports\ and part.json (state "empty"), adds the part to
        the registry as attached but not active, writes compose.storage.yaml, adds it to
        COMPOSE_FILE in .env and runs `docker compose up -d`. Then switch with
        `docker compose exec control-api hdctl storage switch <n>`.

    detach -Number 2
        Refuses a part that is active for anything, and part 1: the settings, the secrets and
        the registry itself live on its disk, so nothing runs without it. Marks it not attached, rewrites
        compose.storage.yaml without it and recreates the containers.

    attach -Number 2 -Path F:\homedeck-part-2
        Brings a detached part back, also under another drive letter, after checking that the
        folder is that part of this installation.

    refresh
        After a disk was pulled out without detach (the containers do not start then):
        rewrites compose.storage.yaml with the parts whose folder is there, and starts all.

    The database: on Windows it cannot continue on a second disk by itself; see "The database"
    in docs/storage-parts.md (Docker Desktop moves its disk image as a whole).

.PARAMETER Action
    add, detach, attach or refresh.

.PARAMETER Path
    The part's folder (add, attach).

.PARAMETER Number
    The part's number (detach, attach).

.PARAMETER Yes
    Do not ask.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File server\deploy\storage.ps1 add -Path E:\homedeck-part-2
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateSet('add', 'detach', 'attach', 'refresh')] [string] $Action,
    [string] $Path = '',
    [int] $Number = 0,
    [switch] $Yes
)

$ErrorActionPreference = 'Stop'
$deploy = $PSScriptRoot
$envFile = Join-Path $deploy '.env'
$composeFile = 'compose.storage.yaml'
$composePath = Join-Path $deploy $composeFile
$utf8 = New-Object System.Text.UTF8Encoding($false)
$minimumFreeBytes = 1GB
$writers = @('collector', 'control-api')
$readers = @('indexer', 'transcriber', 'vision')
$allServices = $writers + $readers

function Read-EnvFile {
    param([string] $File)
    $values = @{}
    if (-not (Test-Path -LiteralPath $File)) { return $values }
    foreach ($line in Get-Content -LiteralPath $File -Encoding UTF8) {
        if ($line -match '^\s*([A-Za-z0-9_]+)=(.*)$') { $values[$Matches[1]] = $Matches[2] }
    }
    $values
}

function Get-DataDir {
    $values = Read-EnvFile $envFile
    $data = $values['HOMEDECK_DATA']
    if (-not $data) { throw "HOMEDECK_DATA is not set in $envFile; run setup.ps1 first." }
    ($data -replace '/', '\')
}

function Format-Moment {
    (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", [System.Globalization.CultureInfo]::InvariantCulture)
}

function New-Registry {
    param([string] $DataDir)
    @{
        installation = [guid]::NewGuid().ToString('N')
        active       = [ordered]@{ archive = 1; backups = 1; exports = 1 }
        parts        = @(
            [ordered]@{ number = 1; host_path = ($DataDir -replace '\\', '/'); opened_at = (Format-Moment); attached = $true }
        )
    }
}

function Read-Registry {
    param([string] $File, [string] $DataDir)
    if (-not (Test-Path -LiteralPath $File)) { return (New-Registry $DataDir) }
    $registry = @{ installation = ''; active = [ordered]@{}; parts = @() }
    $section = ''
    $current = $null
    foreach ($raw in Get-Content -LiteralPath $File -Encoding UTF8) {
        $line = $raw.Trim().TrimStart([char]0xFEFF)
        if ($line -eq '' -or $line.StartsWith('#')) { continue }
        if ($line -eq '[active]') { $section = 'active'; continue }
        if ($line -eq '[[part]]') {
            $section = 'part'
            $current = [ordered]@{ number = 0; host_path = ''; opened_at = ''; attached = $false }
            $registry.parts += , $current
            continue
        }
        if ($line -notmatch '^([a-z_]+)\s*=\s*(.+)$') { throw "$File is not a registry this script can read: $line" }
        $key = $Matches[1]
        $value = $Matches[2].Trim()
        if ($value -match '^"(.*)"$') {
            $value = $Matches[1] -replace '\\\\', '\' -replace '\\"', '"'
        } elseif ($value -eq 'true') { $value = $true } elseif ($value -eq 'false') { $value = $false } else { $value = [int] $value }
        if ($section -eq 'active') { $registry.active[$key] = $value }
        elseif ($section -eq 'part') { $current[$key] = $value }
        else { $registry[$key] = $value }
    }
    if ($registry.parts.Count -eq 0) { throw "$File lists no part; refusing to guess." }
    $registry
}

function Format-Toml {
    param([string] $Text)
    '"' + ($Text -replace '\\', '\\' -replace '"', '\"') + '"'
}

function Format-Registry {
    param($Registry)
    $lines = @("installation = $(Format-Toml $Registry.installation)", '', '[active]')
    foreach ($kind in 'archive', 'backups', 'exports') { $lines += "$kind = $($Registry.active[$kind])" }
    foreach ($part in ($Registry.parts | Sort-Object { $_.number })) {
        $lines += ''
        $lines += '[[part]]'
        $lines += "number = $($part.number)"
        $lines += "host_path = $(Format-Toml $part.host_path)"
        $lines += "opened_at = $(Format-Toml $part.opened_at)"
        $lines += "attached = $(if ($part.attached) { 'true' } else { 'false' })"
    }
    ($lines -join "`n") + "`n"
}

function Write-Atomic {
    param([string] $File, [string] $Text)
    $temp = "$File.$([guid]::NewGuid().ToString('N')).tmp"
    [System.IO.File]::WriteAllText($temp, $Text, $utf8)
    if (Test-Path -LiteralPath $File) { Move-Item -LiteralPath $temp -Destination $File -Force } else { Move-Item -LiteralPath $temp -Destination $File }
}

function Format-HostPath {
    param([string] $Folder)
    $clean = $Folder -replace '\\', '/'
    if ($clean -match '^[A-Za-z]:/+$') { return $clean.Substring(0, 3) }
    $clean.TrimEnd('/')
}

function Get-RegistryText {
    if (Test-Path -LiteralPath $registryFile) { [System.IO.File]::ReadAllText($registryFile) } else { '' }
}

function Find-Part {
    param($Registry, [int] $Wanted)
    foreach ($part in $Registry.parts) { if ($part.number -eq $Wanted) { return $part } }
    $null
}

# Docker creates an empty folder in place of a missing one, so the folder alone proves nothing.
function Test-PartPresent {
    param($Part)
    Test-Path -LiteralPath (($Part.host_path -replace '/', '\') + '\part.json')
}

function Format-ComposeOverride {
    param($Registry)
    $mounted = @($Registry.parts | Where-Object { $_.number -ne 1 -and $_.attached -and (Test-PartPresent $_) })
    $lines = @('# Written by deploy\storage.ps1 from config\storage.toml. Do not edit by hand.', 'services:')
    foreach ($service in $allServices) {
        $lines += "  ${service}:"
        $lines += '    environment:'
        $lines += '      HOMEDECK_PARTS_DIR: /data/parts'
        if ($mounted.Count -gt 0) {
            $lines += '    volumes:'
            foreach ($part in $mounted) {
                $mode = if ($writers -contains $service) { '' } else { ':ro' }
                $source = (Format-HostPath $part.host_path) -replace '\$', '$$$$'
                $lines += "      - `"${source}:/data/parts/$($part.number)$mode`""
            }
        }
    }
    ($lines -join "`n") + "`n"
}

function Set-ComposeFileList {
    $lines = @()
    if (Test-Path -LiteralPath $envFile) { $lines = @(Get-Content -LiteralPath $envFile -Encoding UTF8) }
    $found = $false
    $out = foreach ($line in $lines) {
        if ($line -match '^\s*COMPOSE_FILE=(.*)$') {
            $found = $true
            $files = @($Matches[1] -split ';' | Where-Object { $_ })
            if ($files -notcontains $composeFile) { $files += $composeFile }
            "COMPOSE_FILE=$($files -join ';')"
        } else { $line }
    }
    if (-not $found) { $out = @($out) + "COMPOSE_FILE=compose.yaml;$composeFile" }
    [System.IO.File]::WriteAllLines($envFile, [string[]] $out, $utf8)
}

function Invoke-Compose {
    param([string[]] $Arguments)
    Push-Location $deploy
    try {
        & docker compose @Arguments
        if ($LASTEXITCODE -ne 0) {
            throw "docker compose $($Arguments -join ' ') failed (exit code $LASTEXITCODE). The registry and $composeFile are already written: fix what Docker says above, then run storage.ps1 refresh."
        }
    } finally { Pop-Location }
}

function Test-Docker {
    if (-not (Get-Command docker -ErrorAction SilentlyContinue)) { throw 'Docker is not installed or not on PATH.' }
    # Windows PowerShell turns a program's redirected stderr into an error that 'Stop' throws.
    $ErrorActionPreference = 'Continue'
    & docker version --format '{{.Server.Version}}' 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Docker does not answer; start Docker Desktop first.' }
}

function Confirm-Plan {
    param([string[]] $Lines)
    Write-Host 'This will be done:'
    foreach ($line in $Lines) { Write-Host "  $line" }
    if ($Yes) { return }
    $answer = Read-Host 'Go on? [y/N]'
    if ($answer -notmatch '^(y|yes)$') { throw 'Cancelled, nothing was changed.' }
    if ((Get-RegistryText) -cne $registryText) { throw "$registryFile was changed while the question waited; nothing was changed here. Run the command again." }
}

function Test-NewFolder {
    param([string] $Folder)
    if (-not [System.IO.Path]::IsPathRooted($Folder)) { throw "-Path must be an absolute path: $Folder" }
    if ($Folder.StartsWith('\\')) { throw 'A network share cannot be mounted into the containers reliably; use a local disk.' }
    if (Test-Path -LiteralPath $Folder) {
        if (-not (Test-Path -LiteralPath $Folder -PathType Container)) { throw "$Folder is a file." }
        if (@(Get-ChildItem -LiteralPath $Folder -Force).Count -gt 0) { throw "$Folder is not empty; a part starts in an empty folder." }
    }
}

function Get-FreeBytes {
    param([string] $Root)
    try { (New-Object System.IO.DriveInfo($Root)).AvailableFreeSpace } catch { -1 }
}

function New-PartMeta {
    param([int] $Wanted, [string] $Installation)
    $meta = [ordered]@{
        number       = $Wanted
        installation = $Installation
        opened_at    = (Format-Moment)
        sealed_at    = $null
        archive      = 'empty'
        chats        = [ordered]@{}
    }
    ($meta | ConvertTo-Json -Depth 4) + "`n"
}

$dataDir = Get-DataDir
$registryFile = Join-Path (Join-Path $dataDir 'config') 'storage.toml'
$registryText = Get-RegistryText
$registry = Read-Registry $registryFile $dataDir
if ($Path) { $Path = (Format-HostPath $Path) -replace '/', '\' }

switch ($Action) {
    'add' {
        if (-not $Path) { throw 'add needs -Path <folder>.' }
        Test-NewFolder $Path
        $new = [int] (($registry.parts | ForEach-Object { $_.number } | Measure-Object -Maximum).Maximum) + 1
        $activeRoot = [System.IO.Path]::GetPathRoot($dataDir)
        $newRoot = [System.IO.Path]::GetPathRoot($Path)
        $free = Get-FreeBytes $newRoot
        if ($free -ge 0 -and $free -lt $minimumFreeBytes) {
            throw "Only $([math]::Round($free / 1MB)) MB are free on $newRoot; at least 1 GB is needed."
        }
        if ($activeRoot -eq $newRoot) {
            Write-Warning 'This is the same disk as the data folder: a second part there does not add space.'
        }
        Test-Docker
        Confirm-Plan @(
            "create $Path\archive, $Path\backups, $Path\exports",
            "write $Path\part.json (part $new, state empty)",
            "write $registryFile (part $new attached, not active yet)",
            "write $composePath and add it to COMPOSE_FILE in $envFile",
            "run docker compose up -d in $deploy (containers are recreated; collection pauses for about a minute)"
        )
        foreach ($sub in 'archive', 'backups', 'exports') { New-Item -ItemType Directory -Force -Path (Join-Path $Path $sub) | Out-Null }
        Write-Atomic (Join-Path $Path 'part.json') (New-PartMeta $new $registry.installation)
        $registry.parts += , ([ordered]@{ number = $new; host_path = (Format-HostPath $Path); opened_at = (Format-Moment); attached = $true })
        Write-Atomic $registryFile (Format-Registry $registry)
        Write-Atomic $composePath (Format-ComposeOverride $registry)
        Set-ComposeFileList
        Invoke-Compose @('up', '-d')
        Write-Host "Part $new is attached. Write to it from now on with:"
        Write-Host "  docker compose exec control-api hdctl storage switch $new"
    }
    'detach' {
        if ($Number -le 0) { throw 'detach needs -Number <part>.' }
        if ($Number -eq 1) { throw "Part 1 cannot be detached: the settings and the registry are on its disk ($dataDir)." }
        if (-not (Find-Part $registry $Number)) { throw "Part $Number is not in the registry." }
        foreach ($kind in 'archive', 'backups', 'exports') {
            if ($registry.active[$kind] -eq $Number) { throw "Part $Number is active for $kind and cannot be detached; switch to another part first." }
        }
        Test-Docker
        Confirm-Plan @(
            "mark part $Number not attached in $registryFile",
            "rewrite $composePath without it",
            'run docker compose up -d (containers are recreated; search, answers and digests go on)'
        )
        (Find-Part $registry $Number).attached = $false
        Write-Atomic $registryFile (Format-Registry $registry)
        Write-Atomic $composePath (Format-ComposeOverride $registry)
        Invoke-Compose @('up', '-d')
        Write-Host "Part $Number is detached; its folder can be unplugged. Bring it back with: storage.ps1 attach -Number $Number -Path <folder>"
    }
    'attach' {
        if ($Number -le 0 -or -not $Path) { throw 'attach needs -Number <part> and -Path <folder>.' }
        $part = Find-Part $registry $Number
        if (-not $part) { throw "Part $Number is not in the registry." }
        $markerFile = Join-Path $Path 'part.json'
        if (-not (Test-Path -LiteralPath $markerFile)) { throw "$markerFile is not there: this is not a part folder." }
        $marker = Get-Content -LiteralPath $markerFile -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($marker.number -ne $Number) { throw "$markerFile says part $($marker.number), not $Number." }
        if ($registry.installation -and $marker.installation -ne $registry.installation) {
            throw "$markerFile belongs to another installation; it is not attached."
        }
        Test-Docker
        Confirm-Plan @(
            "set part $Number to $Path and attached in $registryFile",
            "rewrite $composePath with it",
            'run docker compose up -d (containers are recreated)'
        )
        $part.host_path = Format-HostPath $Path
        $part.attached = $true
        Write-Atomic $registryFile (Format-Registry $registry)
        Write-Atomic $composePath (Format-ComposeOverride $registry)
        Set-ComposeFileList
        Invoke-Compose @('up', '-d')
        Write-Host "Part $Number is attached again."
    }
    'refresh' {
        $missing = @($registry.parts | Where-Object { $_.number -ne 1 -and $_.attached -and -not (Test-PartPresent $_) })
        Test-Docker
        $plan = @("rewrite $composePath with the parts whose folder is there", 'run docker compose up -d')
        foreach ($part in $missing) { $plan += "leave part $($part.number) ($($part.host_path)) out: its folder is not there (the registry keeps it attached)" }
        Confirm-Plan $plan
        Write-Atomic $composePath (Format-ComposeOverride $registry)
        Set-ComposeFileList
        Invoke-Compose @('up', '-d')
        foreach ($part in $missing) { Write-Warning "Part $($part.number) is not there: what needs its files waits until it is back. Run refresh again after plugging it in." }
    }
}
