#!/bin/sh
# Starts dist/Navi.app on a profile of its own, uses it a little from the
# keyboard and the mouse, and keeps pictures of the screen and what the
# application logged.
#
#   scripts/try-macos.sh <folder to write into>
#
# It is what the build pipeline runs to see the application work on a Mac,
# where nobody watches. The profile is a new one each time, in the system's
# temporary folder: the user's own is never touched. The keys are pressed
# through System Events and the mouse through cliclick, when it is
# installed. The system lets a program do either only once the user allowed
# it to control the computer: where it is not allowed, those steps say so
# and the rest goes on.
set -u

out="${1:?the folder to write into}"
root="$(cd "$(dirname "$0")/.." && pwd)"
program="$root/dist/Navi.app/Contents/MacOS/Navi"
profile="$(mktemp -d)"

mkdir -p "$out"
out="$(cd "$out" && pwd)"

# The page it starts on: a link large enough to be pressed without looking
# for it, and a word to find.
cat > "$profile/start.html" <<'PAGE'
<!doctype html>
<meta charset="utf-8">
<title>Trial page</title>
<body style="margin:0;font:20px -apple-system,sans-serif">
<a href="https://example.org/" style="display:block;padding:110px 40px;background:#dfe6f5">A link to peek at</a>
<p style="padding:40px">A word to find in this page: heron. And once more, heron.</p>
<input placeholder="a field" style="margin:0 40px;font:inherit">
PAGE

BROWSER_PROFILE="$profile" BROWSER_LOG=debug "$program" "file://$profile/start.html" > "$out/navi.log" 2>&1 &
started=$!

shot() {
    screencapture -x "$out/$1.png" || true
}

# Runs a line of AppleScript on System Events, and says when it could not.
events() {
    osascript -e "tell application \"System Events\" to $1" > /dev/null 2>> "$out/events.log" \
        || echo "System Events refused: $1"
}

# Uses the mouse, where there is the program for it.
mouse() {
    if command -v cliclick > /dev/null 2>&1; then
        cliclick "$@" > /dev/null 2>> "$out/events.log" || echo "the mouse was refused: $*"
    else
        echo "no cliclick: skipped the mouse for $*"
    fi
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

# Where the application's window is on the screen, as the system tells it.
window_at() {
    osascript -e 'tell application "System Events" to get position of window 1 of (first process whose unix id is '"$1"')' 2>> "$out/events.log" \
        | tr -d ' '
}

# Presses the mouse at one place, moves it to another and lets go, slowly
# enough to be a drag. Then says whether the window of the process moved:
# a tab that is dragged must not take the window with it.
drag_tab() {
    process="$1"; from="$2"; by="$3"; to="$4"; what="$5"
    before="$(window_at "$process")"
    mouse "dd:$from" w:300 "dm:$by" w:300 "dm:$to" w:300 "du:$to"
    sleep 2
    after="$(window_at "$process")"
    if [ -z "$before" ]; then
        echo "dragging $what: the window's place could not be read"
    elif [ "$before" = "$after" ]; then
        echo "dragging $what: the window stayed at $before"
    else
        echo "dragging $what: THE WINDOW MOVED from $before to $after"
    fi
}

# The window, then the page a little later.
sleep 12
shot 01-started
sleep 8

# Whether each helper process runs in Chromium's sandbox, as the system
# tells it (`sandbox_check`, with no operation: whether there is one).
for helper in $(pgrep -f "Navi Helper"); do
    kind="$(ps -o command= -p "$helper" | grep -o -- "--type=[a-z-]*" | head -1)"
    boxed="$(python3 -c "import ctypes, sys; print(ctypes.CDLL(\"/usr/lib/libSystem.dylib\").sandbox_check(int(sys.argv[1]), None, 0))" "$helper" 2>/dev/null)"
    case "$boxed" in
        1) echo "helper $helper ${kind:-(no type)}: sandboxed" ;;
        0) echo "helper $helper ${kind:-(no type)}: NOT SANDBOXED" ;;
        *) echo "helper $helper ${kind:-(no type)}: could not tell" ;;
    esac
done

