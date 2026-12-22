# Making the pictures of "What's new"

The page's pictures and clips are made by scripts, so that they can be made
again when the interface changes. This page says how. What the notes can
hold, and the room each layout gives a picture, is in
[releasing.md](releasing.md#whats-new).

Three things are used, all in `scripts/whats-new/`:

| | |
| --- | --- |
| `rehearse.sh` | plays a script in the real browser and writes what it draws |
| `media.py` | crops and scales pictures, and makes clips of frames |
| `make.sh` | makes the present notes' files from their rehearsals |

`media.py` runs with [uv](https://docs.astral.sh/uv/), which fetches what it
needs. Everything here is for a Mac.

## From start to end

```sh
# 1. The browser with the rehearsal in it, and its bundle.
cargo build --workspace --bins --features browser/rehearsal,gpui_platform/test-support
sh scripts/bundle-macos.sh debug

# 2. Each scene. The window has to stay in front: leave the Mac alone.
for scene in folders passwords health glass search swipe agents playing downloads \
    extensions active; do
    scripts/whats-new/rehearse.sh \
        scripts/whats-new/rehearsals/$scene.txt /tmp/rehearsals/$scene
done

# 3. The files of the notes.
scripts/whats-new/make.sh /tmp/rehearsals crates/app/assets/whats-new

# 4. Look at the motion, a frame at a time.
uv run scripts/whats-new/media.py sheet \
    crates/app/assets/whats-new/swipe.webp /tmp/swipe.png
```

A debug build shows the draft at the top of `about:whats-new`.

## Rehearsals

A rehearsal is a text file of steps: open these tabs, move the pointer
there, press, record what follows. They are listed at the top of
`crates/app/src/shell/rehearsal.rs`, and `rehearsals/` has one for each
picture of the notes.

- It runs on a **new profile, thrown away after it**, with example sites
  that `pages.py` serves under invented names. No personal data can show,
  and none may be added: no real site, name or address.
- The frames are the window's own, read back from GPUI. Nothing of the
  screen is in them, and the pointer is drawn after, by `--pointer`.
- A web page is drawn by the engine in a view of its own, so the frames are
  clear where it is. `screen` takes the whole window once with its page, and
  `clip --page` puts that behind the frames. `--turns` changes the page
  when the address in the frames does; or the script says when, with
  `turn`.
- What is in a page hears the system alone: `touch` clicks there with the
  system's own pointer, through [cliclick](https://github.com/BlueM/cliclick),
  and only while the window is in front.
- A translucent window shows what is behind it. `rehearse.sh` puts
  `backdrop.swift` there for a script with `glass`: colours of our own, over
  the user's wallpaper and windows. `screen <name> 60` takes the window with
  60 points of them around it.
- The logins of `rehearsals/logins.csv` are invented, and their passwords
  are of nobody. The Passwords page asks Have I Been Pwned about them, as it
  does for anyone: five characters of a hash of each.
- The feature `rehearsal` is in no release. `gpui_platform/test-support`
  goes on the command line, and not in `Cargo.toml`: there it would add
  some 460 lines to `Cargo.lock` for everyone.

`media.py capture` takes a picture of any running browser's window, for a
still that needs no script.

## Pictures

The page draws the ground, the round corners and the shadow, from fndn's
tokens. A picture is the bare part of the window, so one file does for light
and dark. Crop to what the words are about: a whole window is too small to
read in half a row. For a README or a post, `media.py set` draws the same
ground around a picture.

## Clips

A clip is an **animated WebP**. The swipe between spaces, 1000 by 679
pixels and six seconds, weighs as follows from the same frames:

| | Size | |
| --- | --- | --- |
| MP4 (H.264) | 169 KB | needs a video decoder, which GPUI does not have |
| **WebP, quality 95** | **419 KB** | what is used |
| WebP, quality 82 | 254 KB | twice the residue where things moved |
| WebP, lossless | 999 KB | |
| APNG | 1511 KB | lossless; GPUI does not play it |
| GIF | 1745 KB | 256 colours: gradients are dithered |

WebP is also read by a crate that was already built in (`image-webp`), so
the browser does not grow by a decoder.

GPUI can play a WebP by itself, but reads all its frames first: 831 MB for
the clip of the folders. `crates/app/src/clip.rs` reads one at a time
instead. Measured on an Apple silicon Mac with that clip playing, in an
optimised build, the browser's main process takes 5 to 20% of a core and 260 MB.
Paused or scrolled out of view, it takes none. Less motion asked of the
system shows the first frame, with a button to play it.

A clip over 1 MB is refused: `--quality 90` takes a quarter off the folders'.
Keep a clip at ten seconds at most and one idea, and hold its end (`--hold`) so
that it can be read before it starts again.

## The README's pictures

The README's pictures are in `docs/images/readme/`: the first in light and
in dark, as GitHub is, and six on grounds of their own. Play the `readme`
scenes, then make the files:

```sh
for scene in readme readme-blocker readme-logins; do
    scripts/whats-new/rehearse.sh \
        scripts/whats-new/rehearsals/$scene.txt /tmp/rehearsals/$scene
done
scripts/whats-new/make-readme.sh /tmp/rehearsals docs/images/readme
```

A page under `/ads` asks for the files of real trackers, for the
blocker to refuse; what its lists do not name is fetched. `mods.webp` is not made here. `set --aspect` grows the ground on the short side, so that
pictures of other shapes line up in the README's table.

## Ready-made tools

None is needed. As read on their sites in December 2026:

| | Better than the scripts at | Price |
| --- | --- | --- |
| Screen Studio | zooming on the pointer by itself, smoothed pointer, sound | $29 a month, or $9 a month paid yearly |
| CleanShot X | a quick capture by hand, notes on a picture, smart zooms | $35 once, $19 a year for updates |
| Xnapper | a pretty still in seconds | from $29.99 once |
| Shottr | the same, light and cheap | $12 once |
| Pika | stills from a web page, with templates | free with a watermark, $15 a month |
| Rotato | 3D mockups of devices | paid once |

They record the screen by hand, so a clip is not made again the same after a
change, and none lists animated WebP: `media.py` would still be needed for
that. For the notes, the scripts are enough. For a film on a site or a
social post, **Screen Studio** is the one to pick, for its zooms, taken for
the month it is needed. For everyday captures, CleanShot X.
