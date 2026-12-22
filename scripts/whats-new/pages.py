#!/usr/bin/env python3
"""Serves the example sites the pictures of the "What's new" page show.

    python3 scripts/whats-new/pages.py [port]

Each is a page of its own, with an invented name, a few words and an icon,
at an address any browser finds on this computer alone:
http://tides.localhost:8950/ and so on. The list is SITES below. A number
for a path, as http://boats.localhost:8950/3, is what the page says is
unread, in its title. Nothing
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
    "kites": ("Kite club", 10, "K", "Wind for the weekend",
              "Steady from the west on Saturday. Bring the big one, and a second line."),
    "wool": ("Wool and dye", 285, "W", "Colour from the garden",
             "Onion skins for gold, walnut for brown, and an afternoon by the stove."),
    "clouds": ("Cloud diary", 215, "C", "High and thin",
               "Streaks from the west in the morning, and rain by the evening after."),
    "walks": ("Coast walks", 150, "C", "Along the cliffs",
              "Seven miles, two stiles and a tea room. Go at low water to cross the bay."),
    "radio": ("Slow radio", 320, "R", "An hour by the sea",
              "Recorded at the end of the pier, with the wind left in."),
}

PAGE = """<!doctype html><html lang="en"><meta charset="utf-8"><title>{titled}</title>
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

# A page to sign in to a site, and the one after it that asks for a code.
# Their fields are where the rehearsals say. `/filled` has what a browser
# would have written there.
FORM = """<main style="padding:22px 60px"><h1 style="font-size:34px">{heading}</h1>
<p style="margin-bottom:0">{words}</p><style>
label {{ position:absolute; left:60px; font-size:14px; color:var(--soft); }}
input, button {{ position:absolute; left:60px; width:340px; height:40px; box-sizing:border-box;
  border:1px solid color-mix(in srgb, var(--soft) 45%, transparent); border-radius:9px;
  padding:0 12px; font:15px ui-sans-serif, system-ui, sans-serif; background:light-dark(#fff, #0003);
  color:var(--ink); }}
button {{ background:var(--tint); color:#fff; border:0; font-weight:600; }}
</style><form action="{next}">{fields}</form>
<script>
// Waits for a passkey while the fields are used, as sites that take one do.
if ({passkey}) navigator.credentials.get({{ mediation: "conditional", publicKey: {{
  challenge: new Uint8Array(32), rpId: location.hostname }} }}).catch(() => {{}});
</script></main></html>"""
FORMS = {
    "sign-in": ("Welcome back", "Sign in to see your saved harbours.",
                """<label style="top:186px">Email</label>
<input name="email" type="email" autocomplete="username webauthn" style="top:212px" value="{name}"><label style="top:266px">Password</label>
<input name="password" type="password" autocomplete="current-password" style="top:292px" value="{password}">
<button style="top:350px">Continue</button>"""),
    "code": ("One more step", "Enter the code from your authenticator app.",
             """<label style="top:186px">Six-digit code</label>
<input name="code" autocomplete="one-time-code" inputmode="numeric" style="top:212px; letter-spacing:.2em" value="{code}">
<button style="top:276px">Sign in</button>"""),
}

# What a page under `/ads` asks for, for the blocker to refuse. These are real
# addresses, and one the lists do not name is asked for in earnest.
ADS = "".join(f'<script async src="https://{address}"></script>' for address in (
    "www.google-analytics.com/analytics.js", "www.googletagmanager.com/gtm.js?id=GTM-0",
    "securepubads.g.doubleclick.net/tag/js/gpt.js", "static.criteo.net/js/ld/ld.js",
    "cdn.taboola.com/libtrc/loader.js", "widgets.outbrain.com/outbrain.js",
    "static.hotjar.com/c/hotjar-0.js", "sb.scorecardresearch.com/beacon.js",
    "connect.facebook.net/en_US/fbevents.js"))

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
        unread = self.path.strip("/")
        titled = f"({unread}) {name}" if unread.isdigit() else name
        body = (ICON if icon else PAGE).format(
            titled=titled, name=name, hue=hue, next=(hue + 50) % 360, letter=letter, heading=heading, words=words
        ).encode()
        if unread == "ads":
            body = body.replace(b"</main>", ADS.encode() + b"</main>")
        form, _, state = self.path.partition("?")[0].strip("/").partition("/")
        if form in FORMS:
            heading, words, fields = FORMS[form]
            filled = state == "filled"
            fields = fields.format(name="tester@example.com" if filled else "",
                                   password="0" * 20 if filled else "", code="418205" if filled else "")
            top = body.decode().partition("<main>")[0]
            body = (top + FORM.format(heading=heading, words=words, fields=fields, next="/code",
                                       passkey="true" if form == "sign-in" and not filled else "false")).encode()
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
