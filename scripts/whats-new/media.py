#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow==12.0.0", "numpy>=2,<3", "imageio-ffmpeg==0.6.0"]
# ///
"""Makes the pictures and the clips of the "What's new" page.

    uv run scripts/whats-new/media.py <command> --help

    capture  a window of a running browser, by its process, to a PNG
    still    a PNG cropped and scaled, as a WebP (or PNG) for the notes
    clip     a folder of frames as an animated WebP for the notes
    set      a picture or a clip on a ground, for a README, a release or a post
    convert  a clip to a GIF or an MP4, for a place that takes no WebP
    sheet    a clip's frames side by side in one PNG, to check its motion
    info     the size, the frames and the weight of pictures and clips

The page draws the ground, the round corners and the shadow itself, from
fndn's tokens, in light and in dark. What `still` and `clip` make for it is
the bare picture. `set` draws the same around one, for everywhere else.
See docs/whats-new-media.md.
"""

import argparse
import json
import math
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[2]
TOKENS = ROOT / "crates/fndn/spec/tokens.json"

# The grounds, each from one of fndn's tag hues to another. The page has the
# same table: `ground_hues` in crates/app/src/whats_new.rs.
GROUNDS = {
    "dusk": ("blue", "purple"),
    "dawn": ("orange", "pink"),
    "sea": ("cyan", "blue"),
    "meadow": ("green", "cyan"),
    "plain": None,
}
# How much of the hue is laid on the page's colour, as in the page.
GROUND_TINT = {"light": 0.42, "dark": 0.38}


# Colours

def srgb(oklch):
    """The sRGB of a token written `oklch(L C H)` or `oklch(L C H / A)`."""
    parts = [float(part) for part in re.findall(r"[-\d.]+", oklch)]
    lightness, chroma, hue = parts[:3]
    a, b = chroma * math.cos(math.radians(hue)), chroma * math.sin(math.radians(hue))
    l = (lightness + 0.39633778 * a + 0.21580376 * b) ** 3
    m = (lightness - 0.105561346 * a - 0.06385417 * b) ** 3
    s = (lightness - 0.08948418 * a - 1.2914855 * b) ** 3
    linear = (
        4.0767417 * l - 3.3077116 * m + 0.23096994 * s,
        -1.268438 * l + 2.6097574 * m - 0.34131938 * s,
        -0.0041960863 * l - 0.7034186 * m + 1.7076147 * s,
    )
    return tuple(
        12.92 * c if c <= 0.0031308 else 1.055 * c ** (1 / 2.4) - 0.055
        for c in (min(max(c, 0.0), 1.0) for c in linear)
    )


def token(name, mode):
    value = json.loads(TOKENS.read_text())["color"][name]["$value"]
    return np.array(srgb(value[mode] if isinstance(value, dict) else value))


def ground_ends(name, mode):
    base = token("page", mode)
    hues = GROUNDS[name]
    if hues is None:
        return token("canvas", mode), token("canvas", mode)
    tint = GROUND_TINT[mode]
    return tuple(base * (1 - tint) + token(f"tag-{hue}", mode) * tint for hue in hues)


def ground(name, mode, size):
    """The ground, from its top left corner to its bottom right one."""
    width, height = size
    start, end = ground_ends(name, mode)
    x = np.linspace(0, 1, width)[None, :]
    y = np.linspace(0, 1, height)[:, None]
    along = ((x + y) / 2)[..., None]
    colors = (start * (1 - along) + end * along) * 255
    # Half a step of noise: without it, a soft gradient shows its bands.
    noise = np.random.default_rng(7).uniform(-0.5, 0.5, (height, width, 1))
    return Image.fromarray(np.clip(colors + noise + 0.5, 0, 255).astype(np.uint8), "RGB")


# Reading and cropping

def rect(text):
    parts = [int(part) for part in text.split(",")]
    if len(parts) != 4:
        raise argparse.ArgumentTypeError("written x,y,width,height, in the picture's pixels")
    return parts


