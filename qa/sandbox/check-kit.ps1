<#
.SYNOPSIS
    Static self-check of the Windows Sandbox kit. Safe on any PC.

.DESCRIPTION
    It never starts Windows Sandbox, never runs inside.ps1, the restore script or the end-to-end
    driver, never builds and never touches the registry, tasks or Program Files. It:
      1. parses run-sandbox-tests.ps1, inside.ps1, check-kit.ps1 and scripts\restore-keyboard.ps1
         (when present) with the PowerShell parser and requires zero errors;
      2. requires those scripts to be ASCII or to carry a BOM (Windows PowerShell 5.1 reads a
         script without a BOM in the ANSI code page);
      3. runs Invoke-ScriptAnalyzer when it is already installed (it never installs it);
      4. unit-tests the pure helpers of both kit scripts. They are loaded from the scripts' syntax
         trees, so no script body runs, and a helper is refused if it calls anything outside a
         small allowlist (so a side effect added to a "pure" helper can never run here);
      5. runs run-sandbox-tests.ps1 -DryRun into a temporary folder and loads the generated .wsb
         with [xml]; checks that the dry run staged nothing;
      6. when run from PowerShell 7, runs itself again under Windows PowerShell 5.1 (the runtime of
         inside.ps1).
    Exit 0 when everything passes, 1 otherwise.

.PARAMETER WorkDir
    Folder for the dry-run output (default: a new folder under %TEMP%).

.PARAMETER Nested
    Internal: set when check-kit.ps1 runs itself under Windows PowerShell 5.1.
#>
[CmdletBinding()]
param(
    [string]$WorkDir = '',
    [switch]$Nested
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$KitDir = $PSScriptRoot
$RepoRoot = [System.IO.Path]::GetFullPath((Join-Path $KitDir '..\..'))
$HostScript = Join-Path $KitDir 'run-sandbox-tests.ps1'
$InsideScript = Join-Path $KitDir 'inside.ps1'
$script:Passed = 0
$script:Failed = 0
$engineName = 'PowerShell ' + $PSVersionTable.PSVersion + ' (' + $PSVersionTable.PSEdition + ')'

function Write-Section {
    param([string]$Text)
    Write-Host ''
    Write-Host ('== ' + $Text) -ForegroundColor Cyan
}

function Assert-Case {
    param([string]$What, $Condition, [string]$Detail = '')
    if ($Condition -is [bool] -and $Condition) {
        $script:Passed++
        Write-Host ('ok    ' + $What)
        return
    }
    $script:Failed++
    $text = 'FAIL  ' + $What
    if ($Condition -isnot [bool]) { $text += ' -- (not a boolean)' }
    if ($Detail) { $text += ' -- ' + $Detail }
    Write-Host $text -ForegroundColor Red
}

function Assert-Throws {
    param([string]$What, [scriptblock]$Block)
    $threw = $false
    try { $null = & $Block } catch { $threw = $true }
    Assert-Case $What $threw 'no exception'
}

# Loads named functions from a script's syntax tree without running the script. Each function may
# only call the commands, static methods and New-Object types listed here.
function Get-PureFunctionSource {
    param([string]$Path, [string[]]$Names)
    $tokens = $null
    $errors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($Path, [ref]$tokens, [ref]$errors)
    if ($errors.Count -gt 0) { throw ('{0} does not parse' -f $Path) }
    $allowedCommands = @('ForEach-Object', 'Where-Object', 'Sort-Object', 'Select-Object', 'New-Object', 'ConvertTo-Json', 'ConvertFrom-Json',
        'ConvertFrom-HexString', 'ConvertTo-HexString', 'ConvertTo-MarkdownCell', 'ConvertTo-FencedLine', 'ConvertTo-XmlText', 'Get-PropertyValue')
    $allowedTypes = @('System.Convert', 'System.BitConverter', 'Math', 'regex', 'System.Security.SecurityElement')
    $allowedNew = @('byte[]', 'System.Collections.Generic.List[string]', 'System.Collections.Generic.List[object]', 'System.Text.StringBuilder')
    $defs = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true))
    $sb = New-Object System.Text.StringBuilder
    foreach ($name in $Names) {
        $match = @($defs | Where-Object { $_.Name -eq $name })
        if ($match.Count -ne 1) { throw ('{0}: expected one function {1}, found {2}' -f $Path, $name, $match.Count) }
        $fn = $match[0]
        foreach ($cmd in @($fn.FindAll({ param($n) $n -is [System.Management.Automation.Language.CommandAst] }, $true))) {
            $cn = $cmd.GetCommandName()
            if ($null -eq $cn -or $allowedCommands -notcontains $cn) { throw ('refusing to load {0}: it calls {1}' -f $name, $cn) }
            if ($cn -eq 'New-Object') {
                $typeArg = $cmd.CommandElements[1]
                if ($typeArg -isnot [System.Management.Automation.Language.StringConstantExpressionAst] -or $allowedNew -notcontains $typeArg.Value) {
                    throw ('refusing to load {0}: New-Object {1}' -f $name, $typeArg.Extent.Text)
                }
            }
        }
        foreach ($inv in @($fn.FindAll({ param($n) $n -is [System.Management.Automation.Language.InvokeMemberExpressionAst] }, $true))) {
            if ($inv.Static) {
                $typeName = $inv.Expression.TypeName.FullName
                if ($allowedTypes -notcontains $typeName) { throw ('refusing to load {0}: it calls [{1}]::{2}' -f $name, $typeName, $inv.Member.Extent.Text) }
            }
        }
        $null = $sb.AppendLine($fn.Extent.Text)
    }
    return $sb.ToString()
}

