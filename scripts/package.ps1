# Builds the programs and packs what people download:
#   target\package\samehands-<version>-windows-x64.zip and its .sha256
# Usage: pwsh scripts/package.ps1
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path -Parent $PSScriptRoot)

$target = 'x86_64-pc-windows-msvc'
$packages = 'samehands-daemon', 'samehands-cli', 'samehands-settings'
$select = $packages | ForEach-Object { '-p', $_ }
$metadata = cargo metadata --format-version 1 --locked --filter-platform $target | ConvertFrom-Json
$version = ($metadata.packages | Where-Object name -eq 'samehands-cli').version

# --- Build. Panic messages and debug names must not carry the folders of the PC that built it. ---
$cargoHome = $env:CARGO_HOME ? $env:CARGO_HOME : (Join-Path $HOME '.cargo')
$work = Join-Path $metadata.target_directory 'package'
New-Item -ItemType Directory -Force $work | Out-Null
$config = Join-Path $work 'build.toml'
@"
[target.$target]
rustflags = [
  '--remap-path-prefix=$cargoHome=cargo',
  '--remap-path-prefix=$PWD=samehands',
  '-Clink-arg=/PDBALTPATH:%_PDB%',
]
"@ | Set-Content $config
cargo build --release --locked --config $config @select
$built = Join-Path $metadata.target_directory 'release'

# --- Collect. ---
$name = "samehands-$version-windows-x64"
$folder = Join-Path $work $name
if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
New-Item -ItemType Directory $folder | Out-Null
$programs = 'samehands-settings.exe', 'samehands.exe', 'samehandsd.exe'
$programs | ForEach-Object { Copy-Item (Join-Path $built $_) $folder }
Copy-Item LICENSE-MIT, LICENSE-APACHE, scripts/restore-keyboard.cmd, scripts/restore-keyboard.ps1 $folder

@"
Same Hands ${version} for Windows: your shortcuts, on every computer.

1. Unzip this folder.
2. Open samehands-settings.exe, flip the switch and allow the administrator prompt.
3. Restart once.

To go back, flip the switch off and restart.
If you cannot type, double-click restore-keyboard.cmd with the mouse, then restart.
Always choose Restart, not Shut down.
"@ | Set-Content (Join-Path $folder 'README.txt')

# --- The licences of everything that is built in. ---
cargo xtask notices $target (Join-Path $folder 'THIRD_PARTY_NOTICES.txt')

# --- Check what goes out. ---
$dumpbin = Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft Visual Studio", "$env:ProgramFiles\Microsoft Visual Studio" -Recurse -Filter dumpbin.exe -ErrorAction Ignore |
    Where-Object FullName -Match 'Hostx64\\x64' | Select-Object -First 1
foreach ($exe in $programs) {
    $path = Join-Path $folder $exe
    if ((& $dumpbin.FullName /nologo /dependents $path) -match 'VCRUNTIME|api-ms-win-crt') { throw "$exe needs the Visual C++ runtime" }
    $bytes = [System.Text.Encoding]::Latin1.GetString([System.IO.File]::ReadAllBytes($path))
    if ($bytes.Contains($HOME) -or $bytes.Contains("$PWD")) { throw "$exe contains a folder of this PC" }
    if ((Get-Item $path).VersionInfo.ProductVersion -ne $version) { throw "$exe does not say it is version $version" }
}

$zip = "$folder.zip"
Compress-Archive -Force $folder $zip
"$((Get-FileHash $zip -Algorithm SHA256).Hash.ToLower())  $name.zip`n" | Set-Content -NoNewline "$zip.sha256"
Get-Item $zip, "$zip.sha256" | ForEach-Object { "$($_.FullName)  $([math]::Round($_.Length / 1MB, 2)) MB" }