def cut(image, crop, width):
    """`image` cropped, then scaled to `width`. Never scaled up: it would
    only blur."""
    if crop:
        x, y, w, h = crop
        if x + w > image.width or y + h > image.height:
            sys.exit(f"the crop {crop} goes past the picture, {image.width}x{image.height}")
        image = image.crop((x, y, x + w, y + h))
    if width and width < image.width:
        image = image.resize(
            (width, round(image.height * width / image.width)), Image.Resampling.LANCZOS
        )
    return image


def frames_of(folder, frame_ms):
    """The frames of a folder with how long each shows, in ms.

    The rehearsal names each frame with when it was drawn, and where the
    pointer was in it: `012-0208ms-340x96.png`. Others are taken in the order of their names, `frame_ms` each.
    """
    paths = sorted(Path(folder).glob("*.png"))
    if not paths:
        sys.exit(f"no PNG in {folder}")
    times = [re.search(r"-(\d+)ms", path.stem) for path in paths]
    if all(times):
        at = [int(time.group(1)) for time in times]
        lasts = [max(after - before, 1) for before, after in zip(at, at[1:])]
        return paths, lasts + [lasts[-1] if lasts else frame_ms]
    return paths, [frame_ms] * len(paths)


def thinned(paths, lasts, fps):
    """At most `fps` frames a second: a display's 120 are more than a clip
    needs, and each weighs. The time of a frame left out goes to the one
    before it."""
    least = 1000 / fps
    kept, spent, due = [], 0.0, 0.0
    for path, last in zip(paths, lasts):
        if not kept or spent + 1 >= due:
            kept.append([path, 0.0])
            due = max(due + least, spent + least / 2)
        kept[-1][1] += last
        spent += last
    return kept


# An arrow as the system draws its own, in points, its tip at 0, 0.
ARROW = [(0, 0), (0, 16.5), (3.9, 12.9), (6.3, 18.6), (9, 17.4), (6.6, 11.9), (11.9, 11.9)]


def with_pointer(image, path):
    """`image` with the pointer where the frame's name says it was. The
    window's own frames have none: the system draws it."""
    at = re.search(r"ms-(-?\d+)x(-?\d+)$", path.stem)
    if not at:
        return image
    x, y = int(at.group(1)), int(at.group(2))
    # Drawn four times larger on its own, then scaled down, for soft edges.
    side = 56
    arrow = Image.new("RGBA", (side * 4, side * 4))
    points = [((px * 2 + 6) * 4, (py * 2 + 6) * 4) for px, py in ARROW]
    draw = ImageDraw.Draw(arrow)
    draw.line([*points, points[0], points[1]], fill="white", width=16, joint="curve")
    draw.polygon(points, fill="black")
    arrow = arrow.resize((side, side), Image.Resampling.LANCZOS)
    layer = Image.new("RGBA", image.size)
    layer.paste(arrow, (x - 6, y - 6))
    return Image.alpha_composite(image.convert("RGBA"), layer)


def pages_of(written):
    """The pages of a clip: `page.png` from its start, `other.png@820` from
    that many ms into it."""
    pages = []
    for page in written or []:
        path, _, at = page.rpartition("@") if re.search(r"@\d+$", page) else (page, "", "0")
        pages.append((int(at), Image.open(path).convert("RGBA")))
    return sorted(pages, key=lambda page: page[0])


def turned(pages, paths, part):
    """`pages` in the order given, each from when `part` of the frames, the
    address, changes: the times are not the same from one run to the next."""
    x, y, width, height = part
    since, last = [0], None
    for path in paths:
        now = Image.open(path).convert("RGB").crop((x, y, x + width, y + height))
        if last is not None and ImageChops.difference(now, last).getbbox():
            since.append(int(re.search(r"-(\d+)ms", path.stem).group(1)))
        last = now
    if len(since) != len(pages):
        sys.exit(f"{len(pages)} pages are given, and the part shows {len(since)}")
    return [(at, page) for at, (_, page) in zip(since, pages)]


def over_page(image, pages, at, keep):
    """`image`, drawn at `at` ms, over the picture of the same window with
    its page that is there by then: the window's own frames are clear where
    the engine draws the page. What `keep` holds is taken from the picture
    whatever the frame has there: the system draws the window's buttons."""
    shown = [page for since, page in pages if since <= at]
    if not shown:
        return image
    page = shown[-1]
    if page.size != image.size:
        sys.exit(f"the page's picture is {page.size}, the frames are {image.size}")
    whole = Image.alpha_composite(page, image.convert("RGBA"))
    if keep:
        x, y, width, height = keep
        whole.paste(page.crop((x, y, x + width, y + height)), (x, y))
    return whole


