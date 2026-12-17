#!/bin/sh
# Starts dist/Navi.app on a profile of its own, long enough to load a page,
# and keeps a picture of the screen and what the application logged.
#
#   scripts/try-macos.sh <folder to write into> [address]
#
# It is what the build pipeline runs to see the application start on a Mac,
# where nobody watches. The profile is a new one each time, in the system's
# temporary folder: the user's own is never touched.
set -u

out="${1:?the folder to write into}"
address="${2:-https://example.com}"
root="$(cd "$(dirname "$0")/.." && pwd)"
program="$root/dist/Navi.app/Contents/MacOS/Navi"
profile="$(mktemp -d)"

mkdir -p "$out"
BROWSER_PROFILE="$profile" BROWSER_LOG=debug "$program" "$address" > "$out/navi.log" 2>&1 &
started=$!

# The window, then the page a little later.
sleep 15
screencapture -x "$out/screen-15s.png" || true
sleep 25
screencapture -x "$out/screen-40s.png" || true

if kill -0 "$started" 2>/dev/null; then
    echo "the application is still running after 40 seconds"
    running=0
else
    wait "$started"
    echo "the application ended on its own, with code $?"
    running=1
fi
ps -axo pid,command | grep -i "[N]avi" | cut -c1-160 || true

kill "$started" 2>/dev/null
sleep 3
pkill -f "Navi Helper" 2>/dev/null

find "$profile" -name '*.log' -exec cp {} "$out/" \; 2>/dev/null
echo "--- the profile"
ls -R "$profile" | head -40
echo "--- the last of the log"
tail -n 120 "$out/navi.log"
# Crashes are reported by the system here.
ls -t "$HOME/Library/Logs/DiagnosticReports" 2>/dev/null | head -5
find "$HOME/Library/Logs/DiagnosticReports" -name '*Navi*' -newer "$out/navi.log" -exec cp {} "$out/" \; 2>/dev/null
exit "$running"
