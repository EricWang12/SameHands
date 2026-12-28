# scripts/bootstrap.ps1 -- what you need to build Same Hands, checked and installed step by step.
# Each step checks first; installs need consent (UAC for the Build Tools).

# 0. What is already there
rustup --version; cargo --version
& "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -products * `
  -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationVersion   # want 18.x
winget --version; git --version

# 1. Visual Studio Build Tools 2026 (18.x) with the C++ workload (only if vswhere printed nothing)
# winget install --id Microsoft.VisualStudio.BuildTools -e --source winget `
#   --override "--quiet --wait --norestart --nocache --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"

# 2. rustup (only if missing)
# winget install --id Rustlang.Rustup -e --source winget

# 3. In the repo: rust-toolchain.toml pins 1.99.0 + rustfmt, clippy and both targets
Set-Location (Split-Path -Parent $PSScriptRoot)
rustup toolchain install
rustup target list --installed            # must list x86_64-pc-windows-msvc and wasm32-unknown-unknown
cargo xtask ci