# ---- 1. Parse ---------------------------------------------------------------------------------
Write-Section ('Parse (' + $engineName + ')')
$scripts = @($HostScript, $InsideScript, (Join-Path $KitDir 'check-kit.ps1'), (Join-Path $RepoRoot 'scripts\restore-keyboard.ps1'))
foreach ($s in $scripts) {
    $rel = $s.Substring($RepoRoot.Length + 1)
    if (-not (Test-Path -LiteralPath $s)) { Write-Host ('skip  ' + $rel + ' (not on this branch)'); continue }
    $tokens = $null
    $errors = $null
    $null = [System.Management.Automation.Language.Parser]::ParseFile($s, [ref]$tokens, [ref]$errors)
    $detail = (@($errors) | ForEach-Object { 'line {0}: {1}' -f $_.Extent.StartLineNumber, $_.Message }) -join '; '
    Assert-Case ('parses with zero errors: ' + $rel) ($errors.Count -eq 0) $detail
}

# ---- 2. Encoding --------------------------------------------------------------------------------
Write-Section 'Encoding'
foreach ($s in $scripts) {
    if (-not (Test-Path -LiteralPath $s)) { continue }
    $rel = $s.Substring($RepoRoot.Length + 1)
    $bytes = [System.IO.File]::ReadAllBytes($s)
    $hasBom = ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) -or ($bytes.Length -ge 2 -and $bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE)
    $firstHigh = -1
    for ($i = 0; $i -lt $bytes.Length; $i++) { if ($bytes[$i] -gt 0x7E -or ($bytes[$i] -lt 0x20 -and $bytes[$i] -ne 0x0A -and $bytes[$i] -ne 0x0D -and $bytes[$i] -ne 0x09)) { $firstHigh = $i; break } }
    Assert-Case ('ASCII or BOM (Windows PowerShell 5.1 reads it correctly): ' + $rel) ($hasBom -or $firstHigh -lt 0) ('first non-ASCII byte at offset ' + $firstHigh)
}

# ---- 3. PSScriptAnalyzer (only if already installed) -------------------------------------------
Write-Section 'PSScriptAnalyzer'
if (@(Get-Module -ListAvailable -Name PSScriptAnalyzer).Count -gt 0) {
    foreach ($s in @($HostScript, $InsideScript, (Join-Path $KitDir 'check-kit.ps1'))) {
        $rel = $s.Substring($RepoRoot.Length + 1)
        $found = @(Invoke-ScriptAnalyzer -Path $s -Severity Error, Warning)
        foreach ($f in $found) { Write-Host ('      {0} line {1} {2}: {3}' -f $f.Severity, $f.Line, $f.RuleName, $f.Message) }
        $errorsFound = @($found | Where-Object { [string]$_.Severity -eq 'Error' })
        Assert-Case ('no analyzer errors: ' + $rel) ($errorsFound.Count -eq 0) ('{0} errors, {1} warnings' -f $errorsFound.Count, ($found.Count - $errorsFound.Count))
    }
} else {
    Write-Host 'skip  PSScriptAnalyzer is not installed (this check never installs it)'
}

