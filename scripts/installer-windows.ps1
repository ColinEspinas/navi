# Makes the installer people download on Windows: dist/Navi-windows-x64-setup.exe,
# from the folder scripts/package-windows.ps1 gathers, with cargo-packager
# (cargo install cargo-packager --locked) and the NSIS it fetches.
#
# The installer puts Navi in the user's own programs folder
# (%LOCALAPPDATA%\Programs\Navi), with no administrator rights: the folder
# the browser's updates then write to. It adds Navi to the Start menu and
# to the programs Windows can remove. What goes in is said in
# [package.metadata.packager] of crates/app/Cargo.toml; packaging/installer.nsi
# is the installer itself.
#
#   scripts/installer-windows.ps1
$ErrorActionPreference = "Stop"

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root
if (-not (Test-Path "dist/Navi/navi.exe")) { throw "missing dist/Navi: gather it first, with scripts/package-windows.ps1" }
Get-ChildItem dist -Filter "*-setup.exe" -ErrorAction SilentlyContinue | Remove-Item
cargo packager --packages browser
if ($LASTEXITCODE -ne 0) { throw "cargo-packager failed" }

$made = Get-ChildItem dist -Filter "*_x64-setup.exe" | Select-Object -First 1
if (-not $made) { throw "cargo-packager made no installer" }
$installer = "dist/Navi-windows-x64-setup.exe"
Move-Item -Force $made.FullName $installer
"made {0} ({1:N0} MB)" -f $installer, ((Get-Item $installer).Length / 1MB)
