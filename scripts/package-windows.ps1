# Gathers what Navi needs to run on Windows into one folder: the program and
# the files of the Chromium engine it loads. The program comes from the
# build; the engine's files from the CEF download the build was made
# against, which is where they are whatever the build kept beside the
# program.
#
#   scripts/package-windows.ps1 [-From target/release] [-To dist/Navi] [-Cef .cef]
param(
    [string]$From = "target/release",
    [string]$To = "dist/Navi",
    # Where the CEF download is kept: the folder mise.toml names.
    [string]$Cef = $(if ($env:CEF_PATH) { $env:CEF_PATH } else { ".cef" })
)

$ErrorActionPreference = "Stop"

$program = Join-Path $From "navi.exe"
if (-not (Test-Path $program)) { throw "missing ${program}: build first" }
$library = Get-ChildItem -Path $Cef -Recurse -Depth 3 -Filter "libcef.dll" -ErrorAction SilentlyContinue |
    Select-Object -First 1
if (-not $library) { throw "no libcef.dll under ${Cef}: the build downloads it" }
$engine = $library.DirectoryName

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

Copy-Item $program $To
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