# ---- 4. Pure helpers ------------------------------------------------------------------------------
Write-Section 'Pure helpers'
$insideNames = @('ConvertFrom-HexString', 'ConvertTo-HexString', 'Format-MapHex', 'ConvertFrom-ScancodeMapBytes', 'ConvertFrom-RegFileBytes',
    'Format-RegistryData', 'Compare-ValueSnapshot', 'ConvertTo-CmdArgument', 'Get-PropertyValue', 'Format-Value', 'Test-BytesEqual',
    'ConvertTo-HexKey', 'ConvertTo-MarkdownCell', 'ConvertTo-FencedLine', 'New-SummaryMarkdown', 'Get-DiagnosticCodes')
$hostNames = @('ConvertTo-XmlText', 'Get-LogonCommand', 'New-WsbConfiguration', 'Test-WsbConfiguration')
. ([scriptblock]::Create((Get-PureFunctionSource -Path $InsideScript -Names $insideNames)))
. ([scriptblock]::Create((Get-PureFunctionSource -Path $HostScript -Names $hostNames)))
Assert-Case 'loaded the helpers from the syntax trees' ($null -ne (Get-Command -Name 'Test-WsbConfiguration' -CommandType Function -ErrorAction SilentlyContinue)) ''

$defaultHex = '00000000 00000000 02000000 1DE05BE0 00000000'
$foreignHex = '00000000 00000000 02000000 1D003A00 00000000'
$mergedHex = '00000000 00000000 03000000 1DE05BE0 1D003A00 00000000'

$b = ConvertFrom-HexString $defaultHex
Assert-Case 'hex: the default map is 20 bytes' ($b -is [byte[]] -and $b.Length -eq 20) ([string]$b.Length)
Assert-Case 'hex: round trip' ((ConvertTo-HexString $b) -ceq '0000000000000000020000001DE05BE000000000') (ConvertTo-HexString $b)
Assert-Case 'hex: groups of four bytes' ((Format-MapHex $b) -ceq $defaultHex) (Format-MapHex $b)
$empty = ConvertFrom-HexString ''
Assert-Case 'hex: empty string gives zero bytes' ($empty -is [byte[]] -and $empty.Length -eq 0) ''
Assert-Case 'hex: null formats as empty' ((ConvertTo-HexString $null) -ceq '') ''
Assert-Throws 'hex: odd length throws' { ConvertFrom-HexString 'ABC' }
Assert-Throws 'hex: non-hex throws' { ConvertFrom-HexString 'ZZ' }
Assert-Case 'hex key: normalizes case, spaces, commas' ((ConvertTo-HexKey '1d e0,5b') -ceq '1DE05B') (ConvertTo-HexKey '1d e0,5b')
Assert-Case 'hex key: null is empty' ((ConvertTo-HexKey $null) -ceq '') ''

$d = ConvertFrom-ScancodeMapBytes (ConvertFrom-HexString $defaultHex)
Assert-Case 'map: default decodes to E05B->E01D' ($d.Valid -and (($d.Entries -join ',') -ceq 'E05B->E01D')) (($d.Entries -join ',') + ' ' + $d.Error)
$d = ConvertFrom-ScancodeMapBytes (ConvertFrom-HexString $foreignHex)
Assert-Case 'map: foreign decodes to 003A->001D' ($d.Valid -and (($d.Entries -join ',') -ceq '003A->001D')) (($d.Entries -join ',') + ' ' + $d.Error)
$d = ConvertFrom-ScancodeMapBytes (ConvertFrom-HexString $mergedHex)
Assert-Case 'map: merged decodes to both entries, sorted' ($d.Valid -and (($d.Entries -join ',') -ceq '003A->001D,E05B->E01D')) (($d.Entries -join ',') + ' ' + $d.Error)
$d = ConvertFrom-ScancodeMapBytes (ConvertFrom-HexString '00000000 00000000 01000000 00000000')
Assert-Case 'map: an empty map is valid with no entries' ($d.Valid -and @($d.Entries).Count -eq 0) $d.Error
foreach ($bad in @('00000000', '01000000 00000000 02000000 1DE05BE0 00000000', '00000000 00000000 05000000 1DE05BE0 00000000', '00000000 00000000 02000000 1DE05BE0 01000000', '00000000 00000000 02000000 1DE05BE0 00000000 00000000')) {
    $d = ConvertFrom-ScancodeMapBytes (ConvertFrom-HexString $bad)
    Assert-Case ('map: rejects ' + $bad) (-not $d.Valid -and $d.Error -ne '') $d.Error
}
$d = ConvertFrom-ScancodeMapBytes $null
Assert-Case 'map: null is "no value"' (-not $d.Valid -and $d.Error -eq 'no value') $d.Error

