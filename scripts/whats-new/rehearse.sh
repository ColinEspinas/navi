#!/bin/sh
# Plays a rehearsal in dist/Navi.app, on a new profile thrown away after it,
# with the example sites served.
#
#   scripts/whats-new/rehearse.sh <script> <folder to write into> [light|dark]
#
# The application is one built with the rehearsal (see
# docs/whats-new-media.md). Its window has to be in front as it plays: leave
# the Mac alone until it quits, at the end of the script. Nothing is typed
# or clicked outside that window.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
script="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
mode="${3:-light}"
program="$here/../../dist/Navi.app/Contents/MacOS/Navi"

profile="$(mktemp -d "${TMPDIR:-/tmp}/navi-rehearsal.XXXXXX")"
printf '{ "appearance": "%s" }\n' "$mode" > "$profile/settings.json"
# The profile last ran this version: no notice of an update shows.
sed -n 's/^version = "\(.*\)"/{ "version": "\1" }/p' "$here/../../Cargo.toml" | head -1 \
    > "$profile/last-version.json"
# A window that lets what is behind it through has our own colours there, and
# nothing of the user's screen.
behind=
if grep -q '^glass ' "$script"; then
    swiftc -o "$profile/backdrop" "$here/backdrop.swift"
    "$profile/backdrop" &
    behind=$!
    sleep 1
fi
python3 "$here/pages.py" 8950 > /dev/null 2>&1 &
sites=$!
BROWSER_PROFILE="$profile" NAVI_REHEARSE="$script" NAVI_REHEARSE_OUT="$out" \
    "$program" > "$out/navi.log" 2>&1 &
navi=$!
# Whatever happens, neither is left running, and the profile goes.
trap 'kill $navi $sites $behind 2> /dev/null || true; sleep 1; rm -rf "$profile"' EXIT INT TERM
# The system knows the process a moment after it starts.
tries=0
until osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $navi) to true" \
    > /dev/null 2>&1; do
    tries=$((tries + 1))
    if [ "$tries" -ge 20 ]; then
        echo "bring the window to the front by hand: the system did not let this script" >&2
        break
    fi
    sleep 0.5
done

# A script that forgets to quit is ended after two minutes.
waited=0
while kill -0 "$navi" 2> /dev/null && [ "$waited" -lt 120 ]; do
    sleep 1
    waited=$((waited + 1))
done
grep '^rehearsal:' "$out/navi.log" || echo "nothing was written: see $out/navi.log" >&2
