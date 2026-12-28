<#
.SYNOPSIS
    Tests Same Hands in a disposable Windows Sandbox: install, keyboard behaviour and every way back
    to a normal keyboard, without touching this PC.

.DESCRIPTION
    Host side of the kit in qa\sandbox (see README.md there). In order, it:
      1. refuses to run inside Windows Sandbox;
      2. checks that Windows Sandbox is available; if not, prints how to turn it on and exits 3;
      3. builds the release binaries and the e2e build with cargo (skipped with -SkipBuild);
      4. stages them in qa\sandbox\.stage, which the sandbox sees read-only;
      5. writes a .wsb configuration into a new folder qa\sandbox\results\<yyyyMMdd-HHmmss>\
         (networking, vGPU, audio and video input, clipboard and printer redirection disabled);
      6. starts Windows Sandbox, whose logon command runs inside.ps1;
      7. waits for done.json in that results folder, prints the summary and exits.

    It never changes this PC's keyboard map, registry, scheduled tasks or installed programs and
    never enables Windows features. Everything that touches them runs inside the sandbox, which
    Windows discards when it closes.

    Exit codes: 0 every check passed; 1 a check failed; 2 refused, bad input, or a build or
    staging error; 3 Windows Sandbox is not available; 4 the sandbox did not start, stopped
    responding or timed out.

    This file must stay ASCII: Windows PowerShell 5.1 reads a script without a BOM in the ANSI
    code page.

.PARAMETER TimeoutMinutes
    Overall time limit for the sandbox run, from launch to done.json (default 30).

.PARAMETER StartTimeoutMinutes
    How long to wait for the sandbox to start running inside.ps1 (default 10).

.PARAMETER StallMinutes
    Give up when inside.ps1's heartbeat has not changed for this long (default 5).

.PARAMETER E2ETimeoutMinutes
    Time limit for the end-to-end driver inside the sandbox (default 15).

.PARAMETER MemoryInMB
    Memory for the sandbox (default 4096).

.PARAMETER KeepOpen
    Leave the sandbox open after the checks, for manual testing.

.PARAMETER SkipBuild
    Reuse the binaries already in target\release and target\e2e\release.

.PARAMETER DryRun
    Build nothing, stage nothing and start nothing: write and validate the .wsb only, and print
    the plan. Works without Windows Sandbox.

.PARAMETER ResultsRoot
    Where the per-run results folders go (default qa\sandbox\results).

.EXAMPLE
    PS> .\qa\sandbox\run-sandbox-tests.ps1

.EXAMPLE
    PS> .\qa\sandbox\run-sandbox-tests.ps1 -KeepOpen

.EXAMPLE
    PS> .\qa\sandbox\run-sandbox-tests.ps1 -DryRun -ResultsRoot $env:TEMP\samehands-dry-run
#>
[CmdletBinding()]
param(
    [ValidateRange(1, 600)]
    [int]$TimeoutMinutes = 30,
    [ValidateRange(1, 120)]
    [int]$StartTimeoutMinutes = 10,
    [ValidateRange(1, 120)]
    [int]$StallMinutes = 5,
    [ValidateRange(1, 240)]
    [int]$E2ETimeoutMinutes = 15,
    [ValidateRange(2048, 65536)]
    [int]$MemoryInMB = 4096,
    [switch]$KeepOpen,
    [switch]$SkipBuild,
    [switch]$DryRun,
    [string]$ResultsRoot = ''
)

# ---- Interlock: this is the host side. ------------------------------------------------------
if ($env:USERNAME -eq 'WDAGUtilityAccount') {
    Write-Host 'run-sandbox-tests.ps1 is the host side of the kit and does not run inside Windows Sandbox;'
    Write-Host 'inside the sandbox, inside.ps1 runs the checks.'
    exit 2
}

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# ==== Pure helpers (check-kit.ps1 unit-tests them) =============================================

function ConvertTo-XmlText {
    param([AllowEmptyString()][string]$Text)
    return [System.Security.SecurityElement]::Escape($Text)
}

# The command the sandbox runs at logon. The paths are the sandbox side of the two mappings.
function Get-LogonCommand {
    param([switch]$KeepOpen, [int]$E2ETimeoutMinutes = 15)
    $command = 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\samehands-test\stage\inside.ps1 -Results C:\samehands-test\results'
    if ($E2ETimeoutMinutes -ne 15) { $command += ' -E2ETimeoutMinutes ' + $E2ETimeoutMinutes }
    if ($KeepOpen) { $command += ' -KeepOpen' }
    return $command
}