function New-RegFileBytes {
    param([string[]]$Body, [switch]$NoBom, [switch]$LfOnly)
    $nl = "`r`n"
    if ($LfOnly) { $nl = "`n" }
    $lines = @('Windows Registry Editor Version 5.00', '', '[HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layout]') + $Body + @('')
    $text = ($lines -join $nl) + $nl
    if ($NoBom) { return , ([System.Text.Encoding]::UTF8.GetBytes($text)) }
    return , ([byte[]](@(0xFF, 0xFE) + [System.Text.Encoding]::Unicode.GetBytes($text)))
}
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Scancode Map"=-'))
Assert-Case '.reg: "=-" parses as delete with BOM, CRLF, header and key line' ($r.Bom -and $r.CrLfOnly -and $r.Header -and $r.KeyLine -and $r.Value -eq 'delete') ('{0} {1} {2} {3} {4}' -f $r.Bom, $r.CrLfOnly, $r.Header, $r.KeyLine, $r.Value)
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Scancode Map"=hex:00,00,00,00,00,00,00,00,02,00,00,00,1d,00,3a,00,00,00,00,00'))
Assert-Case '.reg: hex parses to the foreign bytes' ($r.Value -eq 'hex' -and (Format-MapHex $r.Data) -ceq $foreignHex) ($r.Value + ' ' + (Format-MapHex $r.Data))
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Scancode Map"=hex:00,00,00,00,00,00,00,00,02,00,00,00,1d,00,3a,00,\', '  00,00,00,00'))
Assert-Case '.reg: a wrapped hex value (regedit style) parses' ($r.Value -eq 'hex' -and (Format-MapHex $r.Data) -ceq $foreignHex) ($r.Value + ' ' + (Format-MapHex $r.Data))
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Scancode Map"=-') -LfOnly)
Assert-Case '.reg: LF-only line endings are detected' (-not $r.CrLfOnly -and $r.Value -eq 'delete') ''
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Scancode Map"=-') -NoBom)
Assert-Case '.reg: a missing BOM is detected' (-not $r.Bom -and $r.Value -eq 'delete') ''
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Other"=dword:00000001'))
Assert-Case '.reg: no Scancode Map line is "missing"' ($r.Value -eq 'missing') $r.Value
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Scancode Map"=-', '"Scancode Map"=-'))
Assert-Case '.reg: two Scancode Map lines are flagged' ($r.Value -like 'more than one*') $r.Value
$r = ConvertFrom-RegFileBytes (New-RegFileBytes -Body @('"Scancode Map"=dword:00000001'))
Assert-Case '.reg: another value type is flagged' ($r.Value -like 'unexpected*') $r.Value
$r = ConvertFrom-RegFileBytes $null
Assert-Case '.reg: no file content is "missing"' ($r.Value -eq 'missing' -and -not $r.Bom) $r.Value