if kill -0 "$started" 2>/dev/null; then
    settle
    sleep 1
    shot 02-in-front

    # The page's menu is the system's own: asked for under the link, then
    # its first line that can be chosen is, from the keyboard.
    mouse rc:620,470
    sleep 2
    shot 03-page-menu
    events 'key code 125'
    sleep 1
    events 'key code 36'
    sleep 3
    shot 04-after-menu

    # A peek: the link, pressed with Shift held. Then away from it.
    settle
    mouse kd:shift c:620,200 ku:shift
    sleep 7
    shot 05-peek
    events 'key code 53'
    sleep 2
    shot 06-peek-closed

    # A new tab, from the page: the command bar opens.
    settle
    events 'keystroke "t" using command down'
    sleep 2
    shot 07-new-tab-asked

    # An address typed in it, and gone to.
    events 'keystroke "example.org"'
    sleep 1
    shot 08-address-typed
    events 'key code 36'
    sleep 8
    shot 09-second-page

    # Find in the page, which the page hears of first, then away from it.
    settle
    events 'keystroke "f" using command down'
    sleep 1
    events 'keystroke "domain"'
    sleep 2
    shot 10-find
    events 'key code 53'
    sleep 1

    # A tab's menu, the system's too, and away from it.
    mouse rc:90,183
    sleep 2
    shot 11-tab-menu
    events 'key code 53'
    sleep 1

    # A tab dragged under the other one in the sidebar: the tabs change
    # places, and the window stays where it is.
    settle
    drag_tab "$started" 90,183 90,205 90,232 "a tab in the sidebar"
    shot 11b-tab-dragged

    # The sidebar folds from the keyboard.
    settle
    events 'keystroke "b" using {command down, shift down}'
    sleep 2
    shot 12-sidebar-folded
    events 'keystroke "b" using {command down, shift down}'
    sleep 1

    # Quit, as the menu bar's item does.
    settle
    events 'keystroke "q" using command down'
    sleep 6
    shot 13-after-quit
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

# Once more with the tabs in a strip at the top, where the system's title
# bar would be: a tab dragged there must not move the window either.
strip="$(mktemp -d)"
printf '{ "layout": "tab-strip" }\n' > "$strip/settings.json"
BROWSER_PROFILE="$strip" BROWSER_LOG=debug "$program" "file://$profile/start.html" "https://example.org/" > "$out/navi-strip.log" 2>&1 &
second=$!
sleep 18
if kill -0 "$second" 2>/dev/null; then
    events 'set frontmost of (first process whose unix id is '"$second"') to true'
    sleep 1
    shot 14-strip
    drag_tab "$second" 150,43 260,45 420,45 "a tab in the strip at the top"
    shot 15-strip-tab-dragged
    # The empty end of the strip does move the window, as a title bar does.
    before="$(window_at "$second")"
    mouse dd:900,43 w:300 dm:920,80 w:300 dm:940,120 w:300 du:940,120
    sleep 2
    echo "dragging the empty end of the strip: the window went from $before to $(window_at "$second")"
    shot 16-strip-window-moved
    events 'keystroke "q" using command down'
    sleep 5
fi
kill "$second" 2>/dev/null

# Once more on a profile with a mod that restyles a site, served here: the
# page is to come out magenta.
styled="$(mktemp -d)"
site="$(mktemp -d)"
mkdir -p "$styled/mods/trial-styles"
cat > "$styled/mods/trial-styles/mod.json" <<'MOD'
{ "name": "Trial styles", "styles": { "127.0.0.1": "page.css" } }
MOD
printf 'body { background: rgb(255, 0, 170) !important; }\n' > "$styled/mods/trial-styles/page.css"
printf '<!doctype html><title>Styled</title><body style="background:#fff"><h1>A page a mod restyles</h1>\n' > "$site/index.html"
(cd "$site" && python3 -m http.server 8795 --bind 127.0.0.1 > /dev/null 2>&1) &
server=$!
sleep 2
BROWSER_PROFILE="$styled" BROWSER_LOG=debug "$program" "http://127.0.0.1:8795/" > "$out/navi-styled.log" 2>&1 &
third=$!
sleep 15
if kill -0 "$third" 2>/dev/null; then
    events 'set frontmost of (first process whose unix id is '"$third"') to true'
    sleep 1
    shot 17-site-restyled
    grep -m1 "adds [1-9][0-9]* bytes of styles" "$out/navi-styled.log" | cut -c1-200 \
        || echo "the page took no styles from the mod"
    events 'keystroke "q" using command down'
    sleep 5
fi
kill "$third" "$server" 2>/dev/null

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
