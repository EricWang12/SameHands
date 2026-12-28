<#
.SYNOPSIS
    Put the keyboard back to normal without Same Hands' own binaries.

.DESCRIPTION
    Stops a running Same Hands daemon, removes its logon task, restores the Windows "Scancode Map"
    registry value from the backup .reg (or the journal) that `samehands scancode-map apply` wrote
    (parsed and validated, never imported blindly; only files owned by Administrators or SYSTEM count),
    and restores the Windows input-language hotkeys that `samehands setup --disable-input-hotkeys`
    turned off. It elevates through UAC when needed. It never touches your Same Hands configuration
    in %APPDATA%\samehands.

    After it runs, Restart Windows (Start > Power > Restart, not Shut down) to finish.

.NOTES
    Exit codes: 0 everything done, 1 done in part (some step needs your attention),
    2 the Scancode Map could not be restored.
#>
[CmdletBinding()]
param(
    # Never prompt. Fail (exit 2) instead of asking for elevation when not already admin.
    [switch]$NonInteractive,
    # After restoring, restart Windows following a 10-second countdown that any key cancels.
    [switch]$Restart,
    # The logged-on user whose daemon, task and hotkeys to restore. The .cmd wrapper passes this
    # before elevation, because elevation can switch to a different administrator account.
    [string]$User,
    # That user's %LOCALAPPDATA% (holds setup-journal.json). Passed before elevation for the same
    # reason.
    [string]$LocalAppData,
    # Internal: set when the script relaunched itself elevated, so it keeps its window open.
    [switch]$Relaunched
)

# First of all: only the modules that came with PowerShell. The user's own folder for modules comes before
# them, and any program of the user could put a "New-Object" there that then runs as administrator.
$env:PSModulePath = "$PSHOME\Modules"

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
# Native (reg.exe, schtasks.exe) non-zero exits are handled via $LASTEXITCODE, not as terminating
# errors (matters on PowerShell 7.3+; harmless on Windows PowerShell 5.1).
$PSNativeCommandUseErrorActionPreference = $false

# Capture the caller's identity before any elevation, then carry it across a relaunch.
if ([string]::IsNullOrEmpty($User)) { $User = $env:USERNAME }
if ([string]::IsNullOrEmpty($LocalAppData)) { $LocalAppData = $env:LOCALAPPDATA }

$KeyLayout = 'HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layout'
$MapValue = 'Scancode Map'

# Where Windows keeps its programs and %ProgramData%, from Windows and its registry: the user's programs can
# change the variables with these names, also for a process that runs as administrator.
$System32 = [Environment]::SystemDirectory

