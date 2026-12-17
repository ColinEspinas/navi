#!/bin/sh
# Writes the manifest of a release, navi-release.json, and signs it:
# navi-release.json.sig beside it. The browser reads the manifest to update
# itself and follows it only when the signature is that of the key whose
# public half it has built in (crates/app/src/updating.rs).
#
#   UPDATE_SIGNING_KEY="<PEM of the Ed25519 private key>" \
#     scripts/release-manifest.sh <tag> <repository> <folder>
#
# <folder> holds the packages: Navi-windows-x64.zip, Navi-macos-arm64.zip.
# The manifest and its signature are written there too.
set -eu

tag="$1"
repository="$2"
folder="$3"
version="${tag#v}"
root="$(cd "$(dirname "$0")/.." && pwd)"

if [ -z "${UPDATE_SIGNING_KEY:-}" ]; then
    echo "UPDATE_SIGNING_KEY is not set: the release cannot be signed" >&2
    exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
key="$work/key.pem"
printf '%s\n' "$UPDATE_SIGNING_KEY" > "$key"

# The key must be the one the browser knows, or every browser would refuse
# this release: its public half is compared with the one built in.
expected="$(sed -n '/^const RELEASE_KEY/,/^];/p' "$root/crates/app/src/updating.rs" \
    | grep -o '0x[0-9a-f][0-9a-f]' | sed 's/0x//' | tr -d '\n')"
actual="$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')"
if [ "${#expected}" -ne 64 ] || [ "$expected" != "$actual" ]; then
    echo "the signing key is not the one the browser has built in" >&2
    exit 1
fi

download="https://github.com/$repository/releases/download/$tag"
entry() {
    file="$folder/$1"
    if [ ! -f "$file" ]; then
        echo "missing $file" >&2
        exit 1
    fi
    size="$(wc -c < "$file" | tr -d ' ')"
    digest="$(sha256sum "$file" | cut -d ' ' -f 1)"
    printf '    "%s": { "url": "%s/%s", "size": %s, "sha256": "%s" }' \
        "$2" "$download" "$1" "$size" "$digest"
}

manifest="$folder/navi-release.json"
{
    printf '{\n'
    printf '  "version": "%s",\n' "$version"
    printf '  "notes": "https://github.com/%s/releases/tag/%s",\n' "$repository" "$tag"
    printf '  "packages": {\n'
    entry Navi-windows-x64.zip windows-x64
    printf ',\n'
    entry Navi-macos-arm64.zip macos-arm64
    printf '\n  }\n}\n'
} > "$manifest"

openssl pkeyutl -sign -inkey "$key" -rawin -in "$manifest" -out "$manifest.sig"
# What was signed is checked as the browser will check it.
openssl pkey -in "$key" -pubout -out "$work/public.pem"
openssl pkeyutl -verify -pubin -inkey "$work/public.pem" -rawin \
    -in "$manifest" -sigfile "$manifest.sig" > /dev/null

echo "wrote and signed $manifest"
cat "$manifest"
