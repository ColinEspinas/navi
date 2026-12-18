# Gathers what Navi needs to run on Windows into one folder: the program and
# the files of the Chromium engine it loads. The browser comes from the
# build, as navi.dll; the engine's files from the CEF download the build was
# made against, which is where they are whatever the build kept beside it.
#
# The program, navi.exe, is CEF's sandbox launcher, bootstrap.exe, renamed:
# it loads the library named after itself and runs it in each of the
# browser's processes, the only way for them to run in Chromium's sandbox.
# It is given Navi's name and version, which Windows shows for it.
#
#   scripts/package-windows.ps1 [-From target/release] [-To dist/Navi] [-Cef .cef]
param(
    [string]$From = "target/release",
    [string]$To = "dist/Navi",
    # Where the CEF download is kept: the folder mise.toml names.
    [string]$Cef = $(if ($env:CEF_PATH) { $env:CEF_PATH } else { ".cef" })
)

$ErrorActionPreference = "Stop"

$browser = Join-Path $From "navi.dll"
if (-not (Test-Path $browser)) { throw "missing ${browser}: build first" }
$library = Get-ChildItem -Path $Cef -Recurse -Depth 3 -Filter "libcef.dll" -ErrorAction SilentlyContinue |
    Select-Object -First 1
if (-not $library) { throw "no libcef.dll under ${Cef}: the build downloads it" }
$engine = $library.DirectoryName
$launcher = Join-Path $engine "bootstrap.exe"
if (-not (Test-Path $launcher)) { throw "missing from ${engine}: bootstrap.exe" }
$version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $version) { throw "no version in Cargo.toml" }

# What Chromium loads at run time. Anything missing here is a broken package,
# so each one must be found.
$files = @(
    "libcef.dll",
    "chrome_elf.dll",
    "d3dcompiler_47.dll",
    "dxcompiler.dll",
    "dxil.dll",
    "libEGL.dll",
    "libGLESv2.dll",
    "vk_swiftshader.dll",
    "vk_swiftshader_icd.json",
    "vulkan-1.dll",
    "icudtl.dat",
    "v8_context_snapshot.bin",
    "resources.pak",
    "chrome_100_percent.pak",
    "chrome_200_percent.pak"
)
# Not in every CEF distribution.
$optional = @("dxil.dll", "libEGL.dll", "libGLESv2.dll")

if (Test-Path $To) { Remove-Item -Recurse -Force $To }
New-Item -ItemType Directory -Force $To | Out-Null

$program = Join-Path $To "navi.exe"
Copy-Item $launcher $program
Copy-Item $browser $To
& (Join-Path $PSScriptRoot "name-windows-program.ps1") -Program $program -Name "Navi" -Version $version -Icon (Join-Path $PSScriptRoot "../crates/app/assets/icon/navi.ico")
foreach ($file in $files) {
    $source = Join-Path $engine $file
    if (Test-Path $source) {
        Copy-Item $source $To
    } elseif ($optional -notcontains $file) {
        throw "missing from ${engine}: $file"
    }
}
Copy-Item -Recurse (Join-Path $engine "locales") (Join-Path $To "locales")

$size = (Get-ChildItem -Recurse $To | Measure-Object -Property Length -Sum).Sum
"packaged {0} ({1:N0} MB)" -f $To, ($size / 1MB)
