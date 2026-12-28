<#
.SYNOPSIS
    Guest side of Same Hands' Windows Sandbox test kit. It runs only inside Windows Sandbox.

.DESCRIPTION
    run-sandbox-tests.ps1 (on the host) starts a disposable Windows Sandbox whose logon command
    runs this script. It copies the read-only stage to a local folder and then exercises the real
    Same Hands binaries on that throwaway copy of Windows:

      S00      environment, elevation, stage integrity
      B01      clean baseline (registry values recorded)
      C01-C05  check, explain, setup (writes the starter, never overwrites it)
      C06-C07  input-language hotkeys turned off, then undone exactly
      C08-C10  scancode-map apply (bytes, journal, backup .reg), apply again, status
      C11-C14  install, stop, start, stop
      E01      end-to-end driver, all suites (its checks are folded in as E2E-nnn)
      U01      uninstall back to the baseline
      U02      turn-on with planted variables, the settings app too; the installed copy removes itself
      U03      a turn-on that fails takes back its own map, and never one of another tool
      F01      a foreign map: merged, kept in the backup .reg, restored by uninstall
      F02      scancode-map remove refuses a foreign map without a journal unless --force
      R01-R02  restore-keyboard.ps1 -NonInteractive, then uninstall
      G01-G02  reg import of the backup .reg, then uninstall --purge
      Z01      the end state equals the baseline

    Every check records pass, fail or skip with evidence. Results (in -Results): started.json,
    heartbeat.txt, progress.log, inside.log, logs\ (every command's output), e2e\ (the driver's
    report), state\ (copies of Same Hands' state folders), summary.json, summary.md and, written
    last, done.json. Then it shuts the sandbox down unless -KeepOpen.

    Interlock: it refuses to run unless the account is WDAGUtilityAccount (Windows Sandbox's
    account) or the computer is one that GitHub Actions made for this job, because it writes HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layout\Scancode Map,
    installs to Program Files and registers a logon task.

    This file must stay ASCII: Windows PowerShell 5.1 reads a script without a BOM in the ANSI
    code page.

.PARAMETER Results
    The results folder (mapped read-write from the host).

.PARAMETER KeepOpen
    Leave the sandbox running at the end, for manual testing.

.PARAMETER Stage
    The folder holding the staged kit (default: this script's folder).

.PARAMETER WorkDir
    The writable local copy of the stage (default C:\samehands-run). Its name must start with
    "samehands".

.PARAMETER E2ETimeoutMinutes
    Time limit for the end-to-end driver.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Results,
    [switch]$KeepOpen,
    [string]$Stage = '',
    [string]$WorkDir = 'C:\samehands-run',
    [ValidateRange(1, 240)]
    [int]$E2ETimeoutMinutes = 15
)

# ---- Interlock: machines that are thrown away only. Nothing above this line touches the machine. --
$SandboxAccount = 'WDAGUtilityAccount'
$tokenAccount = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$isSandboxAccount = ($env:USERNAME -eq $SandboxAccount) -and $tokenAccount.EndsWith('\' + $SandboxAccount, [System.StringComparison]::OrdinalIgnoreCase)
# A computer of GitHub Actions: made for one job, deleted after it.
$isRunner = $env:USERNAME -eq 'runneradmin' -and $env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted'
if (-not $isSandboxAccount -and -not $isRunner) {
    Write-Host ('inside.ps1 refuses to run here (user {0}): it runs only inside Windows Sandbox, as {1}, or on a computer of GitHub Actions.' -f $env:USERNAME, $SandboxAccount)
    Write-Host 'It writes the Scancode Map, installs Same Hands and registers a logon task. On your PC, run'
    Write-Host 'qa\sandbox\run-sandbox-tests.ps1 instead: it starts a disposable sandbox that runs this script.'
    exit 2
}

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

if (-not $Stage) { $Stage = $PSScriptRoot }
$WorkDir = [System.IO.Path]::GetFullPath($WorkDir).TrimEnd('\')
if (-not ((Split-Path -Leaf $WorkDir) -like 'samehands*') -or $WorkDir.Length -lt 6) {
    Write-Host "inside.ps1: -WorkDir must be a folder whose name starts with 'samehands' (got $WorkDir)."
    exit 2
}

# ---- Paths and constants ----------------------------------------------------------------------
$script:Utf8 = New-Object System.Text.UTF8Encoding($false)
$script:ResultsDir = [System.IO.Path]::GetFullPath($Results).TrimEnd('\')
$script:LogDir = Join-Path $script:ResultsDir 'logs'
$script:StateDir = Join-Path $script:ResultsDir 'state'
$script:InsideLog = Join-Path $script:ResultsDir 'inside.log'
$script:ProgressLog = Join-Path $script:ResultsDir 'progress.log'
$script:HeartbeatFile = Join-Path $script:ResultsDir 'heartbeat.txt'
$script:DoneFile = Join-Path $script:ResultsDir 'done.json'
$script:Bin = Join-Path $WorkDir 'bin'
$script:Cli = Join-Path $script:Bin 'samehands.exe'
$script:System32 = Join-Path $env:SystemRoot 'System32'
$script:Schtasks = Join-Path $script:System32 'schtasks.exe'
$script:InstallDir = Join-Path $env:ProgramFiles 'samehands'
$script:ProgramDataDir = Join-Path $env:ProgramData 'samehands'
$script:MachineDir = Join-Path $script:ProgramDataDir 'machine'
$script:JournalPath = Join-Path $script:MachineDir 'journal.json'
$script:BackupRegPath = Join-Path $script:MachineDir 'scancode-map-original.reg'
$script:UserConfig = Join-Path (Join-Path $env:APPDATA 'samehands') 'samehands.toml'
$script:SetupJournal = Join-Path (Join-Path $env:LOCALAPPDATA 'samehands') 'setup-journal.json'
$script:TaskName = '\samehands\samehandsd'
$script:KbdLayoutKey = 'SYSTEM\CurrentControlSet\Control\Keyboard Layout'
$script:ToggleKey = 'Keyboard Layout\Toggle'

# Left Cmd (E05B) -> Right Ctrl (E01D): the map Same Hands generates for this keyboard.
$script:DefaultMapHex = '00000000 00000000 02000000 1DE05BE0 00000000'
# Caps Lock (003A) -> Left Ctrl (001D): a map some other tool wrote.
$script:ForeignMapHex = '00000000 00000000 02000000 1D003A00 00000000'
# The entries apply must write when the foreign map is present (sorted).
$script:MergedEntries = @('003A->001D', 'E05B->E01D')

$script:Checks = New-Object 'System.Collections.Generic.List[object]'
$script:Outcome = @{}
$script:ToolNo = 0
$script:HeartbeatAt = [datetime]::MinValue
$script:HeartbeatCount = 0
$script:StartedAt = Get-Date
$script:Aborted = $null
$script:Baseline = $null
$script:Manifest = $null
$script:E2EReport = $null
$script:E2ESummary = $null

# The results folder is mapped by Windows Sandbox; give it a moment to appear.
for ($i = 0; $i -lt 60 -and -not (Test-Path -LiteralPath $script:ResultsDir); $i++) { Start-Sleep -Seconds 1 }
if (-not (Test-Path -LiteralPath $script:ResultsDir)) {
    Write-Host "inside.ps1: the results folder $($script:ResultsDir) does not exist."
    exit 2
}
foreach ($dir in @($script:LogDir, $script:StateDir)) { $null = New-Item -ItemType Directory -Path $dir -Force }
if (Test-Path -LiteralPath $script:DoneFile) { Remove-Item -LiteralPath $script:DoneFile -Force }

# ==== Pure helpers (no side effects; check-kit.ps1 unit-tests them) ============================

function ConvertFrom-HexString {
    param([Parameter(Mandatory = $true)][AllowEmptyString()][string]$Hex)
    $h = $Hex -replace '[\s,]', ''
    if (($h.Length % 2) -ne 0 -or $h -notmatch '^[0-9A-Fa-f]*$') { throw "not a hex string: '$Hex'" }
    $count = [int]($h.Length / 2)
    $bytes = New-Object byte[] $count
    for ($i = 0; $i -lt $count; $i++) { $bytes[$i] = [System.Convert]::ToByte($h.Substring(2 * $i, 2), 16) }
    return , $bytes
}

function ConvertTo-HexString {
    param([AllowNull()][byte[]]$Bytes)
    if ($null -eq $Bytes -or $Bytes.Length -eq 0) { return '' }
    return ([System.BitConverter]::ToString($Bytes) -replace '-', '')
}

# Hex in groups of 4 bytes, as Same Hands prints a Scancode Map.
function Format-MapHex {
    param([AllowNull()][byte[]]$Bytes)
    $hex = ConvertTo-HexString $Bytes
    $groups = New-Object 'System.Collections.Generic.List[string]'
    for ($i = 0; $i -lt $hex.Length; $i += 8) { $groups.Add($hex.Substring($i, [Math]::Min(8, $hex.Length - $i))) }
    return ($groups -join ' ')
}

# Decodes a Scancode Map value: 8 zero bytes, a DWORD count (mappings + 1), one DWORD per mapping
# (new scan in the low word, original scan in the high word), a zero DWORD. Entries read
# "FROM->TO" in hex, sorted. Stricter than Windows: the length must match the count exactly.
function ConvertFrom-ScancodeMapBytes {
    param([AllowNull()][byte[]]$Bytes)
    $result = [ordered]@{ Valid = $false; Error = ''; Entries = @() }
    if ($null -eq $Bytes) { $result.Error = 'no value'; return [pscustomobject]$result }
    if ($Bytes.Length -lt 16) { $result.Error = ('too short ({0} bytes)' -f $Bytes.Length); return [pscustomobject]$result }
    for ($i = 0; $i -lt 8; $i++) {
        if ($Bytes[$i] -ne 0) { $result.Error = 'the 8 header bytes are not zero'; return [pscustomobject]$result }
    }
    $count = [int64][System.BitConverter]::ToUInt32($Bytes, 8)
    if ($count -lt 1 -or [int64]$Bytes.Length -ne (12 + 4 * $count)) {
        $result.Error = ('count {0} does not match {1} bytes' -f $count, $Bytes.Length)
        return [pscustomobject]$result
    }
    $entries = New-Object 'System.Collections.Generic.List[string]'
    for ($i = 0; $i -lt ($count - 1); $i++) {
        $dword = [int64][System.BitConverter]::ToUInt32($Bytes, [int](12 + 4 * $i))
        $entries.Add(('{0:X4}->{1:X4}' -f ($dword -shr 16), ($dword -band 0xFFFF)))
    }
    if ([System.BitConverter]::ToUInt32($Bytes, [int](12 + 4 * ($count - 1))) -ne 0) {
        $result.Error = 'no zero terminator'
        return [pscustomobject]$result
    }
    $result.Valid = $true
    $result.Entries = @($entries | Sort-Object)
    return [pscustomobject]$result
}

# Parses the backup .reg Same Hands writes (regedit format). Value is 'missing', 'delete' ("=-"),
# 'hex' (Data holds the bytes) or a description of anything else.
function ConvertFrom-RegFileBytes {
    param([AllowNull()][byte[]]$Bytes)
    $r = [ordered]@{ Bom = $false; CrLfOnly = $false; Header = $false; KeyLine = $false; Value = 'missing'; Data = $null; Text = '' }
    if ($null -eq $Bytes -or $Bytes.Length -lt 2) { return [pscustomobject]$r }
    $r.Bom = ($Bytes[0] -eq 0xFF -and $Bytes[1] -eq 0xFE)
    if ($r.Bom) { $text = [System.Text.Encoding]::Unicode.GetString($Bytes, 2, $Bytes.Length - 2) }
    else { $text = [System.Text.Encoding]::UTF8.GetString($Bytes) }
    $r.Text = $text
    $r.CrLfOnly = -not [regex]::IsMatch($text, '(?<!\r)\n')
    $lines = @($text -split '\r?\n')
    $r.Header = ($lines.Count -gt 0 -and $lines[0] -ceq 'Windows Registry Editor Version 5.00')
    $wantKey = '[HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layout]'
    $r.KeyLine = (@($lines | Where-Object { $_.Trim() -eq $wantKey }).Count -eq 1)
    # regedit wraps long hex values: a line ending in a backslash continues on the next line.
    $logical = New-Object 'System.Collections.Generic.List[string]'
    $pending = ''
    foreach ($line in $lines) {
        $current = $line
        if ($pending -ne '') { $current = $pending + $line.Trim(); $pending = '' }
        if ($current.EndsWith('\')) { $pending = $current.Substring(0, $current.Length - 1); continue }
        $logical.Add($current)
    }
    if ($pending -ne '') { $logical.Add($pending) }
    $found = 0
    foreach ($line in $logical) {
        $m = [regex]::Match($line, '^\s*"Scancode Map"\s*=\s*(\S.*?)\s*$', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
        if (-not $m.Success) { continue }
        $found++
        $v = $m.Groups[1].Value
        if ($v -eq '-') { $r.Value = 'delete' }
        elseif ($v -match '^hex:[0-9A-Fa-f]{2}(,[0-9A-Fa-f]{2})*$') { $r.Value = 'hex'; $r.Data = ConvertFrom-HexString $v.Substring(4) }
        else { $r.Value = 'unexpected: ' + $v }
    }
    if ($found -gt 1) { $r.Value = 'more than one "Scancode Map" line' }
    return [pscustomobject]$r
}

function Format-RegistryData {
    param([string]$Kind, [AllowNull()]$Data)
    if ($null -eq $Data) { return '(null)' }
    switch ($Kind) {
        'Binary' { return (ConvertTo-HexString ([byte[]]$Data)) }
        'DWord' { return ('0x{0:X8}' -f $Data) }
        'QWord' { return ('0x{0:X16}' -f $Data) }
        'MultiString' { return ((@($Data) | ForEach-Object { [string]$_ }) -join '|') }
        default {
            if ($Data -is [byte[]]) { return (ConvertTo-HexString $Data) }
            return [string]$Data
        }
    }
}

# Differences between two value snapshots (Get-ValueSnapshot). Names compare like the registry
# (case-insensitively); kinds and data compare exactly. Returns a string[] (empty when equal).
function Compare-ValueSnapshot {
    param([Parameter(Mandatory = $true)]$Expected, [Parameter(Mandatory = $true)]$Actual)
    $diff = New-Object 'System.Collections.Generic.List[string]'
    $want = @{}
    foreach ($v in @($Expected.Values)) { $want[$v.Name] = $v }
    $have = @{}
    foreach ($v in @($Actual.Values)) { $have[$v.Name] = $v }
    foreach ($name in @($want.Keys | Sort-Object)) {
        $e = $want[$name]
        if (-not $have.ContainsKey($name)) {
            $diff.Add(('{0}: "{1}" is missing (was {2}:{3})' -f $Expected.Path, $e.Name, $e.Kind, $e.Data))
            continue
        }
        $a = $have[$name]
        if ($a.Kind -cne $e.Kind -or $a.Data -cne $e.Data) {
            $diff.Add(('{0}: "{1}" is {2}:{3} (was {4}:{5})' -f $Expected.Path, $e.Name, $a.Kind, $a.Data, $e.Kind, $e.Data))
        }
    }
    foreach ($name in @($have.Keys | Sort-Object)) {
        if (-not $want.ContainsKey($name)) {
            $a = $have[$name]
            $diff.Add(('{0}: "{1}" = {2}:{3} is new' -f $Actual.Path, $a.Name, $a.Kind, $a.Data))
        }
    }
    return , $diff.ToArray()
}

# One argument for a cmd.exe /s /c command line, quoted when needed. Characters cmd.exe would
# reinterpret even inside quotes (" and %) are refused rather than escaped.
function ConvertTo-CmdArgument {
    param([Parameter(Mandatory = $true)][AllowEmptyString()][string]$Value)
    if ($Value.IndexOfAny([char[]]@('"', '%')) -ge 0) { throw "argument contains a character cmd.exe would reinterpret: $Value" }
    if ($Value -eq '') { return '""' }
    if ($Value -match '^[A-Za-z0-9_+.:\\/-]+$') { return $Value }
    # Backslashes right before the closing quote must be doubled (CommandLineToArgvW rules).
    $trailing = [regex]::Match($Value, '\\+$').Value
    return '"' + $Value + $trailing + '"'
}

# A property of a parsed JSON (or any PS) object, or $Default. Returns arrays intact.
function Get-PropertyValue {
    param($Object, [Parameter(Mandatory = $true)][string]$Name, $Default = $null)
    if ($null -eq $Object) { return , $Default }
    $p = $Object.PSObject.Properties[$Name]
    if ($null -eq $p) { return , $Default }
    return , $p.Value
}

# Diagnostic codes of one severity from `samehands check --format json` (one JSON object per line,
# then a {"summary": ...} line). Returns a string[].
function Get-DiagnosticCodes {
    param([AllowEmptyString()][string]$JsonLines, [string]$Severity = 'error')
    $codes = New-Object 'System.Collections.Generic.List[string]'
    foreach ($line in @($JsonLines -split '\r?\n')) {
        $trimmed = $line.Trim()
        if (-not $trimmed.StartsWith('{')) { continue }
        try { $diag = $trimmed | ConvertFrom-Json } catch { continue }
        $sev = Get-PropertyValue $diag 'severity' $null
        $code = Get-PropertyValue $diag 'code' $null
        if ($sev -eq $Severity -and $code) { $codes.Add([string]$code) }
    }
    return , $codes.ToArray()
}

function Format-Value {
    param($Value)
    if ($null -eq $Value) { return '' }
    if ($Value -is [string]) { return $Value }
    if ($Value -is [System.ValueType]) { return [string]$Value }
    return (ConvertTo-Json -InputObject $Value -Compress -Depth 6)
}

function Test-BytesEqual {
    param([AllowNull()][byte[]]$A, [AllowNull()][byte[]]$B)
    if ($null -eq $A -or $null -eq $B) { return ($null -eq $A -and $null -eq $B) }
    return ([System.Convert]::ToBase64String($A) -ceq [System.Convert]::ToBase64String($B))
}

function ConvertTo-HexKey {
    param([AllowNull()]$Hex)
    if ($null -eq $Hex) { return '' }
    return (([string]$Hex) -replace '[\s,]', '').ToUpperInvariant()
}

function ConvertTo-MarkdownCell {
    param([AllowNull()][string]$Text)
    if ($null -eq $Text) { return '' }
    return (($Text -replace '\r?\n', ' ') -replace '\|', '\|')
}

# One evidence line inside a ```text block: a run of backticks would end the block early.
function ConvertTo-FencedLine {
    param([AllowNull()][string]$Text)
    if ($null -eq $Text) { return '' }
    return ($Text -replace '```', "'''")
}

# summary.md from the summary object written to summary.json.
function New-SummaryMarkdown {
    param([Parameter(Mandatory = $true)]$Summary)
    $sb = New-Object System.Text.StringBuilder
    $checks = @($Summary.checks)
    $verdict = 'FAIL'
    if ($Summary.result -eq 'pass') { $verdict = 'PASS' }
    $null = $sb.AppendLine('# Same Hands sandbox run')
    $null = $sb.AppendLine()
    $null = $sb.AppendLine(('**{0}**: {1} passed, {2} failed, {3} skipped ({4} s).' -f $verdict, $Summary.passed, $Summary.failed, $Summary.skipped, $Summary.seconds))
    $null = $sb.AppendLine()
    if ($Summary.aborted) { $null = $sb.AppendLine(('Aborted: {0}' -f $Summary.aborted)); $null = $sb.AppendLine() }
    $dirty = ''
    if ($Summary.dirty -eq $true) { $dirty = ' (built from a working tree with uncommitted changes)' }
    $null = $sb.AppendLine(('- commit: `{0}`{1}' -f $Summary.commit, $dirty))
    $null = $sb.AppendLine(('- started {0}, finished {1}' -f $Summary.started, $Summary.finished))
    $null = $sb.AppendLine(('- {0}; PowerShell {1}; user {2}; elevated {3}' -f $Summary.environment.os, $Summary.environment.powershell, $Summary.environment.user, $Summary.environment.elevated))
    if ($null -ne $Summary.e2e) {
        $null = $sb.AppendLine(('- end-to-end driver: exit {0}; {1} passed, {2} failed, {3} skipped (report: [e2e/e2e-report.md](e2e/e2e-report.md))' -f $Summary.e2e.exit_code, $Summary.e2e.passed, $Summary.e2e.failed, $Summary.e2e.skipped))
    }
    $null = $sb.AppendLine()
    $failedChecks = @($checks | Where-Object { $_.status -eq 'fail' })
    if ($failedChecks.Count -gt 0) {
        $null = $sb.AppendLine('## Failed checks')
        $null = $sb.AppendLine()
        foreach ($c in $failedChecks) {
            $null = $sb.AppendLine(('### {0} {1}' -f $c.id, $c.name))
            $null = $sb.AppendLine()
            $null = $sb.AppendLine('```text')
            foreach ($line in @($c.evidence)) { $null = $sb.AppendLine((ConvertTo-FencedLine ([string]$line))) }
            $null = $sb.AppendLine('```')
            $null = $sb.AppendLine()
        }
    }
    $null = $sb.AppendLine('## All checks')
    $null = $sb.AppendLine()
    $null = $sb.AppendLine('| Result | Id | Suite | Check | Seconds |')
    $null = $sb.AppendLine('|---|---|---|---|---|')
    foreach ($c in $checks) {
        $null = $sb.AppendLine(('| {0} | {1} | {2} | {3} | {4} |' -f ([string]$c.status).ToUpperInvariant(), $c.id, $c.suite, (ConvertTo-MarkdownCell $c.name), $c.seconds))
    }
    $null = $sb.AppendLine()
    $null = $sb.AppendLine('## Evidence')
    $null = $sb.AppendLine()
    foreach ($c in @($checks | Where-Object { $_.suite -eq 'kit' })) {
        $null = $sb.AppendLine(('### {0} {1}: {2}' -f $c.id, $c.name, ([string]$c.status).ToUpperInvariant()))
        $null = $sb.AppendLine()
        $null = $sb.AppendLine('```text')
        foreach ($line in @($c.evidence)) { $null = $sb.AppendLine((ConvertTo-FencedLine ([string]$line))) }
        $null = $sb.AppendLine('```')
        $null = $sb.AppendLine()
    }
    $null = $sb.AppendLine('Every command the kit ran has its output in `logs/` (numbered in order); `inside.log` is the')
    $null = $sb.AppendLine('timeline; `state/` holds copies of Same Hands'' state folders at several points.')
    return $sb.ToString()
}

# ==== Logging, heartbeat, processes ===========================================================

function Update-Heartbeat {
    $now = Get-Date
    if (($now - $script:HeartbeatAt).TotalSeconds -lt 3) { return }
    $script:HeartbeatAt = $now
    $script:HeartbeatCount++
    try { [System.IO.File]::WriteAllText($script:HeartbeatFile, ('{0} {1}' -f $script:HeartbeatCount, $now.ToString('o')), $script:Utf8) }
    catch { Write-Verbose ('heartbeat: ' + $_.Exception.Message) }
}

function Write-Log {
    param([string]$Message)
    $line = '{0} {1}' -f (Get-Date).ToString('HH:mm:ss'), $Message
    Write-Host $line
    try { [System.IO.File]::AppendAllText($script:InsideLog, $line + "`r`n", $script:Utf8) }
    catch { Write-Verbose ('inside.log: ' + $_.Exception.Message) }
    Update-Heartbeat
}

function Add-ProgressLine {
    param([string]$Text)
    $line = '{0} {1}' -f (Get-Date).ToString('HH:mm:ss'), $Text
    try { [System.IO.File]::AppendAllText($script:ProgressLog, $line + "`r`n", $script:Utf8) }
    catch { Write-Verbose ('progress.log: ' + $_.Exception.Message) }
}

# Reads a text file another process may still hold open for writing.
function Read-SharedText {
    param([string]$Path, [System.Text.Encoding]$Encoding)
    if (-not (Test-Path -LiteralPath $Path)) { return '' }
    $share = [System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete
    $fs = New-Object System.IO.FileStream($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, $share)
    try {
        $reader = New-Object System.IO.StreamReader($fs, $Encoding, $true)
        try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $fs.Dispose() }
}

function Stop-ProcessTree {
    param([int]$ProcessId)
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = Join-Path $script:System32 'taskkill.exe'
        $psi.Arguments = '/PID {0} /T /F' -f $ProcessId
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $kill = [System.Diagnostics.Process]::Start($psi)
        $null = $kill.WaitForExit(30000)
        $kill.Dispose()
    } catch { Write-Log ('taskkill failed: ' + $_.Exception.Message) }
}

# Runs a program through cmd.exe with stdout and stderr redirected to files in logs\ (files, not
# pipes: a child that outlives the program cannot block the kit), with a time limit, optional
# extra environment variables for that process only, and no console window.
function Invoke-Tool {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [string[]]$ArgumentList = @(),
        [string]$Label = 'tool',
        [int]$TimeoutSeconds = 120,
        [hashtable]$Environment = @{},
        [ValidateSet('utf8', 'oem')][string]$Encoding = 'utf8'
    )
    $script:ToolNo++
    $base = Join-Path $script:LogDir ('{0:D3}-{1}' -f $script:ToolNo, ($Label -replace '[^A-Za-z0-9_.-]', '-'))
    $outFile = $base + '.out.txt'
    $errFile = $base + '.err.txt'
    if ($FilePath.IndexOfAny([char[]]@('"', '%')) -ge 0 -or $base.IndexOfAny([char[]]@('"', '%')) -ge 0) {
        throw "Invoke-Tool: unusable path $FilePath or $base"
    }
    $parts = New-Object 'System.Collections.Generic.List[string]'
    $parts.Add('"' + $FilePath + '"')
    foreach ($a in $ArgumentList) { $parts.Add((ConvertTo-CmdArgument $a)) }
    $line = ($parts -join ' ') + ' 1>"' + $outFile + '" 2>"' + $errFile + '"'
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = Join-Path $script:System32 'cmd.exe'
    $psi.Arguments = '/d /v:off /s /c "' + $line + '"'
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    if (Test-Path -LiteralPath $WorkDir) { $psi.WorkingDirectory = $WorkDir } else { $psi.WorkingDirectory = $env:SystemRoot }
    foreach ($k in @($Environment.Keys)) { $psi.EnvironmentVariables[[string]$k] = [string]$Environment[$k] }
    $display = (@($FilePath) + @($ArgumentList)) -join ' '
    Write-Log ('run  ' + $display)
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $timedOut = $false
    $code = $null
    $p = [System.Diagnostics.Process]::Start($psi)
    try {
        while (-not $p.WaitForExit(1000)) {
            Update-Heartbeat
            if ($sw.Elapsed.TotalSeconds -ge $TimeoutSeconds) {
                $timedOut = $true
                Write-Log ('time limit of {0} s reached: ending {1}' -f $TimeoutSeconds, $display)
                Stop-ProcessTree -ProcessId $p.Id
                $null = $p.WaitForExit(15000)
                break
            }
        }
        if ($p.HasExited) { $p.WaitForExit(); $code = $p.ExitCode }
    } finally { $p.Dispose() }
    $enc = $script:Utf8
    if ($Encoding -eq 'oem') {
        try { $enc = [System.Text.Encoding]::GetEncoding([System.Globalization.CultureInfo]::CurrentCulture.TextInfo.OEMCodePage) }
        catch { $enc = $script:Utf8 }
    }
    $stdout = Read-SharedText -Path $outFile -Encoding $enc
    $stderr = Read-SharedText -Path $errFile -Encoding $enc
    $seconds = [Math]::Round($sw.Elapsed.TotalSeconds, 1)
    $codeText = 'none'
    if ($null -ne $code) { $codeText = [string]$code }
    Write-Log ('exit {0} after {1} s' -f $codeText, $seconds)
    return [pscustomobject]@{
        Command  = $display
        ExitCode = $code
        TimedOut = $timedOut
        Seconds  = $seconds
        StdOut   = $stdout
        StdErr   = $stderr
        Output   = ($stdout + $stderr)
        Log      = (Split-Path -Leaf $base)
    }
}

function Invoke-Cli {
    param([string[]]$CliArgs, [string]$Label, [int]$TimeoutSeconds = 120)
    return (Invoke-Tool -FilePath $script:Cli -ArgumentList $CliArgs -Label $Label -TimeoutSeconds $TimeoutSeconds)
}

function Get-SameHandsProcesses {
    @(Get-Process -Name 'samehandsd', 'samehandsd-e2e', 'samehands-e2e' -ErrorAction SilentlyContinue)
}

function Get-DaemonProcesses {
    @(Get-Process -Name 'samehandsd' -ErrorAction SilentlyContinue)
}

function Get-ProcessPath {
    param($Process)
    try {
        $p = $Process.Path
        if ($p) { return [string]$p }
    } catch { Write-Verbose ('process path: ' + $_.Exception.Message) }
    return '(path unknown)'
}

function Format-ProcessList {
    param([object[]]$Processes)
    if ($null -eq $Processes -or $Processes.Count -eq 0) { return '(none)' }
    return (($Processes | ForEach-Object { '{0} pid {1} {2}' -f $_.ProcessName, $_.Id, (Get-ProcessPath $_) }) -join '; ')
}

function Stop-SameHandsProcesses {
    foreach ($p in @(Get-SameHandsProcesses)) {
        try { Stop-Process -Id $p.Id -Force -ErrorAction Stop; Write-Log ('ended {0} pid {1}' -f $p.ProcessName, $p.Id) }
        catch { Write-Log ('could not end pid {0}: {1}' -f $p.Id, $_.Exception.Message) }
    }
}

# Polls $Condition (a script block returning one boolean) until it is true or time runs out.
function Wait-Until {
    param([Parameter(Mandatory = $true)][scriptblock]$Condition, [double]$TimeoutSeconds = 10, [int]$IntervalMs = 250)
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        if ([bool](& $Condition)) { return [pscustomobject]@{ Ok = $true; Seconds = [Math]::Round($sw.Elapsed.TotalSeconds, 1) } }
        if ($sw.Elapsed.TotalSeconds -ge $TimeoutSeconds) { return [pscustomobject]@{ Ok = $false; Seconds = [Math]::Round($sw.Elapsed.TotalSeconds, 1) } }
        Start-Sleep -Milliseconds $IntervalMs
        Update-Heartbeat
    }
}

# Registered when schtasks finds the task, or (second opinion, so that a failing schtasks never
# reads as "removed") when Get-ScheduledTask does.
function Test-TaskRegistered {
    $r = Invoke-Tool -FilePath $script:Schtasks -ArgumentList @('/Query', '/TN', $script:TaskName) -Label 'schtasks-query' -Encoding oem -TimeoutSeconds 60
    if ($r.ExitCode -eq 0) { return $true }
    try {
        $null = Get-ScheduledTask -TaskPath '\samehands\' -TaskName 'samehandsd' -ErrorAction Stop
        Write-Log 'schtasks did not find the task but Get-ScheduledTask did'
        return $true
    } catch {
        return $false
    }
}

function Get-TaskDetail {
    try {
        $t = Get-ScheduledTask -TaskPath '\samehands\' -TaskName 'samehandsd' -ErrorAction Stop
        $action = @($t.Actions) | Select-Object -First 1
        return [pscustomobject]@{
            Execute   = [string]$action.Execute
            Arguments = [string]$action.Arguments
            RunLevel  = [string]$t.Principal.RunLevel
            State     = [string]$t.State
        }
    } catch {
        Write-Log ('Get-ScheduledTask: ' + $_.Exception.Message)
        return $null
    }
}

function Get-RestoreLogs {
    @(Get-ChildItem -LiteralPath $script:ProgramDataDir -Filter 'restore-*.log' -File -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
}

function Get-OsDescription {
    try {
        $cv = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
        return ('{0} {1}, build {2}.{3}' -f (Get-PropertyValue $cv 'ProductName' 'Windows'), (Get-PropertyValue $cv 'DisplayVersion' ''), (Get-PropertyValue $cv 'CurrentBuild' '?'), (Get-PropertyValue $cv 'UBR' '?'))
    } catch { return [System.Environment]::OSVersion.VersionString }
}

# ==== Registry ===============================================================================

function Get-ScancodeMapValue {
    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($script:KbdLayoutKey, $false)
    if ($null -eq $key) { return $null }
    try {
        if (@($key.GetValueNames()) -notcontains 'Scancode Map') { return $null }
        $kind = [string]$key.GetValueKind('Scancode Map')
        $data = $key.GetValue('Scancode Map')
        $bytes = $null
        if ($data -is [byte[]]) { $bytes = $data }
        return [pscustomobject]@{ Kind = $kind; Bytes = $bytes }
    } finally { $key.Close() }
}

function Get-ScancodeMapBytes {
    $map = Get-ScancodeMapValue
    if ($null -eq $map) { return $null }
    return , $map.Bytes
}

function Set-ScancodeMapValue {
    param([Parameter(Mandatory = $true)][byte[]]$Bytes)
    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($script:KbdLayoutKey, $true)
    if ($null -eq $key) { throw "cannot open HKLM\$($script:KbdLayoutKey) for writing" }
    try { $key.SetValue('Scancode Map', $Bytes, [Microsoft.Win32.RegistryValueKind]::Binary) } finally { $key.Close() }
}

function Remove-ScancodeMapValue {
    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($script:KbdLayoutKey, $true)
    if ($null -eq $key) { return }
    try { $key.DeleteValue('Scancode Map', $false) } finally { $key.Close() }
}

# Every value of one key: name, kind, data (formatted for comparison) and the raw data (for a reset).
function Get-ValueSnapshot {
    param([Parameter(Mandatory = $true)][Microsoft.Win32.RegistryKey]$Hive, [Parameter(Mandatory = $true)][string]$SubKey)
    $values = New-Object 'System.Collections.Generic.List[object]'
    $key = $Hive.OpenSubKey($SubKey, $false)
    $exists = ($null -ne $key)
    if ($exists) {
        try {
            foreach ($name in @($key.GetValueNames() | Sort-Object)) {
                $kind = [string]$key.GetValueKind($name)
                $raw = $key.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                $values.Add([pscustomobject]@{ Name = $name; Kind = $kind; Data = (Format-RegistryData -Kind $kind -Data $raw); Raw = $raw })
            }
        } finally { $key.Close() }
    }
    return [pscustomobject]@{ Path = ($Hive.Name + '\' + $SubKey); Exists = $exists; Values = $values.ToArray() }
}

function Get-RegistryState {
    return [pscustomobject]@{
        KeyboardLayout = (Get-ValueSnapshot -Hive ([Microsoft.Win32.Registry]::LocalMachine) -SubKey $script:KbdLayoutKey)
        Toggle         = (Get-ValueSnapshot -Hive ([Microsoft.Win32.Registry]::CurrentUser) -SubKey $script:ToggleKey)
    }
}

function Compare-RegistryState {
    param([Parameter(Mandatory = $true)]$Expected, [Parameter(Mandatory = $true)]$Actual)
    $a = Compare-ValueSnapshot -Expected $Expected.KeyboardLayout -Actual $Actual.KeyboardLayout
    $b = Compare-ValueSnapshot -Expected $Expected.Toggle -Actual $Actual.Toggle
    return , ([string[]](@($a) + @($b)))
}

function Format-RegistryState {
    param([Parameter(Mandatory = $true)]$State)
    $lines = New-Object 'System.Collections.Generic.List[string]'
    foreach ($snap in @($State.KeyboardLayout, $State.Toggle)) {
        $vals = @($snap.Values)
        if (-not $snap.Exists) { $lines.Add($snap.Path + ': (key absent)') }
        elseif ($vals.Count -eq 0) { $lines.Add($snap.Path + ': (no values)') }
        else { foreach ($v in $vals) { $lines.Add(('{0}: "{1}" = {2}:{3}' -f $snap.Path, $v.Name, $v.Kind, $v.Data)) } }
    }
    return , $lines.ToArray()
}

# Puts one key's values back to a snapshot (reset only; the checks never use it).
function Restore-ValueSnapshot {
    param([Microsoft.Win32.RegistryKey]$Hive, [string]$SubKey, $Snapshot)
    $key = $Hive.OpenSubKey($SubKey, $true)
    if ($null -eq $key) {
        if (@($Snapshot.Values).Count -eq 0) { return }
        $key = $Hive.CreateSubKey($SubKey)
    }
    try {
        $keep = @{}
        foreach ($v in @($Snapshot.Values)) {
            $keep[$v.Name] = $true
            $key.SetValue($v.Name, $v.Raw, [Microsoft.Win32.RegistryValueKind]$v.Kind)
        }
        foreach ($name in @($key.GetValueNames())) {
            if (-not $keep.ContainsKey($name)) { $key.DeleteValue($name, $false) }
        }
    } finally { $key.Close() }
}

# ==== Baseline and state =======================================================================

function Get-BaselineDifferences {
    $problems = New-Object 'System.Collections.Generic.List[string]'
    $diff = Compare-RegistryState -Expected $script:Baseline -Actual (Get-RegistryState)
    foreach ($d in $diff) { $problems.Add($d) }
    if (Test-TaskRegistered) { $problems.Add('task ' + $script:TaskName + ' is registered') }
    if (Test-Path -LiteralPath $script:InstallDir) { $problems.Add($script:InstallDir + ' exists') }
    $procs = @(Get-SameHandsProcesses)
    if ($procs.Count -gt 0) { $problems.Add('running: ' + (Format-ProcessList $procs)) }
    return , $problems.ToArray()
}

# Forces the sandbox back to the recorded baseline after a failed cycle, so one failure does not
# cascade into every later check. Each step is independent.
function Reset-ToBaseline {
    param([string]$Reason)
    Write-Log ('reset to the baseline: ' + $Reason)
    try { Stop-SameHandsProcesses } catch { Write-Log ('reset, processes: ' + $_.Exception.Message) }
    try { $null = Invoke-Tool -FilePath $script:Schtasks -ArgumentList @('/Delete', '/TN', $script:TaskName, '/F') -Label 'reset-task-delete' -Encoding oem -TimeoutSeconds 60 }
    catch { Write-Log ('reset, task: ' + $_.Exception.Message) }
    try { if (Test-Path -LiteralPath $script:InstallDir) { Remove-Item -LiteralPath $script:InstallDir -Recurse -Force } }
    catch { Write-Log ('reset, Program Files: ' + $_.Exception.Message) }
    try { Restore-ValueSnapshot -Hive ([Microsoft.Win32.Registry]::LocalMachine) -SubKey $script:KbdLayoutKey -Snapshot $script:Baseline.KeyboardLayout }
    catch { Write-Log ('reset, Keyboard Layout: ' + $_.Exception.Message) }
    try { Restore-ValueSnapshot -Hive ([Microsoft.Win32.Registry]::CurrentUser) -SubKey $script:ToggleKey -Snapshot $script:Baseline.Toggle }
    catch { Write-Log ('reset, Toggle: ' + $_.Exception.Message) }
    try { if (Test-Path -LiteralPath $script:MachineDir) { Remove-Item -LiteralPath $script:MachineDir -Recurse -Force } }
    catch { Write-Log ('reset, journal: ' + $_.Exception.Message) }
    try { if (Test-Path -LiteralPath $script:SetupJournal) { Remove-Item -LiteralPath $script:SetupJournal -Force } }
    catch { Write-Log ('reset, setup journal: ' + $_.Exception.Message) }
}

# Records a failure and resets when the previous cycle did not leave the sandbox at the baseline.
function Confirm-Baseline {
    param([string]$Before)
    if ($script:Aborted -or $null -eq $script:Baseline) { return }
    $problems = Get-BaselineDifferences
    if ($problems.Count -eq 0) { return }
    $evidence = @($problems | ForEach-Object { 'FAIL  ' + $_ }) + @('      the kit reset the sandbox to the baseline before continuing')
    Add-CheckResult -Id ('X-' + $Before) -Name ('the sandbox was back at the baseline before ' + $Before) -Status 'fail' -Evidence $evidence
    Reset-ToBaseline -Reason ('before ' + $Before)
}

function Save-StateSnapshot {
    param([string]$Label)
    $dest = Join-Path $script:StateDir $Label
    $sources = [ordered]@{
        'programdata-samehands'  = $script:ProgramDataDir
        'localappdata-samehands' = (Join-Path $env:LOCALAPPDATA 'samehands')
        'appdata-samehands'      = (Join-Path $env:APPDATA 'samehands')
    }
    foreach ($name in @($sources.Keys)) {
        $src = $sources[$name]
        if (-not (Test-Path -LiteralPath $src)) { continue }
        try {
            $target = Join-Path $dest $name
            $null = New-Item -ItemType Directory -Path $target -Force
            Copy-Item -Path (Join-Path $src '*') -Destination $target -Recurse -Force -ErrorAction Stop
        } catch { Write-Log ('could not copy {0}: {1}' -f $src, $_.Exception.Message) }
    }
}

# ==== Checks ==================================================================================

function New-CheckContext {
    return [pscustomobject]@{ Evidence = (New-Object 'System.Collections.Generic.List[string]'); Failures = 0; Asserts = 0; Last = $false }
}

function Add-Evidence {
    param($Ctx, [string]$Line)
    $Ctx.Evidence.Add('      ' + $Line)
}

# One assertion. $Condition must be a boolean: anything else is reported as a kit error, never
# silently converted.
function Assert-Check {
    param($Ctx, [string]$What, $Condition, [string]$Detail = '')
    $Ctx.Asserts++
    $ok = $false
    if ($Condition -is [bool]) { $ok = $Condition }
    else { $Detail = ('kit error: the condition is a {0}, not a boolean. {1}' -f $(if ($null -eq $Condition) { 'null' } else { $Condition.GetType().Name }), $Detail) }
    if (-not $ok) { $Ctx.Failures++ }
    $Ctx.Last = $ok
    $tag = 'FAIL  '
    if ($ok) { $tag = 'ok    ' }
    $text = $tag + $What
    if ($Detail) { $text += ' -- ' + $Detail }
    $Ctx.Evidence.Add($text)
}

function Add-ToolEvidence {
    param($Ctx, $Run, [int]$MaxLines = 12)
    $code = 'none'
    if ($null -ne $Run.ExitCode) { $code = [string]$Run.ExitCode }
    $timeout = ''
    if ($Run.TimedOut) { $timeout = ' (TIMED OUT)' }
    Add-Evidence $Ctx ('$ {0}  -> exit {1}{2} in {3} s [logs\{4}]' -f $Run.Command, $code, $timeout, $Run.Seconds, $Run.Log)
    $lines = @(($Run.Output -split '\r?\n') | Where-Object { $_.Trim() -ne '' })
    foreach ($l in @($lines | Select-Object -First $MaxLines)) { Add-Evidence $Ctx ('  | ' + $l) }
    if ($lines.Count -gt $MaxLines) { Add-Evidence $Ctx ('  | ... {0} more lines in logs\{1}.out.txt' -f ($lines.Count - $MaxLines), $Run.Log) }
}

function Add-CheckResult {
    param(
        [Parameter(Mandatory = $true)][string]$Id,
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)][ValidateSet('pass', 'fail', 'skip')][string]$Status,
        [string[]]$Evidence = @(),
        [double]$Seconds = 0,
        [string]$Suite = 'kit'
    )
    $okValue = $null
    if ($Status -eq 'pass') { $okValue = $true } elseif ($Status -eq 'fail') { $okValue = $false }
    $script:Checks.Add([pscustomobject]@{
            suite    = $Suite
            id       = $Id
            name     = $Name
            status   = $Status
            ok       = $okValue
            seconds  = [Math]::Round($Seconds, 1)
            evidence = @($Evidence)
        })
    $script:Outcome[$Id] = $Status
    Add-ProgressLine ('{0,-4} {1,-8} {2}' -f $Status.ToUpperInvariant(), $Id, $Name)
    Write-Log ('{0} {1} {2}' -f $Status.ToUpperInvariant(), $Id, $Name)
}

# Runs one check. The body gets a context and records assertions with Assert-Check; its pipeline
# output is ignored. An exception fails the check; a check with no assertion is a kit error.
function Invoke-Check {
    param(
        [Parameter(Mandatory = $true)][string]$Id,
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)][scriptblock]$Body,
        [string[]]$Requires = @()
    )
    if ($script:Aborted) {
        Add-CheckResult -Id $Id -Name $Name -Status 'skip' -Evidence @('      skipped: the run was aborted (' + $script:Aborted + ')')
        return
    }
    $missing = @($Requires | Where-Object { $script:Outcome[$_] -ne 'pass' })
    if ($missing.Count -gt 0) {
        $why = ($missing | ForEach-Object { '{0} ({1})' -f $_, $(if ($script:Outcome[$_]) { $script:Outcome[$_] } else { 'not run' }) }) -join ', '
        Add-CheckResult -Id $Id -Name $Name -Status 'skip' -Evidence @('      skipped: needs ' + $why)
        return
    }
    Write-Log ('---- {0} {1}' -f $Id, $Name)
    $ctx = New-CheckContext
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        $null = & $Body $ctx
    } catch {
        $ctx.Failures++
        $ctx.Evidence.Add('FAIL  exception: ' + $_.Exception.Message)
        $ctx.Evidence.Add('      ' + (($_.InvocationInfo.PositionMessage -replace '\r?\n', ' ') -replace '\s+', ' '))
    }
    if ($ctx.Asserts -eq 0 -and $ctx.Failures -eq 0) {
        $ctx.Failures++
        $ctx.Evidence.Add('FAIL  kit error: the check made no assertion')
    }
    $status = 'fail'
    if ($ctx.Failures -eq 0) { $status = 'pass' }
    Add-CheckResult -Id $Id -Name $Name -Status $status -Evidence $ctx.Evidence.ToArray() -Seconds $sw.Elapsed.TotalSeconds
}

function Assert-ExitZero {
    param($Ctx, $Run, [string]$What = 'exit code 0')
    $code = 'none'
    if ($null -ne $Run.ExitCode) { $code = [string]$Run.ExitCode }
    Assert-Check $Ctx $What ($Run.ExitCode -eq 0 -and -not $Run.TimedOut) ('exit ' + $code)
}

# `check --assume-map active` must exit 0; plain `check` may report only SH6013 (the map is not
# active before a Restart) and must exit 0 or 1.
function Assert-CheckCommand {
    param($Ctx, [string]$Label)
    $r = Invoke-Cli -CliArgs @('check', '--assume-map', 'active') -Label ('check-' + $Label + '-assume-active')
    Add-ToolEvidence $Ctx $r 8
    Assert-ExitZero $Ctx $r 'samehands check --assume-map active exits 0'
    $j = Invoke-Cli -CliArgs @('check', '--format', 'json') -Label ('check-' + $Label + '-json')
    Add-ToolEvidence $Ctx $j 6
    $errors = Get-DiagnosticCodes $j.StdOut 'error'
    $other = @($errors | Where-Object { $_ -ne 'SH6013' })
    $exitOk = ($j.ExitCode -eq 0 -or $j.ExitCode -eq 1) -and -not $j.TimedOut
    Assert-Check $Ctx 'plain samehands check reports no error except SH6013 (the map is not active before a Restart)' ($exitOk -and $other.Count -eq 0) ('errors: ' + ($errors -join ', ') + '; exit ' + [string]$j.ExitCode)
}

function Assert-MapBytes {
    param($Ctx, [string]$ExpectedHex, [string]$What)
    $want = ConvertFrom-HexString $ExpectedHex
    $map = Get-ScancodeMapValue
    if ($null -eq $map) {
        Assert-Check $Ctx ('Scancode Map is ' + $What) $false 'the value does not exist'
        return
    }
    Assert-Check $Ctx 'Scancode Map is REG_BINARY' ($map.Kind -eq 'Binary') $map.Kind
    $have = Format-MapHex $map.Bytes
    Assert-Check $Ctx ('Scancode Map is ' + $What) ($have -ceq (Format-MapHex $want)) ('registry ' + $have)
}

function Assert-Journal {
    param($Ctx, $OriginalHex, [string]$AppliedHex)
    $exists = Test-Path -LiteralPath $script:JournalPath
    Assert-Check $Ctx 'journal.json written' $exists $script:JournalPath
    if (-not $exists) { return }
    $text = [System.IO.File]::ReadAllText($script:JournalPath)
    Add-Evidence $Ctx ('journal: ' + (($text -replace '\s+', ' ').Trim()))
    $journal = $text | ConvertFrom-Json
    $original = Get-PropertyValue $journal 'original' $null
    $applied = Get-PropertyValue $journal 'applied' $null
    if ($null -eq $OriginalHex) {
        Assert-Check $Ctx 'journal original is null (there was no map before)' ($null -eq $original) ([string]$original)
    } else {
        Assert-Check $Ctx 'journal original is the map that was there before' ((ConvertTo-HexKey $original) -ceq (ConvertTo-HexKey $OriginalHex)) ([string]$original)
    }
    Assert-Check $Ctx 'journal applied is the map now in the registry' ((ConvertTo-HexKey $applied) -ceq (ConvertTo-HexKey $AppliedHex)) ([string]$applied)
}

function Assert-BackupReg {
    param($Ctx, [ValidateSet('delete', 'hex')][string]$Expect, [string]$ExpectedHex = '')
    $exists = Test-Path -LiteralPath $script:BackupRegPath
    Assert-Check $Ctx 'backup .reg written next to journal.json' $exists $script:BackupRegPath
    if (-not $exists) { return }
    $reg = ConvertFrom-RegFileBytes ([System.IO.File]::ReadAllBytes($script:BackupRegPath))
    Assert-Check $Ctx 'backup .reg is UTF-16LE with a BOM' $reg.Bom ''
    Assert-Check $Ctx 'backup .reg uses CRLF line endings' $reg.CrLfOnly ''
    Assert-Check $Ctx 'backup .reg starts with "Windows Registry Editor Version 5.00"' $reg.Header ''
    Assert-Check $Ctx 'backup .reg names [HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layout] once' $reg.KeyLine ''
    if ($Expect -eq 'delete') {
        Assert-Check $Ctx 'backup .reg deletes the value ("Scancode Map"=-) because there was none' ($reg.Value -eq 'delete') $reg.Value
    } else {
        $want = Format-MapHex (ConvertFrom-HexString $ExpectedHex)
        $have = ''
        if ($reg.Value -eq 'hex') { $have = Format-MapHex $reg.Data }
        Assert-Check $Ctx 'backup .reg holds the previous map byte for byte' ($reg.Value -eq 'hex' -and $have -ceq $want) ('{0} {1}' -f $reg.Value, $have)
    }
    foreach ($l in @(($reg.Text -split '\r?\n') | Where-Object { $_ -ne '' } | Select-Object -First 6)) { Add-Evidence $Ctx ('  .reg | ' + $l) }
}

function Assert-SameFile {
    param($Ctx, [string]$Actual, [string]$Expected, [string]$What)
    if (-not (Test-Path -LiteralPath $Actual) -or -not (Test-Path -LiteralPath $Expected)) {
        Assert-Check $Ctx $What $false ('missing: ' + $Actual + ' or ' + $Expected)
        return
    }
    $a = (Get-FileHash -Algorithm SHA256 -LiteralPath $Actual).Hash
    $e = (Get-FileHash -Algorithm SHA256 -LiteralPath $Expected).Hash
    $detail = 'sha256 ' + $a.Substring(0, 16)
    if ($a -ne $e) { $detail = ('sha256 {0}, expected {1}' -f $a, $e) }
    Assert-Check $Ctx $What ($a -eq $e) $detail
}

function Assert-RegistryAtBaseline {
    param($Ctx, [string]$What = 'registry is exactly at the baseline (Keyboard Layout and Toggle values)')
    $diff = Compare-RegistryState -Expected $script:Baseline -Actual (Get-RegistryState)
    $detail = 'no difference'
    if ($diff.Count -gt 0) { $detail = $diff -join '; ' }
    Assert-Check $Ctx $What ($diff.Count -eq 0) $detail
}

function Assert-DaemonRunning {
    param($Ctx, [double]$TimeoutSeconds = 10)
    $w = Wait-Until -TimeoutSeconds $TimeoutSeconds -Condition { @(Get-DaemonProcesses).Count -gt 0 }
    Assert-Check $Ctx ('samehandsd runs within {0} s' -f $TimeoutSeconds) $w.Ok ('after {0} s' -f $w.Seconds)
    $procs = @(Get-DaemonProcesses)
    Add-Evidence $Ctx ('processes: ' + (Format-ProcessList $procs))
    $installed = Join-Path $script:InstallDir 'samehandsd.exe'
    $fromInstall = @($procs | Where-Object { (Get-ProcessPath $_) -eq $installed })
    Assert-Check $Ctx 'every samehandsd runs from Program Files\samehands' ($procs.Count -gt 0 -and $fromInstall.Count -eq $procs.Count) $installed
}

function Assert-DaemonStopped {
    param($Ctx, [double]$TimeoutSeconds = 10)
    $w = Wait-Until -TimeoutSeconds $TimeoutSeconds -Condition { @(Get-DaemonProcesses).Count -eq 0 }
    Assert-Check $Ctx ('no samehandsd within {0} s' -f $TimeoutSeconds) $w.Ok ('after {0} s; still running: {1}' -f $w.Seconds, (Format-ProcessList @(Get-DaemonProcesses)))
}

function Write-RunResults {
    $finished = Get-Date
    $all = @($script:Checks.ToArray())
    $passed = @($all | Where-Object { $_.status -eq 'pass' }).Count
    $failed = @($all | Where-Object { $_.status -eq 'fail' }).Count
    $skipped = @($all | Where-Object { $_.status -eq 'skip' }).Count
    $ok = ($null -eq $script:Aborted) -and ($failed -eq 0) -and ($passed -gt 0)
    $result = 'fail'
    if ($ok) { $result = 'pass' }
    $principal = New-Object System.Security.Principal.WindowsPrincipal([System.Security.Principal.WindowsIdentity]::GetCurrent())
    $summary = [ordered]@{
        kit         = 'samehands-sandbox'
        version     = 1
        result      = $result
        started     = $script:StartedAt.ToString('o')
        finished    = $finished.ToString('o')
        seconds     = [Math]::Round(($finished - $script:StartedAt).TotalSeconds)
        commit      = [string](Get-PropertyValue $script:Manifest 'commit' 'unknown')
        dirty       = (Get-PropertyValue $script:Manifest 'dirty' $null)
        environment = [ordered]@{
            os         = (Get-OsDescription)
            powershell = [string]$PSVersionTable.PSVersion
            user       = $env:USERNAME
            elevated   = $principal.IsInRole([System.Security.Principal.WindowsBuiltInRole]::Administrator)
        }
        passed      = $passed
        failed      = $failed
        skipped     = $skipped
        aborted     = $script:Aborted
        e2e         = $script:E2ESummary
        checks      = $all
    }
    $markdownError = $null
    try {
        [System.IO.File]::WriteAllText((Join-Path $script:ResultsDir 'summary.json'), (ConvertTo-Json -InputObject $summary -Depth 8), $script:Utf8)
        $md = New-SummaryMarkdown -Summary ([pscustomobject]$summary)
        [System.IO.File]::WriteAllText((Join-Path $script:ResultsDir 'summary.md'), $md, $script:Utf8)
    } catch {
        $markdownError = $_.Exception.Message
        Write-Log ('could not write the summary: ' + $markdownError)
        $ok = $false
        $result = 'fail'
    }
    $done = [ordered]@{
        finished = $finished.ToString('o')
        result   = $result
        ok       = $ok
        passed   = $passed
        failed   = $failed
        skipped  = $skipped
        aborted  = $script:Aborted
        error    = $markdownError
        summary  = 'summary.json'
    }
    $tmp = $script:DoneFile + '.tmp'
    [System.IO.File]::WriteAllText($tmp, (ConvertTo-Json -InputObject $done -Depth 4), $script:Utf8)
    if (Test-Path -LiteralPath $script:DoneFile) { Remove-Item -LiteralPath $script:DoneFile -Force }
    [System.IO.File]::Move($tmp, $script:DoneFile)
    Write-Log ('result {0}: {1} passed, {2} failed, {3} skipped' -f $result.ToUpperInvariant(), $passed, $failed, $skipped)
    return $ok
}

# ==== The run ===================================================================================

$started = [ordered]@{ started = $script:StartedAt.ToString('o'); user = $env:USERNAME; computer = $env:COMPUTERNAME; powershell = [string]$PSVersionTable.PSVersion; keep_open = [bool]$KeepOpen }
[System.IO.File]::WriteAllText((Join-Path $script:ResultsDir 'started.json'), (ConvertTo-Json -InputObject $started), $script:Utf8)
Write-Log ('Same Hands sandbox kit: stage {0}, work folder {1}, results {2}' -f $Stage, $WorkDir, $script:ResultsDir)

$runOk = $false
try {
    Invoke-Check -Id 'S00' -Name 'sandbox environment, elevation and stage integrity' -Body {
        param($c)
        Assert-Check $c 'on a machine that is thrown away' ($isSandboxAccount -or $isRunner) $env:USERNAME
        $principal = New-Object System.Security.Principal.WindowsPrincipal([System.Security.Principal.WindowsIdentity]::GetCurrent())
        Assert-Check $c 'elevated (admin commands would otherwise wait for a UAC prompt)' ($principal.IsInRole([System.Security.Principal.WindowsBuiltInRole]::Administrator)) ''
        Assert-Check $c '64-bit PowerShell (Program Files and HKLM without redirection)' ([System.Environment]::Is64BitProcess) $env:ProgramFiles
        Add-Evidence $c ('Windows: ' + (Get-OsDescription))
        Add-Evidence $c ('PowerShell ' + $PSVersionTable.PSVersion + ', computer ' + $env:COMPUTERNAME)
        if (Test-Path -LiteralPath $WorkDir) { Remove-Item -LiteralPath $WorkDir -Recurse -Force }
        $null = New-Item -ItemType Directory -Path $WorkDir -Force
        Copy-Item -Path (Join-Path $Stage '*') -Destination $WorkDir -Recurse -Force
        Add-Evidence $c ('copied the stage {0} to {1}' -f $Stage, $WorkDir)
        $manifestPath = Join-Path $WorkDir 'manifest.json'
        Assert-Check $c 'stage manifest present' (Test-Path -LiteralPath $manifestPath) $manifestPath
        if ($c.Last) {
            $script:Manifest = [System.IO.File]::ReadAllText($manifestPath) | ConvertFrom-Json
            Add-Evidence $c ('commit {0} (uncommitted changes: {1}), staged {2}' -f (Get-PropertyValue $script:Manifest 'commit' '?'), (Get-PropertyValue $script:Manifest 'dirty' '?'), (Get-PropertyValue $script:Manifest 'created' '?'))
            $files = Get-PropertyValue $script:Manifest 'files' @()
            Assert-Check $c 'the manifest lists the staged files' (@($files).Count -gt 0) ''
            foreach ($f in @($files)) {
                $rel = [string](Get-PropertyValue $f 'path' '')
                $want = [string](Get-PropertyValue $f 'sha256' '')
                $path = Join-Path $WorkDir $rel
                $have = '(missing)'
                if (Test-Path -LiteralPath $path) { $have = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash }
                $detail = 'sha256 ' + $want
                if ($have -ne $want) { $detail = ('expected {0}, found {1}' -f $want, $have) }
                Assert-Check $c ('staged copy intact: ' + $rel) ($have -eq $want) $detail
            }
        }
        foreach ($required in @('bin\samehands.exe', 'bin\samehandsd.exe', 'bin\samehandsd-e2e.exe', 'bin\samehands-e2e.exe', 'app\samehands-settings.exe', 'scripts\restore-keyboard.ps1', 'scripts\restore-keyboard.cmd')) {
            Assert-Check $c ('present: ' + $required) (Test-Path -LiteralPath (Join-Path $WorkDir $required)) ''
        }
    }
    if ($script:Outcome['S00'] -ne 'pass') { $script:Aborted = 'the sandbox environment or the stage is not usable (S00)' }

    Invoke-Check -Id 'B01' -Name 'baseline: no Scancode Map, no task, nothing installed (values recorded)' -Body {
        param($c)
        $map = Get-ScancodeMapValue
        $mapText = ''
        if ($null -ne $map) { $mapText = $map.Kind + ' ' + (Format-MapHex $map.Bytes) }
        Assert-Check $c 'no Scancode Map value' ($null -eq $map) $mapText
        Assert-Check $c ('task {0} not registered' -f $script:TaskName) (-not (Test-TaskRegistered)) ''
        Assert-Check $c ($script:InstallDir + ' does not exist') (-not (Test-Path -LiteralPath $script:InstallDir)) ''
        $procs = @(Get-SameHandsProcesses)
        Assert-Check $c 'no Same Hands process running' ($procs.Count -eq 0) (Format-ProcessList $procs)
        Assert-Check $c 'no configuration yet (setup must write the starter)' (-not (Test-Path -LiteralPath $script:UserConfig)) $script:UserConfig
        Assert-Check $c 'no Scancode Map journal yet' (-not (Test-Path -LiteralPath $script:JournalPath)) $script:JournalPath
        $script:Baseline = Get-RegistryState
        foreach ($line in (Format-RegistryState -State $script:Baseline)) { Add-Evidence $c ('baseline ' + $line) }
    }
    if (-not $script:Aborted -and $script:Outcome['B01'] -ne 'pass') { $script:Aborted = 'the sandbox did not start from a clean baseline (B01)' }

    # Plain `check` reports SH6013 (error) until a Restart activates the map, and the sandbox can
    # never restart; so exit 0 is asserted with --assume-map active, and plain check may only
    # report that one error.
    Invoke-Check -Id 'C01' -Name 'samehands check exits 0 with the built-in data only (map assumed active)' -Body {
        param($c)
        Assert-CheckCommand $c 'builtin'
    }

    Invoke-Check -Id 'C02' -Name 'samehands explain exits 0' -Body {
        param($c)
        $cases = @('explain|cmd+c', 'explain|opt+cmd+left|--exe|notepad.exe|--assume-map|active', 'explain|cmd+q|--app|explorer|--assume-map|active')
        $n = 0
        foreach ($case in $cases) {
            $n++
            $r = Invoke-Cli -CliArgs ($case -split '\|') -Label ('explain-' + $n)
            Add-ToolEvidence $c $r 8
            Assert-ExitZero $c $r ('exit code 0: Same Hands ' + ($case -replace '\|', ' '))
            Assert-Check $c 'explain printed something' ($r.StdOut.Trim().Length -gt 0) ''
        }
    }

    Invoke-Check -Id 'C03' -Name 'setup writes the starter configuration and nothing in the registry' -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('setup') -Label 'setup'
        Add-ToolEvidence $c $r 20
        Assert-ExitZero $c $r
        $exists = Test-Path -LiteralPath $script:UserConfig
        Assert-Check $c 'wrote %APPDATA%\samehands\samehands.toml' $exists $script:UserConfig
        if ($exists) {
            $written = [System.IO.File]::ReadAllBytes($script:UserConfig)
            $expectedPath = Join-Path $WorkDir 'expected\starter.toml'
            if (Test-Path -LiteralPath $expectedPath) {
                Assert-Check $c 'the file is byte-identical to crates\samehands-cli\src\starter.toml' (Test-BytesEqual $written ([System.IO.File]::ReadAllBytes($expectedPath))) ('{0} bytes' -f $written.Length)
            } else {
                Assert-Check $c 'the file is not empty' ($written.Length -gt 0) ('{0} bytes' -f $written.Length)
            }
        }
        Assert-RegistryAtBaseline $c 'registry unchanged (setup without options writes nothing there)'
    }

    Invoke-Check -Id 'C04' -Name 'setup never overwrites an existing configuration' -Requires @('C03') -Body {
        param($c)
        $original = [System.IO.File]::ReadAllBytes($script:UserConfig)
        $marker = '# Same Hands sandbox kit marker ' + [guid]::NewGuid().ToString('N')
        [System.IO.File]::AppendAllText($script:UserConfig, "`n" + $marker + "`n", $script:Utf8)
        $before = [System.IO.File]::ReadAllBytes($script:UserConfig)
        try {
            $r = Invoke-Cli -CliArgs @('setup') -Label 'setup-again'
            Add-ToolEvidence $c $r 6
            Assert-ExitZero $c $r
            $after = [System.IO.File]::ReadAllBytes($script:UserConfig)
            Assert-Check $c 'the edited file was left byte for byte as it was' (Test-BytesEqual $before $after) $marker
        } finally {
            [System.IO.File]::WriteAllBytes($script:UserConfig, $original)
        }
    }

    Invoke-Check -Id 'C05' -Name 'samehands check exits 0 with the starter configuration (map assumed active)' -Requires @('C03') -Body {
        param($c)
        Assert-CheckCommand $c 'starter'
    }

    Invoke-Check -Id 'C06' -Name 'setup --disable-input-hotkeys turns the language hotkeys off and journals them' -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('setup', '--disable-input-hotkeys') -Label 'setup-disable-input-hotkeys'
        Add-ToolEvidence $c $r 6
        Assert-ExitZero $c $r
        $toggle = Get-ValueSnapshot -Hive ([Microsoft.Win32.Registry]::CurrentUser) -SubKey $script:ToggleKey
        foreach ($name in @('Hotkey', 'Language Hotkey', 'Layout Hotkey')) {
            $v = @($toggle.Values | Where-Object { $_.Name -eq $name })
            $data = '(missing)'
            if ($v.Count -gt 0) { $data = $v[0].Kind + ':' + $v[0].Data }
            Assert-Check $c ('Keyboard Layout\Toggle\' + $name + ' is String:3 (no hotkey)') ($data -ceq 'String:3') $data
        }
        $journal = Test-Path -LiteralPath $script:SetupJournal
        Assert-Check $c 'setup-journal.json written' $journal $script:SetupJournal
        if ($journal) { Add-Evidence $c ('setup journal: ' + (([System.IO.File]::ReadAllText($script:SetupJournal) -replace '\s+', ' ').Trim())) }
        $hklm = Compare-ValueSnapshot -Expected $script:Baseline.KeyboardLayout -Actual (Get-ValueSnapshot -Hive ([Microsoft.Win32.Registry]::LocalMachine) -SubKey $script:KbdLayoutKey)
        Assert-Check $c 'HKLM Keyboard Layout unchanged' ($hklm.Count -eq 0) ($hklm -join '; ')
    }

    Invoke-Check -Id 'C07' -Name 'setup --undo restores the Keyboard Layout\Toggle values exactly' -Requires @('C06') -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('setup', '--undo') -Label 'setup-undo'
        Add-ToolEvidence $c $r 6
        Assert-ExitZero $c $r
        Assert-RegistryAtBaseline $c 'Toggle values (and HKLM) are exactly the baseline'
        $again = Invoke-Cli -CliArgs @('setup', '--undo') -Label 'setup-undo-again'
        Add-ToolEvidence $c $again 6
        Assert-ExitZero $c $again 'a second undo exits 0'
        Assert-RegistryAtBaseline $c 'a second undo changes nothing'
    }

    Invoke-Check -Id 'C08' -Name 'scancode-map apply writes exactly the default map, the journal and the backup .reg' -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('scancode-map', 'apply') -Label 'map-apply'
        Add-ToolEvidence $c $r 20
        Assert-ExitZero $c $r
        Assert-Check $c 'apply tells the user about the backup .reg (the way back without Same Hands)' ($r.StdOut -match '(?i)\.reg\b') ''
        Assert-MapBytes $c $script:DefaultMapHex ('the default map ' + $script:DefaultMapHex)
        Assert-Journal $c $null $script:DefaultMapHex
        Assert-BackupReg $c 'delete'
        $toggle = Compare-ValueSnapshot -Expected $script:Baseline.Toggle -Actual (Get-ValueSnapshot -Hive ([Microsoft.Win32.Registry]::CurrentUser) -SubKey $script:ToggleKey)
        Assert-Check $c 'Toggle values unchanged' ($toggle.Count -eq 0) ($toggle -join '; ')
    }

    Invoke-Check -Id 'C09' -Name 'scancode-map apply a second time changes nothing' -Requires @('C08') -Body {
        param($c)
        $regBefore = (Get-FileHash -Algorithm SHA256 -LiteralPath $script:BackupRegPath).Hash
        $r = Invoke-Cli -CliArgs @('scancode-map', 'apply') -Label 'map-apply-again'
        Add-ToolEvidence $c $r 6
        Assert-ExitZero $c $r
        Assert-MapBytes $c $script:DefaultMapHex 'still the default map'
        Assert-Journal $c $null $script:DefaultMapHex
        $regAfter = '(missing)'
        if (Test-Path -LiteralPath $script:BackupRegPath) { $regAfter = (Get-FileHash -Algorithm SHA256 -LiteralPath $script:BackupRegPath).Hash }
        Assert-Check $c 'the backup .reg was left alone (it must keep the original)' ($regAfter -eq $regBefore) $regAfter
    }

    Invoke-Check -Id 'C10' -Name 'scancode-map status reports that the map waits for a Restart' -Requires @('C08') -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('scancode-map', 'status') -Label 'map-status'
        Add-ToolEvidence $c $r 15
        Assert-ExitZero $c $r
        Assert-Check $c 'says the map waits for a Restart' ($r.StdOut -match '(?i)waiting for a restart|restart[^\r\n]*to activate') ''
        $s = Invoke-Cli -CliArgs @('status') -Label 'status'
        Add-ToolEvidence $c $s 12
        Assert-ExitZero $c $s 'samehands status exits 0'
    }

    Invoke-Check -Id 'C11' -Name 'install copies Same Hands and both restore scripts to Program Files, registers the task, starts samehandsd' -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('install') -Label 'install' -TimeoutSeconds 180
        Add-ToolEvidence $c $r 20
        Assert-ExitZero $c $r
        Assert-Check $c 'install tells the user about restore-keyboard.cmd' ($r.StdOut -match '(?i)restore-keyboard\.cmd') ''
        foreach ($name in @('samehands.exe', 'samehandsd.exe', 'restore-keyboard.ps1', 'restore-keyboard.cmd')) {
            Assert-Check $c ('installed ' + $name) (Test-Path -LiteralPath (Join-Path $script:InstallDir $name)) $script:InstallDir
        }
        Assert-SameFile $c (Join-Path $script:InstallDir 'samehands.exe') (Join-Path $script:Bin 'samehands.exe') 'installed samehands.exe is the staged release build'
        Assert-SameFile $c (Join-Path $script:InstallDir 'samehandsd.exe') (Join-Path $script:Bin 'samehandsd.exe') 'installed samehandsd.exe is the staged release build (not the e2e build)'
        Assert-SameFile $c (Join-Path $script:InstallDir 'restore-keyboard.ps1') (Join-Path $WorkDir 'scripts\restore-keyboard.ps1') 'installed restore-keyboard.ps1 is scripts\restore-keyboard.ps1'
        Assert-SameFile $c (Join-Path $script:InstallDir 'restore-keyboard.cmd') (Join-Path $WorkDir 'scripts\restore-keyboard.cmd') 'installed restore-keyboard.cmd is scripts\restore-keyboard.cmd'
        $installed = @(Get-ChildItem -LiteralPath $script:InstallDir -Force -ErrorAction SilentlyContinue)
        Add-Evidence $c ('installed files: ' + (($installed | ForEach-Object { $_.Name }) -join ', '))
        $e2e = @($installed | Where-Object { $_.Name -like '*e2e*' })
        Assert-Check $c 'no e2e build is installed' ($e2e.Count -eq 0) (($e2e | ForEach-Object { $_.Name }) -join ', ')
        $cmdPath = Join-Path $script:InstallDir 'restore-keyboard.cmd'
        if (Test-Path -LiteralPath $cmdPath) {
            $cmdText = [System.IO.File]::ReadAllText($cmdPath)
            Assert-Check $c 'restore-keyboard.cmd has CRLF line endings (cmd.exe needs them)' (-not [regex]::IsMatch($cmdText, '(?<!\r)\n')) ''
        }
        Assert-Check $c ('task {0} registered' -f $script:TaskName) (Test-TaskRegistered) ''
        $task = Get-TaskDetail
        if ($null -ne $task) {
            Add-Evidence $c ('task action {0} {1}; run level {2}; state {3}' -f $task.Execute, $task.Arguments, $task.RunLevel, $task.State)
            Assert-Check $c 'the task runs the installed samehandsd.exe' ($task.Execute.Trim('"') -eq (Join-Path $script:InstallDir 'samehandsd.exe')) $task.Execute
            Assert-Check $c 'the task runs with highest privileges' ($task.RunLevel -eq 'Highest') $task.RunLevel
        } else {
            Add-Evidence $c 'Get-ScheduledTask is unavailable: the task action was not inspected'
        }
        Assert-DaemonRunning $c 10
    }

    Invoke-Check -Id 'C12' -Name 'stop ends samehandsd and keeps the task' -Requires @('C11') -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('stop') -Label 'stop'
        Add-ToolEvidence $c $r 6
        Assert-ExitZero $c $r
        Assert-DaemonStopped $c 10
        Assert-Check $c 'the task is still registered' (Test-TaskRegistered) ''
    }

    Invoke-Check -Id 'C13' -Name 'start runs the task again' -Requires @('C12') -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('start') -Label 'start'
        Add-ToolEvidence $c $r 6
        Assert-ExitZero $c $r
        Assert-DaemonRunning $c 10
    }

    Invoke-Check -Id 'C14' -Name 'stop again ends samehandsd' -Requires @('C13') -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('stop') -Label 'stop-again'
        Add-ToolEvidence $c $r 6
        Assert-ExitZero $c $r
        Assert-DaemonStopped $c 10
    }

    Invoke-Check -Id 'E01' -Name 'end-to-end driver, all suites (input, windows, safety, recovery)' -Body {
        param($c)
        $running = @(Get-SameHandsProcesses)
        Assert-Check $c 'no Same Hands process runs before the driver starts' ($running.Count -eq 0) (Format-ProcessList $running)
        if ($running.Count -gt 0) { Stop-SameHandsProcesses }
        $out = Join-Path $WorkDir 'e2e-out'
        if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out -Recurse -Force }
        $null = New-Item -ItemType Directory -Path $out -Force
        $driver = Join-Path $script:Bin 'samehands-e2e.exe'
        $r = Invoke-Tool -FilePath $driver -ArgumentList @('run', '--bin', $script:Bin, '--out', $out, '--suite', 'input,windows,safety,recovery') -Label 'e2e-driver' -TimeoutSeconds ($E2ETimeoutMinutes * 60) -Environment @{ SAMEHANDS_E2E_SANDBOX = '1' }
        Add-ToolEvidence $c $r 25
        Assert-Check $c 'driver exit code 0 (1 = a check failed, 2 = refused or set-up failed)' ($r.ExitCode -eq 0 -and -not $r.TimedOut) ('exit ' + [string]$r.ExitCode)
        $dest = Join-Path $script:ResultsDir 'e2e'
        $null = New-Item -ItemType Directory -Path $dest -Force
        Copy-Item -Path (Join-Path $out '*') -Destination $dest -Recurse -Force -ErrorAction SilentlyContinue
        $jsonPath = Join-Path $out 'e2e-report.json'
        $hasJson = Test-Path -LiteralPath $jsonPath
        Assert-Check $c 'e2e-report.json written' $hasJson $jsonPath
        Assert-Check $c 'e2e-report.md written' (Test-Path -LiteralPath (Join-Path $out 'e2e-report.md')) ''
        $summary = [ordered]@{ exit_code = $r.ExitCode; passed = $null; failed = $null; skipped = $null }
        if ($hasJson) {
            $report = [System.IO.File]::ReadAllText($jsonPath) | ConvertFrom-Json
            $script:E2EReport = $report
            $summary.passed = [int](Get-PropertyValue $report 'passed' 0)
            $summary.failed = [int](Get-PropertyValue $report 'failed' 0)
            $summary.skipped = [int](Get-PropertyValue $report 'skipped' 0)
            $listed = Get-PropertyValue $report 'checks' @()
            Add-Evidence $c ('report: {0} passed, {1} failed, {2} skipped, {3} checks listed (folded in below as E2E-nnn)' -f $summary.passed, $summary.failed, $summary.skipped, @($listed).Count)
            Assert-Check $c 'the report has no failed check' ($summary.failed -eq 0) ([string]$summary.failed)
            Assert-Check $c 'the report has passing checks' ($summary.passed -gt 0) ([string]$summary.passed)
        }
        $script:E2ESummary = $summary
        $left = Wait-Until -TimeoutSeconds 10 -Condition { @(Get-SameHandsProcesses).Count -eq 0 }
        Assert-Check $c 'the driver left no Same Hands process running' $left.Ok (Format-ProcessList @(Get-SameHandsProcesses))
        if (-not $left.Ok) { Stop-SameHandsProcesses }
    }
    if ($null -ne $script:E2EReport) {
        $n = 0
        # Assign first: @() around a function that returns an array intact would nest it.
        $e2eChecks = Get-PropertyValue $script:E2EReport 'checks' @()
        foreach ($check in @($e2eChecks)) {
            $n++
            # The driver's explicit status wins (a skip stays a skip); older reports had only ok.
            $statusValue = [string](Get-PropertyValue $check 'status' '')
            $okValue = Get-PropertyValue $check 'ok' $null
            if (@('pass', 'fail', 'skip') -contains $statusValue) {
                $status = $statusValue
            } elseif ($okValue -is [bool]) {
                if ($okValue) { $status = 'pass' } else { $status = 'fail' }
            } else {
                $status = 'skip'
            }
            $evidence = New-Object 'System.Collections.Generic.List[string]'
            foreach ($field in @('expected', 'actual', 'note')) {
                $text = Format-Value (Get-PropertyValue $check $field $null)
                if ($text -ne '') { $evidence.Add(('      {0}: {1}' -f $field, $text)) }
            }
            Add-CheckResult -Suite ('e2e:' + [string](Get-PropertyValue $check 'suite' '?')) -Id ('E2E-{0:D3}' -f $n) -Name ([string](Get-PropertyValue $check 'name' ('check ' + $n))) -Status $status -Evidence $evidence.ToArray()
        }
    }
    Save-StateSnapshot 'after-e2e'

    Invoke-Check -Id 'U01' -Name 'uninstall removes the task and the files and restores the registry exactly to the baseline' -Body {
        param($c)
        $r = Invoke-Cli -CliArgs @('uninstall') -Label 'uninstall' -TimeoutSeconds 180
        Add-ToolEvidence $c $r 20
        Assert-ExitZero $c $r
        Assert-Check $c 'task removed' (-not (Test-TaskRegistered)) $script:TaskName
        $left = @(Get-ChildItem -LiteralPath $script:InstallDir -Force -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
        Assert-Check $c ($script:InstallDir + ' removed') (-not (Test-Path -LiteralPath $script:InstallDir)) ('left: ' + ($left -join ', '))
        $procs = @(Get-SameHandsProcesses)
        Assert-Check $c 'no Same Hands process running' ($procs.Count -eq 0) (Format-ProcessList $procs)
        Assert-RegistryAtBaseline $c
        Assert-Check $c 'the configuration in %APPDATA%\samehands was kept' (Test-Path -LiteralPath $script:UserConfig) $script:UserConfig
    }

    Confirm-Baseline 'U02'
    Invoke-Check -Id 'U02' -Name 'turn-on as the app does it, with planted variables; then the installed samehands.exe removes itself' -Body {
        param($c)
        # As the download is: the programs in one folder, the settings app with them.
        $download = Join-Path $WorkDir 'download'
        $null = New-Item -ItemType Directory -Path $download -Force
        foreach ($f in @('bin\samehands.exe', 'bin\samehandsd.exe', 'app\samehands-settings.exe')) { Copy-Item -LiteralPath (Join-Path $WorkDir $f) -Destination $download -Force }
        $planted = Join-Path $WorkDir 'planted'
        $variables = @{}
        foreach ($v in @('ProgramFiles', 'ProgramW6432', 'ProgramData', 'ALLUSERSPROFILE', 'SystemDrive', 'USERNAME')) { $variables[$v] = $planted }
        $r = Invoke-Tool -FilePath (Join-Path $download 'samehands.exe') -ArgumentList @('turn-on') -Label 'turn-on-planted' -TimeoutSeconds 180 -Environment $variables
        Add-ToolEvidence $c $r 25
        Assert-ExitZero $c $r 'turn-on exit code 0'
        Assert-Check $c 'nothing went where the variables point' (-not (Test-Path -LiteralPath $planted)) $planted
        foreach ($name in @('samehands.exe', 'samehandsd.exe', 'samehands-settings.exe')) {
            Assert-Check $c ('installed ' + $name) (Test-Path -LiteralPath (Join-Path $script:InstallDir $name)) $script:InstallDir
        }
        Assert-MapBytes $c $script:DefaultMapHex 'the default map'
        Assert-DaemonRunning $c 10
        $link = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Same Hands.lnk'
        $target = '(no link)'
        if (Test-Path -LiteralPath $link) { $target = [string](New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath }
        Assert-Check $c 'the Start menu opens the installed settings app' ($target -eq (Join-Path $script:InstallDir 'samehands-settings.exe')) $target
        $state = Join-Path $script:ProgramDataDir $env:USERNAME
        $who = '(missing)'
        if (Test-Path -LiteralPath $state) { $who = (((Get-Acl -LiteralPath $state).Access | ForEach-Object { [string]$_.IdentityReference }) | Sort-Object -Unique) -join ', ' }
        Assert-Check $c 'other accounts cannot read the logs and settings of this one' ($who -ne '(missing)' -and $who -notmatch '(?i)BUILTIN\\Users|Everyone|Authenticated') $who

        $u = Invoke-Tool -FilePath (Join-Path $script:InstallDir 'samehands.exe') -ArgumentList @('uninstall') -Label 'uninstall-itself' -TimeoutSeconds 180
        Add-ToolEvidence $c $u 20
        Assert-ExitZero $c $u 'uninstall exit code 0'
        $left = @(Get-ChildItem -LiteralPath $script:InstallDir -Force -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
        Assert-Check $c 'only the program that ran the command is left, under another name' (($left -join ', ') -eq 'samehands.old.exe') ($left -join ', ')
        $manager = Get-ItemProperty -LiteralPath 'Registry::HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Session Manager' -ErrorAction SilentlyContinue
        # Assign first: @() around a function that returns an array intact would nest it.
        $pending = Get-PropertyValue $manager 'PendingFileRenameOperations' @()
        $pending = @($pending) -join ' '
        Assert-Check $c 'Windows deletes that file and the folder at the restart' ($pending.Contains($script:InstallDir + '\samehands.old.exe') -and $pending.TrimEnd().EndsWith($script:InstallDir)) $pending
        Assert-Check $c 'the Start menu entry is gone' (-not (Test-Path -LiteralPath $link)) $link
        Assert-Check $c 'task removed' (-not (Test-TaskRegistered)) $script:TaskName
        Assert-RegistryAtBaseline $c
        # What the restart does, for the checks that follow.
        if (($left -join ', ') -eq 'samehands.old.exe') { Remove-Item -LiteralPath $script:InstallDir -Recurse -Force }
    }

    Confirm-Baseline 'U03'
    Invoke-Check -Id 'U03' -Name 'a turn-on that fails takes back its own map, and never one of another tool' -Body {
        param($c)
        # A file where the folder of the programs has to go: the installation cannot work.
        $null = New-Item -ItemType File -Path $script:InstallDir
        try {
            $r = Invoke-Cli -CliArgs @('turn-on') -Label 'turn-on-fails' -TimeoutSeconds 180
            Add-ToolEvidence $c $r 25
            Assert-Check $c 'turn-on fails' ($null -ne $r.ExitCode -and $r.ExitCode -ne 0 -and -not $r.TimedOut) ('exit ' + [string]$r.ExitCode)
            Assert-RegistryAtBaseline $c 'the map that it had written is gone'
            $s = Invoke-Cli -CliArgs @('scancode-map', 'status') -Label 'status-after-failure'
            Add-ToolEvidence $c $s
            Assert-Check $c 'nothing waits for a restart' ($s.Output -match '(?m)^\s*state\s+not installed') ''

            Set-ScancodeMapValue -Bytes (ConvertFrom-HexString $script:DefaultMapHex)
            Add-Evidence $c 'another tool wrote the same map as Same Hands would'
            $r = Invoke-Cli -CliArgs @('turn-on') -Label 'turn-on-fails-foreign' -TimeoutSeconds 180
            Add-ToolEvidence $c $r 25
            Assert-Check $c 'turn-on fails again' ($null -ne $r.ExitCode -and $r.ExitCode -ne 0 -and -not $r.TimedOut) ('exit ' + [string]$r.ExitCode)
            Assert-MapBytes $c $script:DefaultMapHex 'still there: it is not from Same Hands'
        } finally {
            Remove-ScancodeMapValue
            Remove-Item -LiteralPath $script:InstallDir -Force
        }
        Assert-RegistryAtBaseline $c
    }

    Confirm-Baseline 'F01'
    Invoke-Check -Id 'F01' -Name 'foreign map: apply merges it, the backup .reg keeps it, uninstall restores it exactly' -Body {
        param($c)
        Assert-RegistryAtBaseline $c 'starts at the baseline'
        Set-ScancodeMapValue -Bytes (ConvertFrom-HexString $script:ForeignMapHex)
        Add-Evidence $c ('wrote a foreign map (Caps Lock -> Left Ctrl): ' + $script:ForeignMapHex)
        $r = Invoke-Cli -CliArgs @('scancode-map', 'apply') -Label 'foreign-apply'
        Add-ToolEvidence $c $r
        Assert-ExitZero $c $r 'apply exit code 0'
        $bytes = Get-ScancodeMapBytes
        $decoded = ConvertFrom-ScancodeMapBytes $bytes
        Assert-Check $c 'the written map is well formed' $decoded.Valid $decoded.Error
        Assert-Check $c 'the written map holds both entries (E05B->E01D and the foreign 003A->001D)' (($decoded.Entries -join ',') -ceq ($script:MergedEntries -join ',')) ('entries ' + ($decoded.Entries -join ', ') + '; registry ' + (Format-MapHex $bytes))
        Assert-Journal $c $script:ForeignMapHex (ConvertTo-HexString $bytes)
        Assert-BackupReg $c 'hex' $script:ForeignMapHex
        $u = Invoke-Cli -CliArgs @('uninstall') -Label 'foreign-uninstall' -TimeoutSeconds 180
        Add-ToolEvidence $c $u 10
        Assert-ExitZero $c $u 'uninstall exit code 0'
        Assert-MapBytes $c $script:ForeignMapHex 'the foreign map again, byte for byte'
        Remove-ScancodeMapValue
        Add-Evidence $c 'deleted the foreign map'
        Assert-RegistryAtBaseline $c 'back at the baseline after deleting it'
    }

    Confirm-Baseline 'F02'
    Invoke-Check -Id 'F02' -Name 'scancode-map remove without a journal refuses a foreign map and deletes it only with --force' -Body {
        param($c)
        Assert-RegistryAtBaseline $c 'starts at the baseline'
        foreach ($p in @($script:JournalPath, $script:BackupRegPath)) { if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Force } }
        Assert-Check $c 'no journal.json and no backup .reg' (-not (Test-Path -LiteralPath $script:JournalPath) -and -not (Test-Path -LiteralPath $script:BackupRegPath)) $script:MachineDir
        Set-ScancodeMapValue -Bytes (ConvertFrom-HexString $script:ForeignMapHex)
        Add-Evidence $c ('wrote a foreign map (Caps Lock -> Left Ctrl): ' + $script:ForeignMapHex)
        $r = Invoke-Cli -CliArgs @('scancode-map', 'remove') -Label 'remove-foreign'
        Add-ToolEvidence $c $r 10
        Assert-Check $c 'remove refuses with a nonzero exit code' ($null -ne $r.ExitCode -and $r.ExitCode -ne 0 -and -not $r.TimedOut) ('exit ' + [string]$r.ExitCode)
        Assert-Check $c 'the refusal points to --force' ($r.Output -match '--force') ''
        Assert-MapBytes $c $script:ForeignMapHex 'still the foreign map (nothing deleted)'
        $f = Invoke-Cli -CliArgs @('scancode-map', 'remove', '--force') -Label 'remove-foreign-force'
        Add-ToolEvidence $c $f 10
        Assert-ExitZero $c $f 'remove --force exit code 0'
        Assert-Check $c 'remove --force deleted the value' ($null -eq (Get-ScancodeMapValue)) ''
        Assert-RegistryAtBaseline $c
    }

    Confirm-Baseline 'R01'
    Invoke-Check -Id 'R01' -Name 'restore-keyboard.ps1 -NonInteractive stops Same Hands, deletes the task and restores the registry' -Body {
        param($c)
        Assert-RegistryAtBaseline $c 'starts at the baseline'
        $a = Invoke-Cli -CliArgs @('scancode-map', 'apply') -Label 'restore-cycle-apply'
        Add-ToolEvidence $c $a 4
        Assert-ExitZero $c $a 'apply exit code 0'
        Assert-MapBytes $c $script:DefaultMapHex 'the default map'
        $i = Invoke-Cli -CliArgs @('install') -Label 'restore-cycle-install' -TimeoutSeconds 180
        Add-ToolEvidence $c $i 4
        Assert-ExitZero $c $i 'install exit code 0'
        Assert-DaemonRunning $c 10
        $h = Invoke-Cli -CliArgs @('setup', '--disable-input-hotkeys') -Label 'restore-cycle-disable-hotkeys'
        Add-ToolEvidence $c $h 2
        Assert-ExitZero $c $h 'setup --disable-input-hotkeys exit code 0 (the script must restore them too)'
        $restorePs1 = Join-Path $script:InstallDir 'restore-keyboard.ps1'
        Assert-Check $c 'the installed restore script exists' (Test-Path -LiteralPath $restorePs1) $restorePs1
        $logsBefore = @(Get-RestoreLogs)
        $powershell = Join-Path $PSHOME 'powershell.exe'
        $r = Invoke-Tool -FilePath $powershell -ArgumentList @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', $restorePs1, '-NonInteractive', '-User', $env:USERNAME, '-LocalAppData', $env:LOCALAPPDATA) -Label 'restore-keyboard' -TimeoutSeconds 300 -Encoding oem
        Add-ToolEvidence $c $r 30
        Assert-Check $c 'restore script exit code 0 (1 = partly done, 2 = failed)' ($r.ExitCode -eq 0 -and -not $r.TimedOut) ('exit ' + [string]$r.ExitCode)
        Assert-DaemonStopped $c 10
        Assert-Check $c 'task deleted' (-not (Test-TaskRegistered)) $script:TaskName
        Assert-RegistryAtBaseline $c 'registry is exactly at the baseline (map removed, input-language hotkeys restored)'
        Assert-Check $c 'the script tells the user to Restart' ($r.Output -match '(?i)restart') ''
        $newLogs = @(Get-RestoreLogs | Where-Object { $logsBefore -notcontains $_ })
        Assert-Check $c 'wrote a restore log in %ProgramData%\samehands' ($newLogs.Count -gt 0) (($newLogs | ForEach-Object { Split-Path -Leaf $_ }) -join ', ')
        foreach ($log in $newLogs) { Copy-Item -LiteralPath $log -Destination (Join-Path $script:LogDir (Split-Path -Leaf $log)) -Force -ErrorAction SilentlyContinue }
    }

    Invoke-Check -Id 'R02' -Name 'uninstall after the restore script removes the files and leaves the registry at the baseline' -Body {
        param($c)
        $u = Invoke-Cli -CliArgs @('uninstall') -Label 'restore-cycle-uninstall' -TimeoutSeconds 180
        Add-ToolEvidence $c $u 12
        Assert-ExitZero $c $u
        Assert-Check $c ($script:InstallDir + ' removed') (-not (Test-Path -LiteralPath $script:InstallDir)) ''
        Assert-Check $c 'task not registered' (-not (Test-TaskRegistered)) ''
        Assert-RegistryAtBaseline $c
    }

    Confirm-Baseline 'G01'
    Invoke-Check -Id 'G01' -Name 'importing the backup .reg (what a double-click does) restores the original state' -Body {
        param($c)
        Assert-RegistryAtBaseline $c 'starts at the baseline'
        $a = Invoke-Cli -CliArgs @('scancode-map', 'apply') -Label 'reg-cycle-apply'
        Add-ToolEvidence $c $a 4
        Assert-ExitZero $c $a 'apply exit code 0'
        Assert-MapBytes $c $script:DefaultMapHex 'the default map'
        Assert-BackupReg $c 'delete'
        $r = Invoke-Tool -FilePath (Join-Path $script:System32 'reg.exe') -ArgumentList @('import', $script:BackupRegPath) -Label 'reg-import-backup' -Encoding oem
        Add-ToolEvidence $c $r 4
        Assert-ExitZero $c $r 'reg import exit code 0'
        Assert-Check $c 'the Scancode Map value is gone' ($null -eq (Get-ScancodeMapValue)) ''
        Assert-RegistryAtBaseline $c
    }

    Save-StateSnapshot 'before-purge'
    Invoke-Check -Id 'G02' -Name 'uninstall --purge after a manual .reg restore keeps the registry at the baseline' -Body {
        param($c)
        $u = Invoke-Cli -CliArgs @('uninstall', '--purge') -Label 'final-uninstall-purge' -TimeoutSeconds 180
        Add-ToolEvidence $c $u 12
        Assert-ExitZero $c $u
        Assert-RegistryAtBaseline $c
        $userState = Join-Path $script:ProgramDataDir $env:USERNAME
        Assert-Check $c '--purge removed %ProgramData%\samehands\<user>' (-not (Test-Path -LiteralPath $userState)) $userState
    }

    Invoke-Check -Id 'Z01' -Name 'end state equals the baseline' -Body {
        param($c)
        Assert-RegistryAtBaseline $c
        Assert-Check $c 'no Scancode Map value' ($null -eq (Get-ScancodeMapValue)) ''
        Assert-Check $c 'task not registered' (-not (Test-TaskRegistered)) $script:TaskName
        Assert-Check $c ($script:InstallDir + ' absent') (-not (Test-Path -LiteralPath $script:InstallDir)) ''
        $procs = @(Get-SameHandsProcesses)
        Assert-Check $c 'no Same Hands process running' ($procs.Count -eq 0) (Format-ProcessList $procs)
        foreach ($dir in @((Join-Path $env:APPDATA 'samehands'), (Join-Path $env:LOCALAPPDATA 'samehands'), $script:ProgramDataDir)) {
            if (Test-Path -LiteralPath $dir) {
                $names = @(Get-ChildItem -LiteralPath $dir -Recurse -Force -File -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName.Substring($dir.Length + 1) })
                Add-Evidence $c ('left by design: {0} [{1}]' -f $dir, ($names -join ', '))
            }
        }
    }
} catch {
    if (-not $script:Aborted) { $script:Aborted = 'kit error: ' + $_.Exception.Message }
    Write-Log ('kit error: ' + $_.Exception.Message + ' ' + (($_.InvocationInfo.PositionMessage -replace '\r?\n', ' ') -replace '\s+', ' '))
} finally {
    try { Save-StateSnapshot 'end' } catch { Write-Log ('state snapshot: ' + $_.Exception.Message) }
    try { $runOk = Write-RunResults } catch { Write-Log ('could not write the results: ' + $_.Exception.Message) }
}

if ($KeepOpen) {
    Write-Log ('done; the sandbox stays open (-KeepOpen). The binaries are in {0}; close the sandbox window to discard everything.' -f $script:Bin)
} else {
    Write-Log 'done; shutting the sandbox down in 5 s'
    & (Join-Path $script:System32 'shutdown.exe') /s /t 5
}
if ($runOk) { exit 0 }
exit 1