function Get-ProgramDataFolder {
    $named = $null
    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList')
    if ($null -ne $key) {
        $named = [string]$key.GetValue('ProgramData', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $key.Dispose()
    }
    $drive = $System32.Substring(0, 2)
    $folder = $named -replace '^%SystemDrive%', $drive
    if ($folder -match '^[A-Za-z]:\\[^%]+$') { return $folder }
    return "$drive\ProgramData"
}
$ProgramData = Get-ProgramDataFolder

function Test-Admin {
    $identity = [System.Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object System.Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([System.Security.Principal.WindowsBuiltInRole]::Administrator)
}

# --- Elevation -------------------------------------------------------------------------------
if (-not (Test-Admin)) {
    if ($NonInteractive) {
        Write-Error 'restore-keyboard needs administrator rights, and -NonInteractive was set. Run it from an elevated prompt.'
        exit 2
    }
    try {
        $psExe = (Get-Process -Id $PID).Path
        if ([string]::IsNullOrEmpty($psExe)) { $psExe = 'powershell.exe' }
        $argList = @(
            '-NoProfile', '-ExecutionPolicy', 'Bypass',
            '-File', ('"{0}"' -f $PSCommandPath),
            '-User', ('"{0}"' -f $User),
            '-LocalAppData', ('"{0}"' -f $LocalAppData),
            '-Relaunched'
        )
        if ($Restart) { $argList += '-Restart' }
        Start-Process -FilePath $psExe -ArgumentList $argList -Verb RunAs | Out-Null
        exit 0
    } catch {
        Write-Error "Could not elevate: $($_.Exception.Message)"
        exit 2
    }
}

# True when the file is owned by BUILTIN\Administrators, SYSTEM, or the account this elevated
# script runs as (compared by SID, so it works in every language). Same Hands writes its journal and
# backup only from an elevated process, which owns them as Administrators (or as the creating
# admin account where the "default owner" policy says so). A file in that folder owned by anyone
# else may have been planted by a standard user (%ProgramData% subfolders are writable by Users
# unless locked down), and this script runs elevated. The -User parameter is deliberately not
# trusted: it comes from the unelevated caller.
function Test-TrustedOwner {
    param([string]$Path)
    try {
        $sid = (Get-Acl -LiteralPath $Path).GetOwner([System.Security.Principal.SecurityIdentifier]).Value
        $me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
        return ($sid -eq 'S-1-5-32-544' -or $sid -eq 'S-1-5-18' -or $sid -eq $me)
    } catch {
        return $false
    }
}

# --- Logging ---------------------------------------------------------------------------------
$logDir = Join-Path $ProgramData 'samehands'
# Same Hands makes this folder, with rights that keep other programs out. Without it there is no log: one
# made here could be filled by anybody, and Same Hands would trust it later.
$script:LogFile = $null
if ((Test-Path -LiteralPath $logDir) -and (Test-TrustedOwner -Path $logDir)) {
    $script:LogFile = Join-Path $logDir ('restore-{0}.log' -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
}
$script:Problems = New-Object System.Collections.ArrayList

function Write-Step {
    param([string]$Message)
    $line = '{0}  {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $Message
    Write-Host $line
    if ($script:LogFile) { try { Add-Content -LiteralPath $script:LogFile -Value $line -Encoding UTF8 } catch { } }
}

function Add-Problem {
    param([string]$Message)
    [void]$script:Problems.Add($Message)
    Write-Step "  ! $Message"
}

# Run reg.exe or schtasks.exe and return its exit code and output lines. Windows PowerShell 5.1
# turns every stderr line of a redirected native command into a terminating error while
# $ErrorActionPreference is Stop, and reg.exe prints even "The operation completed successfully"
# on stderr, so success is judged by the exit code alone, with Continue in effect for the call.
function Invoke-Native {
    param([string]$FilePath, [string[]]$Arguments)
    $FilePath = Join-Path $System32 $FilePath
    $saved = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $lines = @(& $FilePath @Arguments 2>&1 | ForEach-Object { [string]$_ })
        return [pscustomobject]@{ Code = $LASTEXITCODE; Output = $lines }
    } finally {
        $ErrorActionPreference = $saved
    }
}

# A Scancode Map value as hex: 4-byte version 0, 4-byte flags 0, 4-byte count N (entries plus the
# terminator), then the entries. The same rule as Same Hands' own decoder (ScancodeMap::decode), so
# every original Same Hands journals or backs up is accepted. Returns the bytes, or $null.
function ConvertTo-ScancodeMapBytes {
    param([string]$Hex)
    $clean = ($Hex -replace '[\s,]', '')
    if ($clean.Length -eq 0 -or $clean.Length % 2 -ne 0 -or $clean -notmatch '^[0-9A-Fa-f]+$') { return $null }
    $bytes = New-Object byte[] ($clean.Length / 2)
    for ($i = 0; $i -lt $bytes.Length; $i++) { $bytes[$i] = [Convert]::ToByte($clean.Substring($i * 2, 2), 16) }
    if ($bytes.Length -lt 16) { return $null }
    for ($i = 0; $i -lt 8; $i++) { if ($bytes[$i] -ne 0) { return $null } }
    $count = [BitConverter]::ToUInt32($bytes, 8)
    if ($count -eq 0 -or $bytes.Length -lt (12 + 4 * [long]$count)) { return $null }
    return ,$bytes
}

# The mapping entries of a valid map (as ConvertTo-ScancodeMapBytes returns it), as hex strings.
function Get-MapEntries {
    param([byte[]]$Bytes)
    $count = [BitConverter]::ToUInt32($Bytes, 8)
    $list = New-Object System.Collections.Generic.List[string]
    for ($i = 0; $i -lt $count - 1; $i++) { $list.Add([BitConverter]::ToString($Bytes, 12 + 4 * $i, 4)) }
    return ,$list.ToArray()
}

# What the map restore may do, from the trusted journal (or $null) and the current value (or $null):
# 'restore' (Same Hands' applied map is in the registry: put the original back), 'not-applied' (the
# journal records nothing applied: Same Hands has nothing to undo), 'changed' (Same Hands' map is no
# longer there: something already changed it back; writing the original now could delete or bring
# back a map that is not Same Hands'), or 'unknown' (no usable journal: use the backup alone).
function Get-RestoreDecision {
    param($Journal, [byte[]]$Current)
    if ($null -eq $Journal) { return 'unknown' }
    $applied = $null
    if ($Journal.PSObject.Properties.Name -contains 'applied') { $applied = $Journal.applied }
    if ([string]::IsNullOrEmpty([string]$applied)) { return 'not-applied' }
    $ours = ConvertTo-ScancodeMapBytes -Hex ([string]$applied)
    if ($null -eq $ours) { return 'unknown' }
    if ($null -eq $Current) { return 'changed' }
    $cur = ConvertTo-ScancodeMapBytes -Hex (($Current | ForEach-Object { $_.ToString('X2') }) -join '')
    if ($null -eq $cur) { return 'changed' }
    $curEntries = Get-MapEntries -Bytes $cur
    foreach ($e in (Get-MapEntries -Bytes $ours)) {
        if ($curEntries -notcontains $e) { return 'changed' }
    }
    return 'restore'
}

# Parse Same Hands' backup .reg strictly instead of importing it: it must hold exactly the
# Keyboard Layout key and its "Scancode Map" value (a valid map, or "=-" for none) and nothing
# else, so a tampered file can never write anything else into the registry. Returns
# @{ Kind = 'delete' } or @{ Kind = 'set'; Hex = '<hex>' }, or $null when the file is not that.
function Read-BackupReg {
    param([string]$Path)
    try {
        $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::Unicode)
    } catch {
        return $null
    }
    $text = $text.TrimStart([char]0xFEFF)
    # Join regedit-style continuation lines ("...,\" + newline + indented rest).
    $text = [regex]::Replace($text, '\\\r?\n[ \t]*', '')
    $lines = @($text -split '\r?\n' | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    if ($lines.Count -ne 3) { return $null }
    if ($lines[0] -ne 'Windows Registry Editor Version 5.00') { return $null }
    if ($lines[1] -ne '[HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layout]') { return $null }
    if ($lines[2] -eq '"Scancode Map"=-') { return @{ Kind = 'delete' } }
    $m = [regex]::Match($lines[2], '^"Scancode Map"=hex:([0-9A-Fa-f]{2}(,[0-9A-Fa-f]{2})*)$')
    if (-not $m.Success) { return $null }
    $bytes = ConvertTo-ScancodeMapBytes -Hex $m.Groups[1].Value
    if ($null -eq $bytes) { return $null }
    return @{ Kind = 'set'; Hex = (($bytes | ForEach-Object { $_.ToString('X2') }) -join '') }
}

# Write (or delete) the one registry value. Returns 'restored' or 'failed'.
function Set-ScancodeMap {
    param([string]$Kind, [string]$Hex, [string]$Source)
    if ($Kind -eq 'delete') {
        $r = Invoke-Native -FilePath 'reg.exe' -Arguments @('delete', $KeyLayout, '/v', $MapValue, '/f')
        # Exit 1 means the value was already absent, which is the state to restore.
        if ($r.Code -eq 0 -or $r.Code -eq 1) {
            Write-Step "Restored from the $Source`: the Scancode Map value is removed (there was none before)."
            return 'restored'
        }
    } else {
        $r = Invoke-Native -FilePath 'reg.exe' -Arguments @('add', $KeyLayout, '/v', $MapValue, '/t', 'REG_BINARY', '/d', $Hex, '/f')
        if ($r.Code -eq 0) {
            Write-Step "Restored the original Scancode Map from the $Source."
            return 'restored'
        }
    }
    Write-Step ("reg.exe failed (exit {0}): {1}" -f $r.Code, ($r.Output -join ' '))
    return 'failed'
}

Write-Step "restore-keyboard starting (user $User)."
if ($script:LogFile) { Write-Step "Log: $($script:LogFile)" }

# --- 1. Signal the stop event ----------------------------------------------------------------
try {
    $eventName = "Local\samehandsd-shutdown-$User"
    $evt = [System.Threading.EventWaitHandle]::OpenExisting($eventName)
    [void]$evt.Set()
    $evt.Dispose()
    Write-Step "Signalled the stop event ($eventName)."
} catch {
    Write-Step 'No running daemon stop event (Same Hands is probably not running). Continuing.'
}

# --- 2. End the logon task, wait, then force-stop any remaining daemon ------------------------
try {
    $r = Invoke-Native -FilePath 'schtasks.exe' -Arguments @('/End', '/TN', '\samehands\samehandsd')
    if ($r.Code -eq 0) {
        Write-Step 'Asked the logon task to end.'
    } else {
        Write-Step 'The logon task was not running or not present (that is fine).'
    }
} catch {
    Write-Step 'The logon task was not present (that is fine).'
}
try {
    $deadline = (Get-Date).AddSeconds(5)
    while ((Get-Date) -lt $deadline) {
        $running = @(Get-Process -Name 'samehandsd' -ErrorAction SilentlyContinue)
        if ($running.Count -eq 0) { break }
        Start-Sleep -Milliseconds 250
    }
    $running = @(Get-Process -Name 'samehandsd' -ErrorAction SilentlyContinue)
    if ($running.Count -gt 0) {
        foreach ($p in $running) {
            Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
        }
        Write-Step "Force-stopped $($running.Count) samehandsd process(es)."
    } else {
        Write-Step 'The Same Hands daemon is not running.'
    }
} catch {
    Add-Problem "Could not stop the daemon: $($_.Exception.Message)"
}

# --- 3. Delete the logon task ----------------------------------------------------------------
try {
    $r = Invoke-Native -FilePath 'schtasks.exe' -Arguments @('/Delete', '/TN', '\samehands\samehandsd', '/F')
    if ($r.Code -eq 0) {
        Write-Step 'Deleted the logon task.'
    } else {
        Write-Step 'No logon task to delete.'
    }
} catch {
    Add-Problem "Could not delete the logon task: $($_.Exception.Message)"
}

# --- 4. Restore the Scancode Map -------------------------------------------------------------
# Order: the backup .reg (exact original) first, then the journal's original hex, then leave it be.
$backupReg = Join-Path $ProgramData 'samehands\machine\scancode-map-original.reg'
$journal = Join-Path $ProgramData 'samehands\machine\journal.json'
$mapResult = 'none'   # one of: restored, none, manual, failed

function Restore-FromJournal {
    param([string]$JournalPath)
    if (-not (Test-TrustedOwner -Path $JournalPath)) {
        Add-Problem "Ignored $JournalPath`: it is not owned by Administrators or SYSTEM, so Same Hands did not write it."
        return 'manual'
    }
    $text = Get-Content -LiteralPath $JournalPath -Raw
    $data = $text | ConvertFrom-Json
    $orig = $null
    if ($data.PSObject.Properties.Name -contains 'original') { $orig = $data.original }
    if ([string]::IsNullOrEmpty($orig)) {
        return Set-ScancodeMap -Kind 'delete' -Hex '' -Source 'journal'
    }
    $bytes = ConvertTo-ScancodeMapBytes -Hex ([string]$orig)
    if ($null -eq $bytes) {
        Add-Problem "Ignored the journal's original value: it is not a valid Scancode Map."
        return 'manual'
    }
    return Set-ScancodeMap -Kind 'set' -Hex (($bytes | ForEach-Object { $_.ToString('X2') }) -join '') -Source 'journal'
}

# The trusted journal (or $null) and the value in the registry now decide whether there is anything
# of Same Hands' to undo at all.
$journalData = $null
if (Test-Path -LiteralPath $journal) {
    if (Test-TrustedOwner -Path $journal) {
        try { $journalData = (Get-Content -LiteralPath $journal -Raw) | ConvertFrom-Json } catch { $journalData = $null }
    }
}
$currentMap = $null
try {
    $currentMap = [byte[]](Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Keyboard Layout' -Name $MapValue -ErrorAction Stop).$MapValue
} catch {
    $currentMap = $null
}
$decision = Get-RestoreDecision -Journal $journalData -Current $currentMap
Write-Step "Scancode Map decision: $decision."

# After a restore, record what `samehands scancode-map remove` records, so the next apply starts a new
# cycle and a later remove or uninstall never writes the old original over a newer map.
function Update-JournalAfterRestore {
    param([string]$JournalPath, $Data)
    try {
        $applied = $null
        if ($Data.PSObject.Properties.Name -contains 'applied') { $applied = [string]$Data.applied }
        $original = $null
        if ($Data.PSObject.Properties.Name -contains 'original') { $original = $Data.original }
        $record = [ordered]@{
            original    = $original
            applied     = $null
            applied_at  = $null
            removed_at  = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
            removed_map = $applied
        }
        $json = $record | ConvertTo-Json
        # UTF-8 without a BOM: Same Hands reads the journal with serde_json, which rejects a BOM.
        [System.IO.File]::WriteAllText($JournalPath, $json, (New-Object System.Text.UTF8Encoding($false)))
        Write-Step 'Updated the journal: nothing applied, removal pending until the Restart.'
    } catch {
        Add-Problem "Could not update the journal ($JournalPath): $($_.Exception.Message). Run 'samehands scancode-map remove' later; it notices the map is gone and leaves it."
    }
}

try {
    $backup = $null
    if ($decision -eq 'not-applied') {
        Write-Step 'The journal records no Same Hands map applied: nothing to undo. The Scancode Map was left as it is.'
        $mapResult = 'none'
    } elseif ($decision -eq 'changed') {
        Write-Step "Same Hands' map is no longer in the registry (it was already changed back). The Scancode Map was left as it is."
        $mapResult = 'none'
    } elseif (Test-Path -LiteralPath $backupReg) {
        if (-not (Test-TrustedOwner -Path $backupReg)) {
            Add-Problem "Ignored $backupReg`: it is not owned by Administrators or SYSTEM, so Same Hands did not write it."
        } else {
            $backup = Read-BackupReg -Path $backupReg
            if ($null -eq $backup) {
                Add-Problem "Ignored $backupReg`: it is not a Same Hands backup (it must hold only the Keyboard Layout key's Scancode Map value)."
            }
        }
    }
    if ($decision -eq 'not-applied' -or $decision -eq 'changed') {
        # Decided above: nothing to write.
    } elseif ($null -ne $backup) {
        $mapResult = Set-ScancodeMap -Kind $backup.Kind -Hex ([string]$backup['Hex']) -Source 'backup .reg'
        if ($mapResult -ne 'restored' -and (Test-Path -LiteralPath $journal)) {
            Write-Step 'Trying the journal instead.'
            $mapResult = Restore-FromJournal -JournalPath $journal
        }
    } elseif (Test-Path -LiteralPath $journal) {
        $mapResult = Restore-FromJournal -JournalPath $journal
    } else {
        $mapResult = 'manual'
    }
    if ($mapResult -eq 'restored' -and $decision -eq 'restore' -and $null -ne $journalData) {
        Update-JournalAfterRestore -JournalPath $journal -Data $journalData
    }
} catch {
    Add-Problem "Could not restore the Scancode Map: $($_.Exception.Message)"
    $mapResult = 'failed'
}

if ($mapResult -eq 'manual') {
    # No backup and no journal: do not touch a map Same Hands may not have written. Show the value
    # and the one command that removes it.
    $q = Invoke-Native -FilePath 'reg.exe' -Arguments @('query', $KeyLayout, '/v', $MapValue)
    if ($q.Code -eq 0) {
        Write-Step 'No usable Same Hands backup or journal was found, and a Scancode Map value is present.'
        Write-Step 'Leaving it untouched. The current value is:'
        foreach ($l in $q.Output) { Write-Step "    $l" }
        Write-Step 'To remove it yourself (elevated), then Restart:'
        Write-Step "    reg delete `"$KeyLayout`" /v `"$MapValue`" /f"
    } else {
        Write-Step 'No Same Hands backup or journal was found, and there is no Scancode Map value. Nothing to restore.'
        $mapResult = 'none'
    }
} elseif ($mapResult -eq 'failed') {
    Add-Problem 'The Scancode Map could not be restored. See the manual steps below.'
    Write-Step 'To restore it yourself (elevated), then Restart:'
    Write-Step "    reg delete `"$KeyLayout`" /v `"$MapValue`" /f"
}

# --- 5. Restore the input-language hotkeys ---------------------------------------------------
$setupJournal = Join-Path $LocalAppData 'samehands\setup-journal.json'
try {
    if (Test-Path -LiteralPath $setupJournal) {
        $sj = (Get-Content -LiteralPath $setupJournal -Raw) | ConvertFrom-Json
        $toggle = $null
        if ($sj.PSObject.Properties.Name -contains 'toggle') { $toggle = $sj.toggle }
        if ($null -eq $toggle) {
            Write-Step 'The setup journal records no input-language hotkey change. Nothing to restore.'
        } else {
            # Reach the right user's hive even if elevation switched to another admin account.
            $hiveBase = 'HKCU'
            if ($User -ne $env:USERNAME) {
                try {
                    $acct = New-Object System.Security.Principal.NTAccount($User)
                    $sid = $acct.Translate([System.Security.Principal.SecurityIdentifier]).Value
                    $hiveBase = "HKU\$sid"
                } catch {
                    $hiveBase = $null
                }
            }
            if ($null -eq $hiveBase) {
                Add-Problem "Could not resolve the hive for user $User; the input-language hotkeys were left as they are. Restore them from Windows Settings > Time & language > Typing > Advanced keyboard settings."
            } else {
                $togglePath = "$hiveBase\Keyboard Layout\Toggle"
                $known = @('Hotkey', 'Language Hotkey', 'Layout Hotkey')
                $failed = 0
                foreach ($pair in $toggle) {
                    $name = [string]$pair[0]
                    $val = $pair[1]
                    if ($known -notcontains $name) {
                        Add-Problem "Skipped an unexpected value name in the setup journal: $name"
                        continue
                    }
                    if ($null -eq $val) {
                        $r = Invoke-Native -FilePath 'reg.exe' -Arguments @('delete', $togglePath, '/v', $name, '/f')
                        # Exit 1: already absent, which is the state to restore.
                        if ($r.Code -ne 0 -and $r.Code -ne 1) { $failed++ }
                    } else {
                        $r = Invoke-Native -FilePath 'reg.exe' -Arguments @('add', $togglePath, '/v', $name, '/t', 'REG_SZ', '/d', [string]$val, '/f')
                        if ($r.Code -ne 0) { $failed++ }
                    }
                }
                if ($failed -eq 0) {
                    Write-Step "Restored the input-language hotkeys ($togglePath)."
                } else {
                    Add-Problem "Could not restore $failed input-language hotkey value(s) under $togglePath."
                }
            }
        }
    } else {
        Write-Step 'No setup journal found: the input-language hotkeys were never changed by Same Hands.'
    }
} catch {
    Add-Problem "Could not restore the input-language hotkeys: $($_.Exception.Message)"
}

# --- Summary ---------------------------------------------------------------------------------
if ($mapResult -eq 'failed') {
    $code = 2
} elseif ($mapResult -eq 'manual' -or $script:Problems.Count -gt 0) {
    $code = 1
} else {
    $code = 0
}

Write-Step '----------------------------------------------------------------'
switch ($code) {
    0 { Write-Step 'Done. The keyboard is back to normal after a Restart.' }
    1 { Write-Step 'Partly done. Some steps need your attention (see the ! lines above and the log).' }
    2 { Write-Step 'Failed to restore the Scancode Map. Use the manual command above, then Restart.' }
}
Write-Step 'Restart Windows (Start > Power > Restart, not Shut down) to finish.'

if ($Restart -and -not $NonInteractive -and $code -ne 2) {
    Write-Host ''
    Write-Host 'Restarting in 10 seconds. Press any key to cancel.'
    $cancelled = $false
    try {
        for ($i = 10; $i -gt 0; $i--) {
            Write-Host ("  {0}..." -f $i)
            $elapsed = 0
            while ($elapsed -lt 1000) {
                if ([System.Console]::KeyAvailable) {
                    [void][System.Console]::ReadKey($true)
                    $cancelled = $true
                    break
                }
                Start-Sleep -Milliseconds 100
                $elapsed += 100
            }
            if ($cancelled) { break }
        }
    } catch {
        Start-Sleep -Seconds 10
    }
    if ($cancelled) {
        Write-Host 'Restart cancelled. Restart yourself when ready.'
    } else {
        Restart-Computer -Force
    }
}

if ($Relaunched -and -not $NonInteractive -and -not $Restart) {
    Write-Host ''
    $null = Read-Host 'Press Enter to close this window'
}

exit $code
