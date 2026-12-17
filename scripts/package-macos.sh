#!/bin/sh
# Makes the disk image people download, on a Mac: dist/Navi-macos-<arch>.dmg,
# which opens on Navi.app beside a shortcut to the Applications folder to
# drag it to.
#
#   scripts/package-macos.sh
#
# The application is the one scripts/bundle-macos.sh made.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
app="$root/dist/Navi.app"
if [ ! -d "$app" ]; then
    echo "missing $app: make it first, with scripts/bundle-macos.sh" >&2
    exit 1
fi
image="$root/dist/Navi-macos-$(uname -m).dmg"

# What the image shows when it is opened.
staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"

rm -f "$image"
# The system is sometimes still busy with the folder it is asked to pack:
# asking again a moment later is what gets past it.
attempt=1
until hdiutil create -volname "Navi" -srcfolder "$staging" -ov -format UDZO "$image" > /dev/null; do
    if [ "$attempt" -ge 4 ]; then
        echo "the disk image could not be made" >&2
        exit 1
    fi
    attempt=$((attempt + 1))
    sleep 5
done

echo "made $image ($(du -sh "$image" | cut -f1))"