def animation(path):
    """The frames of an animated picture, whole, with their times."""
    image = Image.open(path)
    frames = []
    for index in range(getattr(image, "n_frames", 1)):
        image.seek(index)
        image.load()
        frames.append((image.convert("RGBA"), image.info.get("duration", 0)))
    return frames


def save_clip(frames, out, quality):
    """`frames`, pairs of a picture and its ms, as an animated WebP. A frame
    like the one before it only lengthens it."""
    kept = []
    for image, last in frames:
        if kept and np.array_equal(np.asarray(kept[-1][0]), np.asarray(image)):
            kept[-1][1] += last
        else:
            kept.append([image, last])
    kept[0][0].save(
        out,
        save_all=True,
        append_images=[image for image, _ in kept[1:]],
        duration=[max(round(last), 1) for _, last in kept],
        loop=0,
        quality=quality,
        method=6,
        # A key frame each second or so at most: seeking is never needed.
        kmin=30,
        kmax=60,
    )


def told(path):
    image = Image.open(path)
    count = getattr(image, "n_frames", 1)
    line = f"{path}: {image.width}x{image.height}, {Path(path).stat().st_size / 1024:.0f} KB"
    if count > 1:
        seconds = sum(last for _, last in animation(path)) / 1000
        line += f", {count} frames in {seconds:.1f} s"
    print(line)


# Commands

WINDOWS = """
ObjC.import('CoreGraphics');
const list = ObjC.deepUnwrap(ObjC.castRefToObject(
  $.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0)));
JSON.stringify(list.filter(w => w.kCGWindowOwnerPID === ASKED && w.kCGWindowLayer === 0)
  .map(w => ({ id: w.kCGWindowNumber, ...w.kCGWindowBounds })));
"""


def capture(args):
    # A browser just started has no window for a moment.
    for _ in range(20):
        listed = subprocess.run(
            ["osascript", "-l", "JavaScript", "-e", WINDOWS.replace("ASKED", str(args.pid))],
            capture_output=True, text=True, check=True,
        ).stdout
        windows = json.loads(listed)
        if windows:
            break
        time.sleep(0.5)
    else:
        sys.exit(f"the process {args.pid} has no window on the screen")
    # An extension's popup is a window too: the browser's is the largest.
    window = max(windows, key=lambda window: window["Width"] * window["Height"])
    if args.screen:
        where = [str(round(window[side])) for side in ("X", "Y", "Width", "Height")]
        command = ["screencapture", "-x", "-R", ",".join(where), args.out]
    else:
        command = ["screencapture", "-x", "-o", "-l", str(window["id"]), args.out]
    subprocess.run(command, check=True)
    told(args.out)


def still(args):
    image = cut(Image.open(args.picture).convert("RGB"), args.crop, args.width)
    if args.out.endswith(".png"):
        image.save(args.out, optimize=True)
    else:
        image.save(args.out, quality=args.quality, method=6)
    told(args.out)


def clip(args):
    kept = thinned(*frames_of(args.frames, 1000 / args.fps), args.fps)
    if args.start or args.end:
        inside, at = [], 0
        for path, last in kept:
            if at >= args.start and (args.end is None or at < args.end):
                inside.append([path, last])
            at += last
        kept = inside
    if not kept:
        sys.exit("nothing is left between --start and --end")
    # The end is held before the clip begins again: it can be read.
    kept[-1][1] += args.hold
    # The pages a rehearsal says it turned to are beside its frames' folder.
    told_pages = Path(args.frames) / "pages.txt"
    if not args.page and told_pages.exists():
        args.page = [str(Path(args.frames).parent / page)
                     for page in told_pages.read_text().split("\n") if page]
    pages = pages_of(args.page)
    if args.turns:
        pages = turned(pages, [path for path, _ in kept], args.turns)

    def made(path):
        named = re.search(r"-(\d+)ms", path.stem)
        at = int(named.group(1)) if named else 0
        image = over_page(Image.open(path), pages, at, args.keep)
        if args.pointer:
            image = with_pointer(image, path)
        return cut(image.convert("RGB"), args.crop, args.width)

    frames = ((made(path), last) for path, last in kept)
    save_clip(frames, args.out, args.quality)
    told(args.out)