function New-Snapshot {
    param([string[]]$Entries)
    $values = @(foreach ($e in $Entries) { $p = $e -split '\|'; [pscustomobject]@{ Name = $p[0]; Kind = $p[1]; Data = $p[2]; Raw = $null } })
    return [pscustomobject]@{ Path = 'HKEY_CURRENT_USER\Keyboard Layout\Toggle'; Exists = $true; Values = $values }
}
$base = New-Snapshot @('Hotkey|String|1', 'Language Hotkey|String|1', 'Layout Hotkey|String|2')
$diff = Compare-ValueSnapshot -Expected $base -Actual (New-Snapshot @('Hotkey|String|1', 'Language Hotkey|String|1', 'Layout Hotkey|String|2'))
Assert-Case 'snapshot: equal snapshots have no difference' ($diff -is [array] -and $diff.Count -eq 0) ($diff -join '; ')
$diff = Compare-ValueSnapshot -Expected $base -Actual (New-Snapshot @('hotkey|String|1', 'LANGUAGE HOTKEY|String|1', 'Layout Hotkey|String|2'))
Assert-Case 'snapshot: value names compare case-insensitively' ($diff.Count -eq 0) ($diff -join '; ')
$diff = Compare-ValueSnapshot -Expected $base -Actual (New-Snapshot @('Hotkey|String|3', 'Language Hotkey|String|1', 'Layout Hotkey|String|2'))
Assert-Case 'snapshot: changed data is a difference' ($diff.Count -eq 1) ($diff -join '; ')
$diff = Compare-ValueSnapshot -Expected (New-Snapshot @('A|String|abc')) -Actual (New-Snapshot @('A|String|ABC'))
Assert-Case 'snapshot: data compares case-sensitively' ($diff.Count -eq 1) ($diff -join '; ')
$diff = Compare-ValueSnapshot -Expected (New-Snapshot @('A|String|1')) -Actual (New-Snapshot @('A|ExpandString|1'))
Assert-Case 'snapshot: a changed kind is a difference' ($diff.Count -eq 1) ($diff -join '; ')
$diff = Compare-ValueSnapshot -Expected $base -Actual (New-Snapshot @('Hotkey|String|1', 'Language Hotkey|String|1'))
Assert-Case 'snapshot: a missing value is a difference' ($diff.Count -eq 1 -and $diff[0] -like '*missing*') ($diff -join '; ')
$diff = Compare-ValueSnapshot -Expected (New-Snapshot @()) -Actual (New-Snapshot @('Scancode Map|Binary|00'))
Assert-Case 'snapshot: a new value is a difference' ($diff.Count -eq 1 -and $diff[0] -like '*is new*') ($diff -join '; ')
$diff = Compare-ValueSnapshot -Expected (New-Snapshot @()) -Actual (New-Snapshot @())
Assert-Case 'snapshot: two empty snapshots are equal' ($diff.Count -eq 0) ''

Assert-Case 'registry data: binary' ((Format-RegistryData -Kind 'Binary' -Data ([byte[]](0x1D, 0xE0))) -ceq '1DE0') ''
Assert-Case 'registry data: dword' ((Format-RegistryData -Kind 'DWord' -Data 3) -ceq '0x00000003') ''
Assert-Case 'registry data: string' ((Format-RegistryData -Kind 'String' -Data '3') -ceq '3') ''
Assert-Case 'registry data: multi-string' ((Format-RegistryData -Kind 'MultiString' -Data ([string[]]@('a', 'b'))) -ceq 'a|b') ''
Assert-Case 'registry data: null' ((Format-RegistryData -Kind 'String' -Data $null) -ceq '(null)') ''

$cases = [ordered]@{
    'check'                                         = 'check'
    'cmd+c'                                         = 'cmd+c'
    '--assume-map'                                  = '--assume-map'
    '\samehands\samehandsd'                           = '\samehands\samehandsd'
    'C:\samehands-run\bin'                           = 'C:\samehands-run\bin'
    'C:\Program Files\samehands\restore-keyboard.ps1' = '"C:\Program Files\samehands\restore-keyboard.ps1"'
    'C:\dir with space\'                            = '"C:\dir with space\\"'
    'input,windows,safety,recovery'                 = '"input,windows,safety,recovery"'
    'a&b'                                           = '"a&b"'
    ''                                              = '""'
}
foreach ($k in @($cases.Keys)) {
    $got = ConvertTo-CmdArgument $k
    Assert-Case ('cmd argument: [' + $k + ']') ($got -ceq $cases[$k]) $got
}
Assert-Throws 'cmd argument: % is refused' { ConvertTo-CmdArgument '%PATH%' }
Assert-Throws 'cmd argument: a quote is refused' { ConvertTo-CmdArgument 'a"b' }

$json = '{"a":[1,2,3],"b":null,"c":5,"d":[],"e":[{"ok":true}]}' | ConvertFrom-Json
$v = Get-PropertyValue $json 'a' @()
Assert-Case 'property: an array comes back intact' (@($v).Count -eq 3) ([string]@($v).Count)
$v = Get-PropertyValue $json 'e' @()
Assert-Case 'property: a one-element array comes back intact' (@($v).Count -eq 1 -and $v[0].ok -eq $true) ''
$v = Get-PropertyValue $json 'd' @('x')
Assert-Case 'property: an empty array comes back empty' (@($v).Count -eq 0) ''
Assert-Case 'property: a scalar' ((Get-PropertyValue $json 'c' 0) -eq 5) ''
Assert-Case 'property: missing gives the default' ((Get-PropertyValue $json 'zz' 'dflt') -eq 'dflt') ''
Assert-Case 'property: an explicit null stays null' ($null -eq (Get-PropertyValue $json 'b' 'dflt')) ''
Assert-Case 'property: a null object gives the default' ((Get-PropertyValue $null 'a' 7) -eq 7) ''
Assert-Case 'format value: string, number, object' ((Format-Value 'x') -ceq 'x' -and (Format-Value 5) -ceq '5' -and (Format-Value $json.e) -like '*"ok":true*') ''