# The Windows Sandbox configuration (.wsb). Only the results folder is writable from the sandbox.
function New-WsbConfiguration {
    param(
        [Parameter(Mandatory = $true)][string]$StageFolder,
        [Parameter(Mandatory = $true)][string]$ResultsFolder,
        [Parameter(Mandatory = $true)][string]$LogonCommand,
        [int]$MemoryInMB = 4096
    )
    $lines = @(
        '<Configuration>',
        '  <VGpu>Disable</VGpu>',
        '  <Networking>Disable</Networking>',
        '  <AudioInput>Disable</AudioInput>',
        '  <VideoInput>Disable</VideoInput>',
        '  <ClipboardRedirection>Disable</ClipboardRedirection>',
        '  <PrinterRedirection>Disable</PrinterRedirection>',
        ('  <MemoryInMB>{0}</MemoryInMB>' -f $MemoryInMB),
        '  <MappedFolders>',
        '    <MappedFolder>',
        ('      <HostFolder>{0}</HostFolder>' -f (ConvertTo-XmlText $StageFolder)),
        '      <SandboxFolder>C:\samehands-test\stage</SandboxFolder>',
        '      <ReadOnly>true</ReadOnly>',
        '    </MappedFolder>',
        '    <MappedFolder>',
        ('      <HostFolder>{0}</HostFolder>' -f (ConvertTo-XmlText $ResultsFolder)),
        '      <SandboxFolder>C:\samehands-test\results</SandboxFolder>',
        '      <ReadOnly>false</ReadOnly>',
        '    </MappedFolder>',
        '  </MappedFolders>',
        '  <LogonCommand>',
        ('    <Command>{0}</Command>' -f (ConvertTo-XmlText $LogonCommand)),
        '  </LogonCommand>',
        '</Configuration>'
    )
    return (($lines -join "`r`n") + "`r`n")
}

# Loads a .wsb with [xml] and checks every setting the kit relies on. Returns the problems found
# (an empty string[] when the configuration is right).
function Test-WsbConfiguration {
    param(
        [Parameter(Mandatory = $true)][string]$Text,
        [Parameter(Mandatory = $true)][string]$StageFolder,
        [Parameter(Mandatory = $true)][string]$ResultsFolder,
        [Parameter(Mandatory = $true)][string]$LogonCommand,
        [int]$MemoryInMB = 4096
    )
    $problems = New-Object 'System.Collections.Generic.List[string]'
    try { $doc = [xml]$Text }
    catch { $problems.Add('not well-formed XML: ' + $_.Exception.Message); return , $problems.ToArray() }
    $root = $doc.DocumentElement
    if ($root.Name -cne 'Configuration') { $problems.Add('the root element is ' + $root.Name + ', not Configuration') }
    $expected = [ordered]@{
        'VGpu'                 = 'Disable'
        'Networking'           = 'Disable'
        'AudioInput'           = 'Disable'
        'VideoInput'           = 'Disable'
        'ClipboardRedirection' = 'Disable'
        'PrinterRedirection'   = 'Disable'
        'MemoryInMB'           = [string]$MemoryInMB
        'LogonCommand/Command' = $LogonCommand
    }
    foreach ($path in @($expected.Keys)) {
        $nodes = @($root.SelectNodes($path))
        if ($nodes.Count -ne 1) { $problems.Add(('{0}: expected one element, found {1}' -f $path, $nodes.Count)); continue }
        if ($nodes[0].InnerText -cne $expected[$path]) { $problems.Add(('{0} is "{1}", expected "{2}"' -f $path, $nodes[0].InnerText, $expected[$path])) }
    }
    $maps = @($root.SelectNodes('MappedFolders/MappedFolder'))
    if ($maps.Count -ne 2) { $problems.Add(('expected 2 mapped folders, found {0}' -f $maps.Count)) }
    $want = @(
        [pscustomobject]@{ Host = $StageFolder; Sandbox = 'C:\samehands-test\stage'; ReadOnly = 'true' },
        [pscustomobject]@{ Host = $ResultsFolder; Sandbox = 'C:\samehands-test\results'; ReadOnly = 'false' }
    )
    foreach ($w in $want) {
        $match = @($maps | Where-Object { $_.SelectSingleNode('SandboxFolder') -and $_.SelectSingleNode('SandboxFolder').InnerText -ceq $w.Sandbox })
        if ($match.Count -ne 1) { $problems.Add('no single mapping to ' + $w.Sandbox); continue }
        $m = $match[0]
        $hostNode = $m.SelectSingleNode('HostFolder')
        $roNode = $m.SelectSingleNode('ReadOnly')
        if ($null -eq $hostNode -or $hostNode.InnerText -cne $w.Host) { $problems.Add(('{0} maps the wrong host folder' -f $w.Sandbox)) }
        if ($null -eq $roNode -or $roNode.InnerText -cne $w.ReadOnly) { $problems.Add(('{0} must have ReadOnly {1}' -f $w.Sandbox, $w.ReadOnly)) }
    }
    $known = @('VGpu', 'Networking', 'AudioInput', 'VideoInput', 'ClipboardRedirection', 'PrinterRedirection', 'MemoryInMB', 'MappedFolders', 'LogonCommand')
    foreach ($child in @($root.ChildNodes)) {
        if ($child.NodeType -eq [System.Xml.XmlNodeType]::Element -and $known -cnotcontains $child.Name) { $problems.Add('unexpected element ' + $child.Name) }
    }
    return , $problems.ToArray()
}

