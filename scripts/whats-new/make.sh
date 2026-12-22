#!/bin/sh
# Makes the pictures and clips of the notes from what the rehearsals left:
#
#     scripts/whats-new/make.sh <folder of the rehearsals> <where to>
#
# The rehearsals are played first, each to a folder of its name (see
# docs/whats-new-media.md). The crops are in pixels, twice the points.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
from=$1
to=$2
media() { uv run "$here/media.py" "$@"; }

# Across the page: the sidebar and enough of the page to know the window.
media clip "$from/folders/folders" "$to/folders.webp" \
    --page "$from/folders/folders-page.png" --keep 20,10,140,50 \
    --crop 0,0,1700,1054 --start 300 --hold 900 --fps 30 --quality 90 --pointer &
# The page behind changes with the space, when the address does.
media clip "$from/swipe/swipe" "$to/swipe.webp" \
    --page "$from/swipe/swipe-first.png" \
    --page "$from/swipe/swipe-second.png" \
    --page "$from/swipe/swipe-first.png" --turns 20,130,340,60 --keep 20,10,140,50 \
    --crop 0,0,1120,760 --width 1000 --hold 700 --fps 30 --pointer &
media clip "$from/playing/playing" "$to/playing.webp" \
    --page "$from/playing/playing-page.png" \
    --crop 0,640,800,600 --start 300 --hold 500 --fps 30 --pointer &
# The pages are those the script turned to.
media clip "$from/passwords/passwords" "$to/passwords.webp" \
    --crop 450,90,1120,760 --width 1000 --start 200 --hold 900 --fps 30 --pointer &
media still "$from/health/health.png" "$to/health.webp" \
    --crop 510,180,1400,950 --width 1000 &
# The bar over the page, which it dims.
media clip "$from/search/search" "$to/search.webp" \
    --page "$from/search/search-page.png" \
    --crop 520,130,1400,950 --width 1000 --start 200 --hold 900 --fps 30 &
# The window with what is behind it: no ground goes round this one.
media still "$from/glass/glass.png" "$to/glass.webp" --width 1700 &
media clip "$from/active/active" "$to/active.webp" \
    --page "$from/active/active-page.png" --keep 20,10,140,50 \
    --crop 0,0,800,600 --start 200 --hold 500 --fps 30 --pointer &
media still "$from/extensions/extensions.png" "$to/extensions.webp" \
    --crop 250,30,1060,795 --width 800 &
media still "$from/downloads/downloads.png" "$to/downloads.webp" \
    --crop 16,56,1040,780 --width 800 &
media still "$from/agents/agents.png" "$to/agents.webp" \
    --crop 880,178,1120,760 --width 1000 &
wait
