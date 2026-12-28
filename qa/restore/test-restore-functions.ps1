# Unit-tests the pure helpers of scripts\restore-keyboard.ps1 without running its body: only the
# function definitions are taken from the syntax tree, so nothing is stopped, deleted or written to
# the registry. The only native call is a read-only reg query.
# Run from anywhere, under PowerShell 7 and under Windows PowerShell 5.1 (the runtime the .cmd uses):
#   pwsh -NoProfile -File qa\restore\test-restore-functions.ps1
#   powershell.exe -NoProfile -ExecutionPolicy Bypass -File qa\restore\test-restore-functions.ps1
param(
    [string]$Script = (Join-Path $PSScriptRoot '..\..\scripts\restore-keyboard.ps1'),
    [string]$Work = (Join-Path ([System.IO.Path]::GetTempPath()) 'samehands-restore-tests')
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Script, [ref]$tokens, [ref]$errors)
if ($errors.Count -gt 0) { Write-Host "PARSE ERRORS in ${Script}: $($errors.Count)"; exit 1 }
# Invoke-Native and Get-ProgramDataFolder use it, as the script sets it.
$System32 = [Environment]::SystemDirectory
$wanted = @('Get-ProgramDataFolder', 'Invoke-Native', 'Test-TrustedOwner', 'ConvertTo-ScancodeMapBytes', 'Get-MapEntries', 'Get-RestoreDecision', 'Read-BackupReg')
foreach ($name in $wanted) {
    $fn = $ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name }, $true) | Select-Object -First 1
    if ($null -eq $fn) { Write-Host "missing function $name"; exit 1 }
    . ([scriptblock]::Create($fn.Extent.Text))
}

$script:pass = 0; $script:fail = 0
function Check([string]$Name, [bool]$Ok) {
    if ($Ok) { $script:pass++; Write-Host "ok    $Name" } else { $script:fail++; Write-Host "FAIL  $Name" }
}

# --- An administrator's process must not follow what the user's programs can change
$first = $ast.EndBlock.Statements[0].Extent.Text
Check 'modules: only those of PowerShell, before any command runs' ($first -eq '$env:PSModulePath = "$PSHOME\Modules"')
$usual = Get-ProgramDataFolder
$saved = @{}
foreach ($v in 'ProgramData', 'ALLUSERSPROFILE', 'SystemDrive', 'SystemRoot', 'PATH') {
    $saved[$v] = [Environment]::GetEnvironmentVariable($v)
    [Environment]::SetEnvironmentVariable($v, 'X:\planted')
}
try {
    $changed = Get-ProgramDataFolder
    $r0 = Invoke-Native -FilePath 'reg.exe' -Arguments @('query', 'HKCU\Keyboard Layout')
} finally {
    foreach ($v in $saved.Keys) { [Environment]::SetEnvironmentVariable($v, $saved[$v]) }
}
Check 'folders: ProgramData is found' (Test-Path -LiteralPath $usual -PathType Container)
Check 'folders: changed variables change nothing' ($changed -eq $usual)
Check 'folders: the script reads no such variable' (-not ($ast.Extent.Text -match '(?i)\$env:(ProgramData|ProgramFiles|SystemRoot|windir)'))
Check 'Invoke-Native: Windows'' own program, whatever PATH says' ($r0.Code -eq 0)

# --- Invoke-Native: a failing native call must not throw under Stop (the Windows PowerShell 5.1
# behaviour that made a successful restore report failure).
$threw = $false
$r = $null
try { $r = Invoke-Native -FilePath 'reg.exe' -Arguments @('query', 'HKCU\Software\samehands-test-no-such-key', '/v', 'nothing') } catch { $threw = $true }
Check 'Invoke-Native: failing reg query does not throw under Stop' (-not $threw)
Check 'Invoke-Native: failing reg query reports exit 1' ((-not $threw) -and $r.Code -eq 1)
$r2 = Invoke-Native -FilePath 'reg.exe' -Arguments @('query', 'HKCU\Keyboard Layout')
Check 'Invoke-Native: successful reg query reports exit 0' ($r2.Code -eq 0)
Check 'Invoke-Native: output lines are strings' (@($r2.Output | Where-Object { $_ -isnot [string] }).Count -eq 0)
Check 'ErrorActionPreference is restored after the call' ($ErrorActionPreference -eq 'Stop')