function Get-PropertyValue {
    param($Object, [Parameter(Mandatory = $true)][string]$Name, $Default = $null)
    if ($null -eq $Object) { return , $Default }
    $p = $Object.PSObject.Properties[$Name]
    if ($null -eq $p) { return , $Default }
    return , $p.Value
}

# ==== Host helpers =============================================================================

function Write-Step {
    param([string]$Text)
    Write-Host ''
    Write-Host ('==> ' + $Text) -ForegroundColor Cyan
}

function Get-SandboxLauncher {
    $exe = $null
    $found = @(Get-Command -Name 'WindowsSandbox.exe' -CommandType Application -ErrorAction SilentlyContinue)
    if ($found.Count -gt 0) { $exe = $found[0].Path }
    else {
        $system = Join-Path $env:SystemRoot 'System32\WindowsSandbox.exe'
        if (Test-Path -LiteralPath $system) { $exe = $system }
    }
    $wsb = $null
    $cli = @(Get-Command -Name 'wsb.exe' -CommandType Application -ErrorAction SilentlyContinue)
    if ($cli.Count -gt 0) { $wsb = $cli[0].Path }
    return [pscustomobject]@{ Available = ($null -ne $exe -or $null -ne $wsb); Exe = $exe; Wsb = $wsb }
}

function Write-EnableHelp {
    Write-Host 'Windows Sandbox is not available on this PC.' -ForegroundColor Yellow
    Write-Host 'Turn it on once (it needs virtualization enabled in the firmware, and a Restart):'
    Write-Host '  Settings > System > Optional features > More Windows features > Windows Sandbox'
    Write-Host 'or, in an elevated PowerShell:'
    Write-Host '  Enable-WindowsOptionalFeature -Online -FeatureName Containers-DisposableClientVM -All'
    Write-Host 'then Restart (Start > Power > Restart). This script never turns it on for you.'
}

function Invoke-Cargo {
    param([string[]]$CargoArgs)
    Write-Host ('cargo ' + ($CargoArgs -join ' '))
    $saved = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & cargo @CargoArgs
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $saved }
    if ($code -ne 0) { throw ('cargo {0} failed (exit {1})' -f ($CargoArgs -join ' '), $code) }
}

function Get-GitInfo {
    param([string]$Repo)
    $info = [ordered]@{ commit = 'unknown'; branch = 'unknown'; dirty = $null }
    $saved = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $commit = & git -C $Repo rev-parse HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and $commit) { $info.commit = ([string]$commit).Trim() }
        $branch = & git -C $Repo rev-parse --abbrev-ref HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and $branch) { $info.branch = ([string]$branch).Trim() }
        $status = & git -C $Repo status --porcelain 2>$null
        if ($LASTEXITCODE -eq 0) { $info.dirty = (@($status | Where-Object { $_ }).Count -gt 0) }
    } catch {
        Write-Host ('git is not available: ' + $_.Exception.Message)
    } finally { $ErrorActionPreference = $saved }
    return $info
}

