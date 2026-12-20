#!/bin/sh
# Puts the CEF patched for macOS where the build looks for CEF.
#
#   scripts/fetch-cef-macos.sh
#
# On a Mac a page is a browser in Chrome's style inside a view of the
# window, which CEF as it is published cannot make (see ADR 0006). The
# build is given the CEF we build from our fork instead: this downloads its
# archive, checks it is the one named here, and unpacks it under `CEF_PATH`
# (`.cef` by default) as the build expects it. Nothing is done when it is
# there already.
#
# The archive is what `~/cef/navi-cef/<version>/cef_macos_aarch64` holds on
# the machine that built it: the framework, `include`, `cmake`,
# `libcef_dll`, `CMakeLists.txt`, `CREDITS.html` and `archive.json`.
# `NAVI_CEF_URL` names another place to take it from, a file too
# (`file:///...`), to try a build before it is published.
set -eu

# The CEF version the `cef` crate is for, and the archive built for it.
version="158.0.7"
url="${NAVI_CEF_URL:-https://github.com/ColinEspinas/cef/releases/download/navi-158.0.7-macos.2/navi-cef-158.0.7-macos-arm64.tar.bz2}"
sha256="${NAVI_CEF_SHA256:-194ded3ff3e21c1f263a6e1a5a1c957684c6a64040cd1210c575abb16b6f7dfd}"

root="$(cd "$(dirname "$0")/.." && pwd)"
cef="${CEF_PATH:-$root/.cef}"
into="$cef/$version/cef_macos_aarch64"
mark="$into/.navi-cef-sha256"

if [ -f "$mark" ] && [ "$(cat "$mark")" = "$sha256" ]; then
    echo "the patched CEF is there already: $into"
    exit 0
fi

archive="$(mktemp -t navi-cef)"
trap 'rm -f "$archive"' EXIT
echo "fetching $url"
curl --fail --location --silent --show-error --output "$archive" "$url"
got="$(shasum -a 256 "$archive" | cut -d' ' -f1)"
if [ "$got" != "$sha256" ]; then
    echo "the archive is not the one expected: $got, not $sha256" >&2
    exit 1
fi
rm -rf "$into"
mkdir -p "$into"
tar -xjf "$archive" -C "$into"
if [ ! -d "$into/Chromium Embedded Framework.framework" ] || [ ! -f "$into/archive.json" ]; then
    echo "the archive does not hold a CEF as the build expects it" >&2
    exit 1
fi
echo "$sha256" > "$mark"
echo "the patched CEF is in $into"