# --- ConvertTo-ScancodeMapBytes
$default = ConvertTo-ScancodeMapBytes -Hex '0000000000000000020000001DE05BE000000000'
Check 'map bytes: the default map is 20 bytes' ($null -ne $default -and $default.Length -eq 20)
Check 'map bytes: commas and spaces are ignored' ($null -ne (ConvertTo-ScancodeMapBytes -Hex '00,00,00,00, 00,00,00,00,02,00,00,00,1d,e0,5b,e0,00,00,00,00'))
Check 'map bytes: wrong count is rejected' ($null -eq (ConvertTo-ScancodeMapBytes -Hex '0000000000000000030000001DE05BE000000000'))
Check 'map bytes: non-zero header is rejected' ($null -eq (ConvertTo-ScancodeMapBytes -Hex '0100000000000000020000001DE05BE000000000'))
Check 'map bytes: trailing bytes are accepted, as Same Hands'' own decoder does' ($null -ne (ConvertTo-ScancodeMapBytes -Hex '0000000000000000020000001DE05BE00000000000000000'))
Check 'map bytes: a zero count is rejected' ($null -eq (ConvertTo-ScancodeMapBytes -Hex '0000000000000000000000001DE05BE000000000'))

# --- Get-MapEntries and Get-RestoreDecision (third review: restore only what Same Hands still holds)
$defaultHex = '0000000000000000020000001DE05BE000000000'
$foreignHex = '0000000000000000020000001D003A0000000000'
$bothHex = '0000000000000000030000001DE05BE01D003A0000000000'
function HexBytes([string]$h) { return ,(ConvertTo-ScancodeMapBytes -Hex $h) }
$e1 = Get-MapEntries -Bytes (HexBytes $defaultHex)
$e2 = Get-MapEntries -Bytes (HexBytes $bothHex)
Check 'entries: the default map has one entry' ($e1.Count -eq 1 -and $e1[0] -eq '1D-E0-5B-E0')
Check 'entries: two entries' ($e2.Count -eq 2 -and $e2[1] -eq '1D-00-3A-00')
$jApplied = [pscustomobject]@{ original = $null; applied = $defaultHex; applied_at = 1; removed_at = $null; removed_map = $null }
$jNotApplied = [pscustomobject]@{ original = $null; applied = $null; applied_at = $null; removed_at = 2; removed_map = $defaultHex }
$jGarbled = [pscustomobject]@{ original = $null; applied = 'zz' }
Check 'decision: no journal means the backup alone' ((Get-RestoreDecision -Journal $null -Current (HexBytes $defaultHex)) -eq 'unknown')
Check 'decision: nothing applied, nothing to undo' ((Get-RestoreDecision -Journal $jNotApplied -Current (HexBytes $foreignHex)) -eq 'not-applied')
Check 'decision: Same Hands'' map is there, restore it' ((Get-RestoreDecision -Journal $jApplied -Current (HexBytes $defaultHex)) -eq 'restore')
Check 'decision: Same Hands'' map plus a user entry, restore it' ((Get-RestoreDecision -Journal $jApplied -Current (HexBytes $bothHex)) -eq 'restore')
Check 'decision: changed back to another map, leave it' ((Get-RestoreDecision -Journal $jApplied -Current (HexBytes $foreignHex)) -eq 'changed')
Check 'decision: changed back to no map, leave it' ((Get-RestoreDecision -Journal $jApplied -Current $null) -eq 'changed')
Check 'decision: an unreadable applied value means the backup alone' ((Get-RestoreDecision -Journal $jGarbled -Current (HexBytes $defaultHex)) -eq 'unknown')
Check 'map bytes: odd length is rejected' ($null -eq (ConvertTo-ScancodeMapBytes -Hex '000'))
Check 'map bytes: non-hex is rejected' ($null -eq (ConvertTo-ScancodeMapBytes -Hex 'zz00000000000000020000001DE05BE000000000'))
Check 'map bytes: empty is rejected' ($null -eq (ConvertTo-ScancodeMapBytes -Hex ''))

