#!/bin/sh
# Starts dist/Navi.app on a profile of its own, uses it a little from the
# keyboard, and keeps pictures of the screen and what the application logged.
#
#   scripts/try-macos.sh <folder to write into> [address]
#
# It is what the build pipeline runs to see the application work on a Mac,
# where nobody watches. The profile is a new one each time, in the system's
# temporary folder: the user's own is never touched. The keys are pressed
# through System Events, which the system lets a program do only once the
# user allowed it to control the computer: where it is not allowed, those
# steps say so and the rest goes on.
set -u

out="${1:?the folder to write into}"
address="${2:-https://example.com}"
root="$(cd "$(dirname "$0")/.." && pwd)"
program="$root/dist/Navi.app/Contents/MacOS/Navi"
profile="$(mktemp -d)"

mkdir -p "$out"
BROWSER_PROFILE="$profile" BROWSER_LOG=debug "$program" "$address" > "$out/navi.log" 2>&1 &
started=$!

shot() {
    screencapture -x "$out/$1.png" || true
}

# Runs a line of AppleScript on System Events, and says when it could not.
events() {
    osascript -e "tell application \"System Events\" to $1" > /dev/null 2>> "$out/events.log" \
        || echo "System Events refused: $1"
}

# The system may ask, in a window of its own, whether what started this may
# find devices on the local network: the question takes the keyboard from
# the application. It is answered no, and the application put back in front.
settle() {
    osascript > /dev/null 2>> "$out/events.log" <<'ASK' && echo "the system asked about the local network: answered no"
tell application "System Events"
    if not (exists process "UserNotificationCenter") then error "nothing asked"
    tell process "UserNotificationCenter"
        if not (exists window 1) then error "nothing asked"
        click (first button of window 1 whose name starts with "Don")
    end tell
end tell
ASK
    events 'set frontmost of (first process whose unix id is '"$started"') to true'
    sleep 1
}

# The window, then the page a little later.
sleep 12
shot 1-started
sleep 13
shot 2-page-loaded

if kill -0 "$started" 2>/dev/null; then
    settle
    sleep 1
    shot 3-in-front

    # A new tab, from the page: the command bar opens.
    events 'keystroke "t" using command down'
    sleep 2
    shot 4-new-tab-asked

    # An address typed in it, and gone to.
    events 'keystroke "example.org"'
    sleep 1
    shot 5-address-typed
    events 'key code 36'
    sleep 8
    shot 6-second-page

    settle
    # Find in the page, which the page hears of first, then away from it.
    events 'keystroke "f" using command down'
    sleep 1
    events 'keystroke "domain"'
    sleep 2
    shot 7-find
    events 'key code 53'
    sleep 1

    settle
    # The sidebar folds from the keyboard.
    events 'keystroke "b" using {command down, shift down}'
    sleep 2
    shot 8-sidebar-folded
    events 'keystroke "b" using {command down, shift down}'
    sleep 1

    settle
    # Quit, as the menu bar's item does.
    events 'keystroke "q" using command down'
    sleep 6
    shot 9-after-quit
fi

if kill -0 "$started" 2>/dev/null; then
    echo "the application is still running at the end: it did not quit when asked"
    ended=1
else
    wait "$started"
    echo "the application ended with code $?"
    ended=0
fi
ps -axo pid,command | grep -i "[N]avi" | cut -c1-160 || true

kill "$started" 2>/dev/null
sleep 3
pkill -f "Navi Helper" 2>/dev/null

find "$profile" -maxdepth 2 -name '*.log' -exec cp {} "$out/" \; 2>/dev/null
find "$profile" -maxdepth 1 -name '*.json' -exec cp {} "$out/" \; 2>/dev/null
echo "--- the application's log, without what it says of each preference"
grep -v "engine::privacy: preference" "$out/navi.log" | cut -c1-300 | tail -n 150
echo "--- what the system logged about the local network"
log show --last 3m --style compact --predicate 'eventMessage CONTAINS[c] "local network" OR eventMessage CONTAINS[c] "LocalNetwork"' 2>/dev/null \
    | grep -v "^Timestamp" | cut -c1-320 | tail -n 25
# Crashes are reported by the system here.
find "$HOME/Library/Logs/DiagnosticReports" -name '*Navi*' -newer "$out/navi.log" -exec cp {} "$out/" \; 2>/dev/null
exit "$ended"
