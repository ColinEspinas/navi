# Gathers what Navi needs to run on Windows into one folder: the program and
# the files of the Chromium engine it loads. The build leaves them, among
# much else, beside the program.
#
#   scripts/package-windows.ps1 [-From target/release] [-To dist/Navi]
param(
    [string]$From = "target/release",
    [string]$To = "dist/Navi"
)

$ErrorActionPreference = "Stop"

# What Chromium loads at run time. Anything missing here is a broken package,
# so each one must be found.
$files = @(
    "navi.exe",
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

foreach ($file in $files) {
    $source = Join-Path $From $file
    if (Test-Path $source) {
        Copy-Item $source $To
    } elseif ($optional -notcontains $file) {
        throw "missing from ${From}: $file"
    }
}
Copy-Item -Recurse (Join-Path $From "locales") (Join-Path $To "locales")

$size = (Get-ChildItem -Recurse $To | Measure-Object -Property Length -Sum).Sum
"packaged {0} ({1:N0} MB)" -f $To, ($size / 1MB)