# Stage path -> source path relative to the repository root.
function Get-StageMap {
    return [ordered]@{
        'bin\samehands.exe'             = 'target\release\samehands.exe'
        'bin\samehandsd.exe'            = 'target\release\samehandsd.exe'
        'bin\samehandsd-e2e.exe'        = 'target\e2e\release\samehandsd.exe'
        'bin\samehands-e2e.exe'         = 'target\e2e\release\samehands-e2e.exe'
        'app\samehands-settings.exe'    = 'target\release\samehands-settings.exe'
        'scripts\restore-keyboard.ps1' = 'scripts\restore-keyboard.ps1'
        'scripts\restore-keyboard.cmd' = 'scripts\restore-keyboard.cmd'
        'expected\starter.toml'        = 'crates\samehands-cli\src\starter.toml'
        'inside.ps1'                   = 'qa\sandbox\inside.ps1'
    }
}

function Copy-ToStage {
    param([string]$Repo, [string]$Stage)
    $map = Get-StageMap
    $missing = @($map.Keys | Where-Object { -not (Test-Path -LiteralPath (Join-Path $Repo $map[$_]) -PathType Leaf) } | ForEach-Object { $map[$_] })
    if ($missing.Count -gt 0) { throw ('missing (build first, or check the branch): ' + ($missing -join ', ')) }
    $full = [System.IO.Path]::GetFullPath($Stage)
    if (-not $full.EndsWith('\qa\sandbox\.stage', [System.StringComparison]::OrdinalIgnoreCase)) { throw "refusing to clear an unexpected stage folder: $full" }
    if (Test-Path -LiteralPath $full) { Remove-Item -LiteralPath $full -Recurse -Force }
    $null = New-Item -ItemType Directory -Path $full -Force
    $files = New-Object 'System.Collections.Generic.List[object]'
    foreach ($rel in @($map.Keys)) {
        $src = Join-Path $Repo $map[$rel]
        $dst = Join-Path $full $rel
        $null = New-Item -ItemType Directory -Path (Split-Path -Parent $dst) -Force
        Copy-Item -LiteralPath $src -Destination $dst -Force
        $item = Get-Item -LiteralPath $dst
        $files.Add([ordered]@{
                path     = $rel
                source   = $map[$rel]
                bytes    = $item.Length
                modified = $item.LastWriteTime.ToString('o')
                sha256   = (Get-FileHash -Algorithm SHA256 -LiteralPath $dst).Hash
            })
        Write-Host ('  {0,-30} <- {1}' -f $rel, $map[$rel])
    }
    return , $files.ToArray()
}

