#!/bin/sh
# Makes the README's pictures from what the `readme` rehearsals left, and
# from the notes' own files:
#
#     scripts/whats-new/make-readme.sh <folder of the rehearsals> <where to>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
from=$1
to=$2
notes="$here/../../crates/app/assets/whats-new"
mkdir -p "$to"
cut="$(mktemp -d)"
trap 'rm -rf "$cut"' EXIT
media() { uv run -q "$here/media.py" "$@"; }

# The whole window. The radius is a window's own.
media set "$from/readme/hero.png" "$to/hero-light.webp" --ground dusk --mode light \
    --aspect 16:10 --padding 120 --radius 27
media set "$from/readme/hero-dark.png" "$to/hero-dark.webp" --ground dusk --mode dark \
    --aspect 16:10 --padding 120 --radius 27

# The cards of the table, all 3:2.
card() { # <picture> <name> <ground> [<more>...]
    picture=$1 name=$2 on=$3
    shift 3
    media set "$picture" "$to/$name.webp" --ground "$on" --aspect 3:2 --padding 56 "$@"
}
media still "$from/readme-blocker/blocker.png" "$cut/blocker.png" --crop 0,0,1470,980 --width 1100
media still "$from/readme-logins/logins.png" "$cut/logins.png" --crop 0,0,1470,980 --width 1100
card "$cut/blocker.png" blocker meadow --radius 24
card "$cut/logins.png" passwords dawn --radius 24
card "$notes/folders.webp" folders sea --padding 80 --quality 82
card "$notes/search.webp" search dusk --quality 82
card "$notes/agents.webp" agents dusk
media still "$notes/glass.webp" "$to/glass.webp" --crop 27,0,1646,1097 --width 1200
