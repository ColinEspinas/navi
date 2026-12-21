#!/usr/bin/env python3
"""Serves the example sites the pictures of the "What's new" page show.

    python3 scripts/whats-new/pages.py [port]

Each is a page of its own, with an invented name, a few words and an icon,
at an address any browser finds on this computer alone:
http://tides.localhost:8950/ and so on. The list is SITES below. Nothing
of anyone's is in them, and no picture shows a site that exists.
"""

import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# host: name, hue, letter, heading, words
SITES = {
    "tides": ("Tide tables", 205, "T", "High water this week",
              "Mornings are calm until Thursday, with the highest tide just after dawn."),
    "harbour": ("Harbour map", 160, "H", "Berths and moorings",
                "The north quay is open again. Visitors tie up along the east wall."),
    "boats": ("Boat notes", 265, "B", "Painting the hull",
              "Two thin coats dry better than a thick one. Sand lightly between them."),
    "sky": ("Night sky atlas", 250, "N", "What is up tonight",
            "Look south an hour after sunset: the bright pair low over the trees are planets."),
    "birds": ("Field guide", 130, "F", "Birds of the estuary",
              "Waders feed as the water falls. Bring a scope, and stay on the path."),
    "bread": ("Bread log", 30, "B", "A slower loaf",
              "Less yeast and a night in the cold make a crust that sings as it cools."),
    "seeds": ("Seed calendar", 95, "S", "Sow in January",
              "Broad beans under cover, onions on a windowsill, and patience for the rest."),
    "market": ("Market days", 350, "M", "Where to find us",
               "Fridays on the square, Sundays by the old mill, from eight until it is gone."),
    "ferry": ("Ferry times", 190, "F", "The crossing today",
              "Every forty minutes from the slip. The last boat back leaves at nine."),
    "radio": ("Slow radio", 320, "R", "An hour by the sea",
              "Recorded at the end of the pier, with the wind left in."),
}

PAGE = """<!doctype html><html lang="en"><meta charset="utf-8"><title>{name}</title>
<link rel="icon" href="/icon.svg"><style>
:root {{ color-scheme: light dark; --tint: hsl({hue} 60% 45%);
  --paper: light-dark(hsl({hue} 30% 98%), hsl({hue} 14% 13%));
  --block: light-dark(hsl({hue} 40% 92%), hsl({hue} 16% 19%));
  --ink: light-dark(hsl({hue} 25% 16%), hsl({hue} 20% 92%));
  --soft: light-dark(hsl({hue} 10% 40%), hsl({hue} 10% 66%)); }}
body {{ margin: 0; background: var(--paper); color: var(--ink);
  font: 17px/1.6 ui-sans-serif, system-ui, sans-serif; }}
header {{ display: flex; gap: 28px; align-items: center; padding: 22px 48px;
  font-size: 15px; color: var(--soft); }}
header b {{ color: var(--ink); margin-right: auto; }}
main {{ padding: 28px 48px; max-width: 860px; }}
h1 {{ font: 600 46px/1.15 ui-serif, Georgia, serif; margin: 0 0 14px; }}
p {{ margin: 0 0 28px; color: var(--soft); max-width: 34em; }}
.wide {{ height: 250px; border-radius: 14px;
  background: linear-gradient(160deg, hsl({hue} 65% 70%), hsl({next} 55% 45%)); }}
.row {{ display: grid; grid-template-columns: repeat(3, 1fr); gap: 18px; margin-top: 18px; }}
.row div {{ height: 120px; border-radius: 12px; background: var(--block); }}
</style><header><b>{name}</b><span>Today</span><span>Archive</span><span>About</span></header>
<main><h1>{heading}</h1><p>{words}</p><div class="wide"></div>
<div class="row"><div></div><div></div><div></div></div></main></html>"""

ICON = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
<rect width="32" height="32" rx="8" fill="hsl({hue} 60% 45%)"/><text x="16" y="23"
 font-family="system-ui, sans-serif" font-size="20" font-weight="700" text-anchor="middle"
 fill="#fff">{letter}</text></svg>"""


class Sites(BaseHTTPRequestHandler):
    def do_GET(self):
        site = SITES.get((self.headers.get("Host") or "").split(".")[0])
        if site is None:
            self.send_error(404)
            return
        name, hue, letter, heading, words = site
        icon = self.path == "/icon.svg"
        body = (ICON if icon else PAGE).format(
            name=name, hue=hue, next=(hue + 50) % 360, letter=letter, heading=heading, words=words
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "image/svg+xml" if icon else "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8950
    print(f"the example sites are at http://<name>.localhost:{port}/: {', '.join(SITES)}")
    ThreadingHTTPServer(("127.0.0.1", port), Sites).serve_forever()