# Prints the complete lines appended to progress.log since $Position; returns the new position.
function Write-NewProgress {
    param([string]$Path, [long]$Position)
    if (-not (Test-Path -LiteralPath $Path)) { return $Position }
    try {
        $share = [System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete
        $fs = New-Object System.IO.FileStream($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, $share)
        try {
            if ($fs.Length -le $Position) { return $Position }
            $null = $fs.Seek($Position, [System.IO.SeekOrigin]::Begin)
            $buffer = New-Object byte[] ([int]($fs.Length - $Position))
            $read = $fs.Read($buffer, 0, $buffer.Length)
            $lastNewline = [Array]::LastIndexOf($buffer, [byte]10, $read - 1)
            if ($lastNewline -lt 0) { return $Position }
            $text = [System.Text.Encoding]::UTF8.GetString($buffer, 0, $lastNewline + 1)
            foreach ($line in ($text -split '\r?\n')) { if ($line) { Write-Host ('  ' + $line) } }
            return ($Position + $lastNewline + 1)
        } finally { $fs.Dispose() }
    } catch { return $Position }
}

function Read-SmallText {
    param([string]$Path)
    try {
        if (-not (Test-Path -LiteralPath $Path)) { return '' }
        $share = [System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete
        $fs = New-Object System.IO.FileStream($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, $share)
        try {
            $reader = New-Object System.IO.StreamReader($fs)
            try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
        } finally { $fs.Dispose() }
    } catch { return '' }
}

function Read-JsonFile {
    param([string]$Path, [int]$Attempts = 5)
    for ($i = 0; $i -lt $Attempts; $i++) {
        try { return ([System.IO.File]::ReadAllText($Path) | ConvertFrom-Json) }
        catch { Start-Sleep -Seconds 1 }
    }
    return $null
}

# Waits for inside.ps1 to finish, printing progress.log as it grows. Returns 'done', 'no-start'
# (started.json never appeared), 'stalled' (heartbeat.txt stopped changing) or 'timeout'.
# Staleness is judged by this PC's clock, so a clock difference with the sandbox does not matter.
function Wait-ForResults {
    param(
        [Parameter(Mandatory = $true)][string]$ResultsDir,
        [double]$TimeoutMinutes = 30,
        [double]$StartTimeoutMinutes = 10,
        [double]$StallMinutes = 5,
        [double]$PollSeconds = 5
    )
    $doneFile = Join-Path $ResultsDir 'done.json'
    $startedFile = Join-Path $ResultsDir 'started.json'
    $heartbeatFile = Join-Path $ResultsDir 'heartbeat.txt'
    $progressFile = Join-Path $ResultsDir 'progress.log'
    $t0 = Get-Date
    $sawStart = $false
    $lastBeat = ''
    $lastBeatAt = $t0
    [long]$position = 0
    while (-not (Test-Path -LiteralPath $doneFile)) {
        $now = Get-Date
        if (-not $sawStart -and (Test-Path -LiteralPath $startedFile)) {
            $sawStart = $true
            $lastBeatAt = $now
            Write-Host ('inside.ps1 started after {0:N0} s' -f ($now - $t0).TotalSeconds)
        }
        $position = Write-NewProgress -Path $progressFile -Position $position
        if ($sawStart) {
            $beat = Read-SmallText -Path $heartbeatFile
            if ($beat -ne $lastBeat) { $lastBeat = $beat; $lastBeatAt = $now }
            elseif (($now - $lastBeatAt).TotalMinutes -ge $StallMinutes) { return 'stalled' }
        } elseif (($now - $t0).TotalMinutes -ge $StartTimeoutMinutes) {
            return 'no-start'
        }
        if (($now - $t0).TotalMinutes -ge $TimeoutMinutes) { return 'timeout' }
        Start-Sleep -Milliseconds ([int]($PollSeconds * 1000))
    }
    $null = Write-NewProgress -Path $progressFile -Position $position
    return 'done'
}

function Write-RunSummary {
    param($Summary, $Done, [string]$ResultsDir)
    $result = [string](Get-PropertyValue $Summary 'result' (Get-PropertyValue $Done 'result' 'fail'))
    $color = 'Red'
    if ($result -eq 'pass') { $color = 'Green' }
    Write-Step 'Result'
    Write-Host ('{0}: {1} passed, {2} failed, {3} skipped in {4} s' -f $result.ToUpperInvariant(), (Get-PropertyValue $Summary 'passed' '?'), (Get-PropertyValue $Summary 'failed' '?'), (Get-PropertyValue $Summary 'skipped' '?'), (Get-PropertyValue $Summary 'seconds' '?')) -ForegroundColor $color
    $aborted = Get-PropertyValue $Summary 'aborted' (Get-PropertyValue $Done 'aborted' $null)
    if ($aborted) { Write-Host ('aborted: ' + $aborted) -ForegroundColor Red }
    $e2e = Get-PropertyValue $Summary 'e2e' $null
    if ($null -ne $e2e) {
        Write-Host ('end-to-end driver: exit {0}; {1} passed, {2} failed, {3} skipped' -f (Get-PropertyValue $e2e 'exit_code' '?'), (Get-PropertyValue $e2e 'passed' '?'), (Get-PropertyValue $e2e 'failed' '?'), (Get-PropertyValue $e2e 'skipped' '?'))
    }
    $checks = Get-PropertyValue $Summary 'checks' @()
    foreach ($check in @($checks)) {
        if ((Get-PropertyValue $check 'status' '') -ne 'fail') { continue }
        Write-Host ('FAIL {0} {1}' -f (Get-PropertyValue $check 'id' '?'), (Get-PropertyValue $check 'name' '?')) -ForegroundColor Red
        $evidence = Get-PropertyValue $check 'evidence' @()
        foreach ($line in @(@($evidence) | Select-Object -First 12)) { Write-Host ('    ' + $line) }
    }
    Write-Host ('details: ' + (Join-Path $ResultsDir 'summary.md'))
}

# ==== The run =================================================================================

$KitDir = $PSScriptRoot
$RepoRoot = [System.IO.Path]::GetFullPath((Join-Path $KitDir '..\..'))
if (-not (Test-Path -LiteralPath (Join-Path $RepoRoot 'Cargo.toml'))) {
    Write-Host "cannot find the repository root (Cargo.toml) above $KitDir"
    exit 2
}
$StageDir = Join-Path $KitDir '.stage'
if (-not $ResultsRoot) { $ResultsRoot = Join-Path $KitDir 'results' }
$ResultsRoot = [System.IO.Path]::GetFullPath($ResultsRoot)
$utf8 = New-Object System.Text.UTF8Encoding($false)

# On a computer of GitHub Actions, which is deleted after the job, the checks run without a sandbox.
$onRunner = $env:USERNAME -eq 'runneradmin' -and $env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted'

Write-Step 'Windows Sandbox'
$launcher = Get-SandboxLauncher
if ($onRunner) {
    Write-Host 'not needed: this computer is deleted after the job'
} elseif ($launcher.Available) {
    if ($launcher.Exe) { Write-Host ('found ' + $launcher.Exe) }
    if ($launcher.Wsb) { Write-Host ('found the wsb command line ' + $launcher.Wsb) }
} else {
    Write-EnableHelp
    if (-not $DryRun) { exit 3 }
    Write-Host '(dry run: continuing without it)'
}
$running = @(Get-Process -Name 'WindowsSandboxClient', 'WindowsSandboxRemoteSession' -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    Write-Host 'A Windows Sandbox window seems to be open already. Windows runs one sandbox at a time: close it before this run starts one.' -ForegroundColor Yellow
}
if ($TimeoutMinutes -lt $E2ETimeoutMinutes + 10) {
    Write-Host ('warning: -TimeoutMinutes {0} leaves little time beyond the driver''s {1} minutes; the other checks take several minutes.' -f $TimeoutMinutes, $E2ETimeoutMinutes) -ForegroundColor Yellow
}

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$ResultsDir = Join-Path $ResultsRoot $stamp
for ($n = 2; Test-Path -LiteralPath $ResultsDir; $n++) { $ResultsDir = Join-Path $ResultsRoot ('{0}-{1}' -f $stamp, $n) }
$null = New-Item -ItemType Directory -Path $ResultsDir -Force

$logon = Get-LogonCommand -KeepOpen:$KeepOpen -E2ETimeoutMinutes $E2ETimeoutMinutes
$wsbText = New-WsbConfiguration -StageFolder $StageDir -ResultsFolder $ResultsDir -LogonCommand $logon -MemoryInMB $MemoryInMB
$problems = Test-WsbConfiguration -Text $wsbText -StageFolder $StageDir -ResultsFolder $ResultsDir -LogonCommand $logon -MemoryInMB $MemoryInMB
if ($problems.Count -gt 0) {
    Write-Host 'the generated .wsb configuration is wrong:' -ForegroundColor Red
    foreach ($p in $problems) { Write-Host ('  ' + $p) }
    exit 2
}
$wsbPath = Join-Path $ResultsDir 'samehands-sandbox.wsb'
[System.IO.File]::WriteAllText($wsbPath, $wsbText, $utf8)

if ($DryRun) {
    Write-Step 'Dry run: nothing is built, staged or started'
    Write-Host 'would build (from the repository root):'
    Write-Host '  cargo build --release -p samehands-cli -p samehands-daemon -p samehands-settings'
    Write-Host '  cargo build --release -p samehands-daemon --features e2e --target-dir target/e2e'
    Write-Host '  cargo build --release -p samehands-e2e --target-dir target/e2e'
    Write-Host ('would stage into ' + $StageDir + ':')
    $map = Get-StageMap
    foreach ($rel in @($map.Keys)) { Write-Host ('  {0,-30} <- {1}' -f $rel, $map[$rel]) }
    Write-Host '  manifest.json (SHA-256 of every staged file, commit)'
    Write-Host ('wrote and validated ' + $wsbPath)
    Write-Host ('logon command: ' + $logon)
    exit 0
}

if (-not $SkipBuild) {
    Write-Step 'Building (cargo, pinned toolchain)'
    Push-Location -LiteralPath $RepoRoot
    try {
        Invoke-Cargo @('build', '--release', '-p', 'samehands-cli', '-p', 'samehands-daemon', '-p', 'samehands-settings')
        Invoke-Cargo @('build', '--release', '-p', 'samehands-daemon', '--features', 'e2e', '--target-dir', 'target/e2e')
        Invoke-Cargo @('build', '--release', '-p', 'samehands-e2e', '--target-dir', 'target/e2e')
    } catch {
        Write-Host $_.Exception.Message -ForegroundColor Red
        exit 2
    } finally { Pop-Location }
}

Write-Step ('Staging into ' + $StageDir)
try {
    $files = Copy-ToStage -Repo $RepoRoot -Stage $StageDir
} catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    exit 2
}
$git = Get-GitInfo -Repo $RepoRoot
$manifest = [ordered]@{
    kit     = 'samehands-sandbox'
    version = 1
    created = (Get-Date).ToString('o')
    commit  = $git.commit
    branch  = $git.branch
    dirty   = $git.dirty
    results = (Split-Path -Leaf $ResultsDir)
    files   = $files
}
[System.IO.File]::WriteAllText((Join-Path $StageDir 'manifest.json'), (ConvertTo-Json -InputObject $manifest -Depth 6), $utf8)
Write-Host ('commit {0} on {1}{2}' -f $git.commit, $git.branch, $(if ($git.dirty) { ' (with uncommitted changes)' } else { '' }))

Write-Step $(if ($onRunner) { 'Running the checks on this computer' } else { 'Starting Windows Sandbox' })
if (-not $onRunner) { Write-Host ('configuration ' + $wsbPath) }
Write-Host ('results       ' + $ResultsDir)
$launched = $false
try {
    if ($onRunner) {
        $inside = '-NoProfile -ExecutionPolicy Bypass -File "{0}" -Results "{1}" -KeepOpen -E2ETimeoutMinutes {2}' -f (Join-Path $StageDir 'inside.ps1'), $ResultsDir, $E2ETimeoutMinutes
        $null = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe') -ArgumentList $inside -PassThru
    }
    elseif ($launcher.Exe) { $null = Start-Process -FilePath $launcher.Exe -ArgumentList ('"' + $wsbPath + '"') -PassThru }
    else { $null = Start-Process -FilePath $wsbPath -PassThru }
    $launched = $true
} catch {
    Write-Host ('could not start Windows Sandbox: ' + $_.Exception.Message) -ForegroundColor Yellow
}
if (-not $launched) { Write-Host ('Start it yourself by opening ' + $wsbPath + '; this script keeps waiting.') }
Write-Host 'Do not type or click inside the sandbox while it runs: the end-to-end driver sends input to its own windows.'

$outcome = Wait-ForResults -ResultsDir $ResultsDir -TimeoutMinutes $TimeoutMinutes -StartTimeoutMinutes $StartTimeoutMinutes -StallMinutes $StallMinutes
if ($outcome -eq 'stalled') {
    Write-Host ('inside.ps1 has not reported for {0} minutes: the sandbox was closed or hangs. Results so far: {1}' -f $StallMinutes, $ResultsDir) -ForegroundColor Red
    exit 4
}
if ($outcome -eq 'no-start') {
    Write-Host ('the sandbox did not start inside.ps1 within {0} minutes (is virtualization on, is another sandbox open?)' -f $StartTimeoutMinutes) -ForegroundColor Red
    exit 4
}
if ($outcome -ne 'done') {
    Write-Host ('timed out after {0} minutes; the sandbox may still be open. Results so far: {1}' -f $TimeoutMinutes, $ResultsDir) -ForegroundColor Red
    exit 4
}

$done = Read-JsonFile -Path (Join-Path $ResultsDir 'done.json')
$summary = Read-JsonFile -Path (Join-Path $ResultsDir 'summary.json')
if ($null -eq $summary) {
    Write-Host ('done.json is there but summary.json could not be read; see ' + $ResultsDir) -ForegroundColor Red
    exit 1
}
Write-RunSummary -Summary $summary -Done $done -ResultsDir $ResultsDir
if ($KeepOpen) { Write-Host 'The sandbox stays open (-KeepOpen). Closing its window discards everything in it.' }
$ok = ((Get-PropertyValue $done 'ok' $false) -eq $true) -and ((Get-PropertyValue $summary 'failed' 1) -eq 0) -and ((Get-PropertyValue $summary 'result' '') -eq 'pass')
if ($ok) { exit 0 }
exit 1