# The shape `samehands check --format json` prints on a PC whose map is not active yet.
$checkJson = @(
    '{"code":"SH6011","severity":"warning","message":"the keyboard settings need Scancode Map 00000000 00000000 02000000 1DE05BE0 00000000","file":"","line":0,"col":0}',
    '{"code":"SH6013","severity":"error","message":"the Cmd keys are not active yet: run `samehands scancode-map apply`, then Restart (not Shut down)","file":"","line":0,"col":0}',
    '{"code":"SH6012","severity":"warning","message":"Windows input-language hotkeys are on","file":"","line":0,"col":0}',
    '{"summary":{"errors":1,"warnings":2,"info":0}}'
) -join "`n"
$codes = Get-DiagnosticCodes $checkJson 'error'
Assert-Case 'check json: the error codes' ($codes -is [string[]] -and ($codes -join ',') -ceq 'SH6013') ($codes -join ',')
$codes = Get-DiagnosticCodes $checkJson 'warning'
Assert-Case 'check json: the warning codes' (($codes -join ',') -ceq 'SH6011,SH6012') ($codes -join ',')
$codes = Get-DiagnosticCodes ("not json`n{broken`n" + '{"summary":{"errors":0}}') 'error'
Assert-Case 'check json: noise and the summary line give no code' ($codes -is [string[]] -and $codes.Count -eq 0) ($codes -join ',')
$codes = Get-DiagnosticCodes '' 'error'
Assert-Case 'check json: empty output gives no code' ($codes.Count -eq 0) ''

Assert-Case 'bytes equal: same' (Test-BytesEqual ([byte[]](1, 2)) ([byte[]](1, 2))) ''
Assert-Case 'bytes equal: different' (-not (Test-BytesEqual ([byte[]](1, 2)) ([byte[]](1, 3)))) ''
Assert-Case 'bytes equal: null and null' (Test-BytesEqual $null $null) ''
Assert-Case 'bytes equal: null and bytes' (-not (Test-BytesEqual $null ([byte[]](1)))) ''

$sample = [pscustomobject]@{
    result = 'fail'; passed = 1; failed = 1; skipped = 0; seconds = 12; aborted = $null; commit = 'abc'; dirty = $true
    started = 's'; finished = 'f'
    environment = [pscustomobject]@{ os = 'Windows'; powershell = '5.1'; user = 'WDAGUtilityAccount'; elevated = $true }
    e2e = [pscustomobject]@{ exit_code = 1; passed = 3; failed = 1; skipped = 0 }
    checks = @(
        [pscustomobject]@{ suite = 'kit'; id = 'C01'; name = 'a | b'; status = 'pass'; ok = $true; seconds = 0.5; evidence = @('ok    x') },
        [pscustomobject]@{ suite = 'e2e:input'; id = 'E2E-001'; name = 'cmd+c'; status = 'fail'; ok = $false; seconds = 0; evidence = @('      expected: x', '      actual: ```y```') }
    )
}
$md = New-SummaryMarkdown -Summary $sample
Assert-Case 'summary.md: verdict, failed section, escaped table cell, e2e line' ($md -like '*# Same Hands sandbox run*' -and $md -like '*FAIL*' -and $md -like '*## Failed checks*' -and $md -like '*a \| b*' -and $md -like '*e2e-report.md*') ''
$fences = ([regex]::Matches($md, '(?m)^```')).Count
Assert-Case 'summary.md: backticks in evidence cannot end a code block early' ($md -like "*actual: '''y'''*" -and ($fences % 2) -eq 0) ('fence lines: ' + $fences)