# --- Read-BackupReg on files written the way Same Hands writes them (UTF-16LE with BOM, CRLF)
New-Item -ItemType Directory -Path $Work -Force | Out-Null
$utf16 = New-Object System.Text.UnicodeEncoding($false, $true)
function Write-Reg([string]$Name, [string]$Body, $Encoding = $utf16) {
    $p = Join-Path $Work $Name
    [System.IO.File]::WriteAllText($p, $Body, $Encoding)
    return $p
}
$crlf = "`r`n"
$key = '[HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layout]'
$hdr = 'Windows Registry Editor Version 5.00' + $crlf + $crlf
$del = Read-BackupReg -Path (Write-Reg 'delete.reg' ($hdr + $key + $crlf + '"Scancode Map"=-' + $crlf + $crlf))
Check 'backup: "=-" means delete' ($null -ne $del -and $del.Kind -eq 'delete')
$set = Read-BackupReg -Path (Write-Reg 'set.reg' ($hdr + $key + $crlf + '"Scancode Map"=hex:00,00,00,00,00,00,00,00,02,00,00,00,1d,00,3a,00,00,00,00,00' + $crlf + $crlf))
Check 'backup: hex value parses to the foreign map' ($null -ne $set -and $set.Kind -eq 'set' -and $set.Hex -eq '0000000000000000020000001D003A0000000000')
$wrapped = Read-BackupReg -Path (Write-Reg 'wrapped.reg' ($hdr + $key + $crlf + '"Scancode Map"=hex:00,00,00,00,00,00,00,00,02,00,00,00,\' + $crlf + '  1d,00,3a,00,00,00,00,00' + $crlf + $crlf))
Check 'backup: regedit-style wrapped hex parses' ($null -ne $wrapped -and $wrapped.Kind -eq 'set')
Check 'backup: a second key is rejected' ($null -eq (Read-BackupReg -Path (Write-Reg 'two-keys.reg' ($hdr + $key + $crlf + '"Scancode Map"=-' + $crlf + $crlf + '[HKEY_LOCAL_MACHINE\SOFTWARE\Evil]' + $crlf + '"x"="y"' + $crlf))))
Check 'backup: another value is rejected' ($null -eq (Read-BackupReg -Path (Write-Reg 'other-value.reg' ($hdr + $key + $crlf + '"Scancode Map"=-' + $crlf + '"Other"=dword:00000001' + $crlf))))
Check 'backup: another key is rejected' ($null -eq (Read-BackupReg -Path (Write-Reg 'wrong-key.reg' ($hdr + '[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Run]' + $crlf + '"Scancode Map"=-' + $crlf))))
Check 'backup: a key deletion is rejected' ($null -eq (Read-BackupReg -Path (Write-Reg 'key-delete.reg' ($hdr + '[-HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layout]' + $crlf + '"Scancode Map"=-' + $crlf))))
Check 'backup: an invalid map is rejected' ($null -eq (Read-BackupReg -Path (Write-Reg 'bad-map.reg' ($hdr + $key + $crlf + '"Scancode Map"=hex:01,02,03' + $crlf))))
Check 'backup: a string value is rejected' ($null -eq (Read-BackupReg -Path (Write-Reg 'string.reg' ($hdr + $key + $crlf + '"Scancode Map"="x"' + $crlf))))
Check 'backup: a UTF-8 file is rejected' ($null -eq (Read-BackupReg -Path (Write-Reg 'utf8.reg' ($hdr + $key + $crlf + '"Scancode Map"=-' + $crlf) (New-Object System.Text.UTF8Encoding($false)))))
Check 'backup: a missing file is $null' ($null -eq (Read-BackupReg -Path (Join-Path $Work 'none.reg')))

# --- Test-TrustedOwner
$notepad = Join-Path $env:SystemRoot 'System32\notepad.exe'
Check 'owner: notepad.exe exists for the next check' (Test-Path -LiteralPath $notepad)
Check 'owner: a file the running account created is trusted' (Test-TrustedOwner -Path (Join-Path $Work 'delete.reg'))
Check 'owner: a TrustedInstaller file (another owner) is not trusted' (-not (Test-TrustedOwner -Path $notepad))
Check 'owner: C:\ProgramData (SYSTEM) is trusted' (Test-TrustedOwner -Path $env:ProgramData)
Check 'owner: a missing path is not trusted' (-not (Test-TrustedOwner -Path (Join-Path $Work 'none.reg')))

Write-Host ("{0}: {1} passed, {2} failed" -f $PSVersionTable.PSVersion, $script:pass, $script:fail)
exit ([int]($script:fail -gt 0))