def rounded(size, radius):
    """A mask of round corners, drawn four times larger and scaled down."""
    mask = Image.new("L", (size[0] * 4, size[1] * 4), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, size[0] * 4 - 1, size[1] * 4 - 1), radius * 4, fill=255
    )
    return mask.resize(size, Image.Resampling.LANCZOS)


def set_on_ground(args):
    frames = animation(args.picture)
    size = frames[0][0].size
    pad, scale = args.padding, args.scale
    canvas = (size[0] + 2 * pad, size[1] + 2 * pad)
    # A shape for the whole, as wide over high: the ground grows on the
    # short side, so pictures of other shapes line up side by side.
    if args.aspect:
        wide, high = (float(part) for part in args.aspect.split(":"))
        if canvas[0] * high < canvas[1] * wide:
            canvas = (round(canvas[1] * wide / high), canvas[1])
        else:
            canvas = (canvas[0], round(canvas[0] * high / wide))
    at = ((canvas[0] - size[0]) // 2, (canvas[1] - size[1]) // 2)
    base = ground(args.ground, args.mode, canvas).convert("RGBA")
    mask = rounded(size, args.radius * scale)
    # Two shadows, as fndn's elevations: one close, one far and soft.
    for down, blur, strength in ((4, 8, 0.16), (24, 48, 0.28)):
        shade = Image.new("L", canvas, 0)
        shade.paste(mask.point(lambda value, by=strength: int(value * by)),
                    (at[0], at[1] + down * scale // 2))
        shade = shade.filter(ImageFilter.GaussianBlur(blur * scale / 4))
        base = Image.composite(Image.new("RGBA", canvas, (0, 0, 0, 255)), base, shade)
    made = []
    for image, last in frames:
        whole = base.copy()
        whole.paste(image, at, mask)
        made.append((whole.convert("RGB"), last))
    if len(made) > 1:
        save_clip(made, args.out, args.quality)
    elif args.out.endswith(".webp"):
        made[0][0].save(args.out, quality=args.quality, method=6)
    else:
        made[0][0].save(args.out)
    told(args.out)


def convert(args):
    import imageio_ffmpeg

    ffmpeg = imageio_ffmpeg.get_ffmpeg_exe()
    with tempfile.TemporaryDirectory() as folder:
        listed = ["ffconcat version 1.0"]
        for index, (image, last) in enumerate(animation(args.clip)):
            image.convert("RGB").save(Path(folder) / f"{index:04}.png")
            listed += [f"file {index:04}.png", f"duration {last / 1000:.3f}"]
        # The last frame's time counts only when a frame follows it.
        listed.append(listed[-2])
        (Path(folder) / "frames.txt").write_text("\n".join(listed))
        command = [ffmpeg, "-y", "-loglevel", "error", "-f", "concat",
                   "-i", str(Path(folder) / "frames.txt")]
        if args.out.endswith(".gif"):
            command += ["-vf", f"fps={args.fps},split[a][b];[a]palettegen=stats_mode=diff[p];"
                        "[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle"]
        elif args.out.endswith(".mp4"):
            command += ["-vf", f"fps={args.fps},scale=trunc(iw/2)*2:trunc(ih/2)*2",
                        "-c:v", "libx264", "-crf", "20", "-preset", "veryslow",
                        "-pix_fmt", "yuv420p", "-movflags", "+faststart"]
        else:
            sys.exit("a clip is converted to a .gif or an .mp4")
        subprocess.run([*command, args.out], check=True)
    print(f"{args.out}: {Path(args.out).stat().st_size / 1024:.0f} KB")


def sheet(args):
    path = Path(args.clip)
    if path.is_dir():
        paths, lasts = frames_of(path, 40)
        frames = [(Image.open(path).convert("RGB"), last) for path, last in zip(paths, lasts)]
    else:
        frames = animation(path)
    step = max(1, math.ceil(len(frames) / args.most))
    shown, at = [], 0
    for index, (image, last) in enumerate(frames):
        if index % step == 0:
            shown.append((image, at))
        at += last
    width = args.width
    height = round(shown[0][0].height * width / shown[0][0].width)
    rows = math.ceil(len(shown) / args.columns)
    whole = Image.new("RGB", (args.columns * (width + 8), rows * (height + 24)), "white")
    draw = ImageDraw.Draw(whole)
    for index, (image, at) in enumerate(shown):
        x = index % args.columns * (width + 8)
        y = index // args.columns * (height + 24)
        whole.paste(image.convert("RGB").resize((width, height)), (x, y + 16))
        draw.text((x, y + 2), f"{at:.0f} ms", fill="black")
    whole.save(args.out)
    told(args.out)


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    commands = parser.add_subparsers(required=True, metavar="command")

    def command(name, run, help):
        made = commands.add_parser(name, help=help, description=help)
        made.set_defaults(run=run)
        return made

    one = command("capture", capture, "a window, by its process, to a PNG")
    one.add_argument("pid", type=int)
    one.add_argument("out")
    one.add_argument("--screen", action="store_true",
                     help="capture its place on the screen, not the window alone: a video in "
                          "a page shows, and so does what covers the window")

    one = command("still", still, "a picture for the notes")
    one.add_argument("picture")
    one.add_argument("out")
    one.add_argument("--crop", type=rect, metavar="X,Y,W,H")
    one.add_argument("--width", type=int, help="scale down to this many pixels")
    one.add_argument("--quality", type=int, default=90)

    one = command("clip", clip, "a clip for the notes, from a folder of frames")
    one.add_argument("frames")
    one.add_argument("out")
    one.add_argument("--crop", type=rect, metavar="X,Y,W,H")
    one.add_argument("--width", type=int, help="scale down to this many pixels")
    one.add_argument("--fps", type=float, default=30, help="frames a second, at most")
    one.add_argument("--start", type=float, default=0, metavar="MS")
    one.add_argument("--end", type=float, metavar="MS")
    one.add_argument("--hold", type=float, default=1200, metavar="MS",
                     help="how much longer the last frame shows")
    one.add_argument("--quality", type=int, default=95)
    one.add_argument("--pointer", action="store_true",
                     help="draw the pointer where the rehearsal had it")
    one.add_argument("--page", metavar="PNG[@MS]", action="append",
                     help="a picture of the same part of the window with its page, to show "
                          "where the frames are clear, from that many ms on; again for "
                          "another page later. Without it, those of the script's `turn`s")
    one.add_argument("--turns", type=rect, metavar="X,Y,W,H",
                     help="the pages are in order, the next one each time this part of the "
                          "frames changes: the address")
    one.add_argument("--keep", type=rect, metavar="X,Y,W,H",
                     help="a part taken from the page's picture and not from the frames: "
                          "the window's buttons")

    one = command("set", set_on_ground, "a picture or a clip on a ground")
    one.add_argument("picture")
    one.add_argument("out")
    one.add_argument("--ground", choices=GROUNDS, default="dusk")
    one.add_argument("--mode", choices=["light", "dark"], default="light")
    one.add_argument("--padding", type=int, default=96, help="pixels on each side")
    one.add_argument("--radius", type=int, default=10, help="of the corners, before --scale")
    one.add_argument("--scale", type=int, default=2, help="pixels a point: 2 for retina")
    one.add_argument("--aspect", help="of the whole, as 3:2: the ground grows to it")
    one.add_argument("--quality", type=int, default=85)

    one = command("convert", convert, "a clip to a GIF or an MP4")
    one.add_argument("clip")
    one.add_argument("out")
    one.add_argument("--fps", type=float, default=25)

    one = command("sheet", sheet, "a clip, or a folder of frames, as one picture")
    one.add_argument("clip")
    one.add_argument("out")
    one.add_argument("--most", type=int, default=24)
    one.add_argument("--columns", type=int, default=6)
    one.add_argument("--width", type=int, default=240)

    one = command("info", lambda args: [told(path) for path in args.files], "what files are")
    one.add_argument("files", nargs="+")

    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