$logon = Get-LogonCommand
Assert-Case 'logon command: default' ($logon -ceq 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\samehands-test\stage\inside.ps1 -Results C:\samehands-test\results') $logon
$logonKeep = Get-LogonCommand -KeepOpen -E2ETimeoutMinutes 20
Assert-Case 'logon command: -KeepOpen and a driver time limit are passed on' ($logonKeep -ceq ($logon + ' -E2ETimeoutMinutes 20 -KeepOpen')) $logonKeep
$stage = 'C:\Users\someone\src\Unify-Keyboard\qa\sandbox\.stage'
$results = 'C:\Users\someone\src\Unify-Keyboard\qa\sandbox\results\20261107-120000'
$wsb = New-WsbConfiguration -StageFolder $stage -ResultsFolder $results -LogonCommand $logon
$problems = Test-WsbConfiguration -Text $wsb -StageFolder $stage -ResultsFolder $results -LogonCommand $logon
Assert-Case 'wsb: the generated configuration validates' ($problems.Count -eq 0) ($problems -join '; ')
$odd = 'C:\Tom & Jerry''s <repo>\qa\sandbox\.stage'
$wsbOdd = New-WsbConfiguration -StageFolder $odd -ResultsFolder $results -LogonCommand $logon
$xmlOdd = [xml]$wsbOdd
Assert-Case 'wsb: XML special characters in a path are escaped and round-trip' ($xmlOdd.Configuration.MappedFolders.MappedFolder[0].HostFolder -ceq $odd) ''
$tampered = $wsb.Replace('<Networking>Disable</Networking>', '<Networking>Enable</Networking>')
$problems = Test-WsbConfiguration -Text $tampered -StageFolder $stage -ResultsFolder $results -LogonCommand $logon
Assert-Case 'wsb: networking left on is caught' ($problems.Count -eq 1 -and $problems[0] -like 'Networking*') ($problems -join '; ')
$tampered = $wsb.Replace('<ReadOnly>true</ReadOnly>', '<ReadOnly>false</ReadOnly>')
$problems = Test-WsbConfiguration -Text $tampered -StageFolder $stage -ResultsFolder $results -LogonCommand $logon
Assert-Case 'wsb: a writable stage is caught' ($problems.Count -eq 1 -and $problems[0] -like '*stage*ReadOnly*') ($problems -join '; ')
$tampered = $wsb.Replace('</Configuration>', '<ProtectedClient>Enable</ProtectedClient></Configuration>')
$problems = Test-WsbConfiguration -Text $tampered -StageFolder $stage -ResultsFolder $results -LogonCommand $logon
Assert-Case 'wsb: an unexpected setting is caught' ($problems.Count -eq 1 -and $problems[0] -like 'unexpected element*') ($problems -join '; ')
$problems = Test-WsbConfiguration -Text '<Configuration><Networking>' -StageFolder $stage -ResultsFolder $results -LogonCommand $logon
Assert-Case 'wsb: malformed XML is caught' ($problems.Count -eq 1 -and $problems[0] -like 'not well-formed*') ($problems -join '; ')

# ---- 5. Dry run of the host script -------------------------------------------------------------
Write-Section ('Dry run of run-sandbox-tests.ps1 (' + $engineName + ')')
$ownWork = -not $WorkDir
if ($ownWork) { $WorkDir = Join-Path ([System.IO.Path]::GetTempPath()) ('samehands-kit-check-' + [guid]::NewGuid().ToString('N').Substring(0, 8)) }
$dryRoot = Join-Path $WorkDir ('dry-run-' + $PSVersionTable.PSEdition)
$stageDir = Join-Path $KitDir '.stage'
$stageBefore = Test-Path -LiteralPath $stageDir
$stageStamp = $null
if ($stageBefore) { $stageStamp = (Get-Item -LiteralPath $stageDir).LastWriteTimeUtc }
$engine = (Get-Process -Id $PID).Path
$saved = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    $dryOutput = & $engine -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $HostScript -DryRun -ResultsRoot $dryRoot 2>&1
    $dryCode = $LASTEXITCODE
} finally { $ErrorActionPreference = $saved }
foreach ($line in @($dryOutput)) { Write-Host ('      | ' + $line) }
Assert-Case 'the dry run exits 0' ($dryCode -eq 0) ('exit ' + $dryCode)
$wsbFiles = @(Get-ChildItem -LiteralPath $dryRoot -Recurse -Filter '*.wsb' -ErrorAction SilentlyContinue)
Assert-Case 'the dry run wrote exactly one .wsb' ($wsbFiles.Count -eq 1) ([string]$wsbFiles.Count)
if ($wsbFiles.Count -eq 1) {
    $xmlText = [System.IO.File]::ReadAllText($wsbFiles[0].FullName)
    $doc = $null
    try { $doc = [xml]$xmlText } catch { Write-Host ('      ' + $_.Exception.Message) }
    Assert-Case 'the .wsb loads with [xml]' ($null -ne $doc) $wsbFiles[0].FullName
    if ($null -ne $doc) {
        $cfg = $doc.Configuration
        foreach ($name in @('VGpu', 'Networking', 'AudioInput', 'VideoInput', 'ClipboardRedirection', 'PrinterRedirection')) {
            Assert-Case ('.wsb ' + $name + ' = Disable') ([string]$cfg.$name -ceq 'Disable') ([string]$cfg.$name)
        }
        Assert-Case '.wsb MemoryInMB = 4096' ([string]$cfg.MemoryInMB -ceq '4096') ([string]$cfg.MemoryInMB)
        $maps = @($cfg.MappedFolders.MappedFolder)
        Assert-Case '.wsb maps two folders' ($maps.Count -eq 2) ([string]$maps.Count)
        $stageMap = @($maps | Where-Object { $_.SandboxFolder -ceq 'C:\samehands-test\stage' })
        $resultsMap = @($maps | Where-Object { $_.SandboxFolder -ceq 'C:\samehands-test\results' })
        Assert-Case '.wsb maps qa\sandbox\.stage read-only to C:\samehands-test\stage' ($stageMap.Count -eq 1 -and $stageMap[0].HostFolder -eq $stageDir -and $stageMap[0].ReadOnly -ceq 'true') ''
        Assert-Case '.wsb maps the run''s results folder read-write to C:\samehands-test\results' ($resultsMap.Count -eq 1 -and $resultsMap[0].HostFolder -eq $wsbFiles[0].DirectoryName -and $resultsMap[0].ReadOnly -ceq 'false') ''
        Assert-Case '.wsb logon command runs inside.ps1 with -Results' ([string]$cfg.LogonCommand.Command -ceq 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\samehands-test\stage\inside.ps1 -Results C:\samehands-test\results') ([string]$cfg.LogonCommand.Command)
        Assert-Case 'the results folder is named yyyyMMdd-HHmmss' ($wsbFiles[0].Directory.Name -match '^\d{8}-\d{6}(-\d+)?$') $wsbFiles[0].Directory.Name
    }
}
$stageAfter = Test-Path -LiteralPath $stageDir
$stageUnchanged = ($stageBefore -eq $stageAfter)
if ($stageBefore -and $stageAfter) { $stageUnchanged = ((Get-Item -LiteralPath $stageDir).LastWriteTimeUtc -eq $stageStamp) }
Assert-Case 'the dry run staged nothing (qa\sandbox\.stage untouched)' $stageUnchanged ''

# ---- 6. Again under Windows PowerShell 5.1 ---------------------------------------------------------
if (-not $Nested -and $PSVersionTable.PSEdition -eq 'Core') {
    $winPs = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    if (Test-Path -LiteralPath $winPs) {
        Write-Section 'Again under Windows PowerShell 5.1 (the runtime of inside.ps1)'
        $saved = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            & $winPs -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $KitDir 'check-kit.ps1') -Nested -WorkDir (Join-Path $WorkDir 'ps51')
            $nestedCode = $LASTEXITCODE
        } finally { $ErrorActionPreference = $saved }
        Assert-Case 'check-kit.ps1 passes under Windows PowerShell 5.1' ($nestedCode -eq 0) ('exit ' + $nestedCode)
    } else {
        Write-Host 'skip  Windows PowerShell 5.1 not found'
    }
}

Write-Host ''
$color = 'Green'
if ($script:Failed -gt 0) { $color = 'Red' }
Write-Host ('{0}: {1} passed, {2} failed' -f $engineName, $script:Passed, $script:Failed) -ForegroundColor $color
if ($ownWork -and $script:Failed -eq 0 -and -not $Nested) {
    Remove-Item -LiteralPath $WorkDir -Recurse -Force -ErrorAction SilentlyContinue
} else {
    Write-Host ('dry-run output kept in ' + $WorkDir)
}
if ($script:Failed -gt 0) { exit 1 }
exit 0
