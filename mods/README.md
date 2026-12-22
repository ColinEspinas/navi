# Shipped mods

The mods the browser comes with. Each folder is a mod as a user would write
one, and is compiled into the program: see [docs/mods.md](../docs/mods.md)
for what a manifest holds.

## search-engines

The sites the command bar searches. Four of them are asked for suggestions,
each at an address of its own:

- DuckDuckGo, at the address its own search box asks.
- Google, asked as Firefox asks it: the answer is the list alone, in UTF-8.
- Bing, at its OpenSearch address.
- Wikipedia, which answers with the titles of its pages: a search for one
  goes to the page.

YouTube suggests from an address of Google's and not from its own, so it has
no suggestions here: what is typed goes to the site searched and to no other.

Two of them take an image, as Chromium's own list of engines has them
(`components/search_engines/prepopulated_engines.json`): Google, at the
address of Google Lens, and Bing, which takes it in base64. Both are sent the
image itself and not its address: Google asked Mozilla to stop using its
address for that, and Bing's leads to its home page. The others have no
search by image to offer.

## clean-links

The tracking parameters taken out of links that lead from one site to
another. The names come from two public lists:

- Most are taken from the rules AdGuard's URL Tracking filter applies on
  every site (`TrackParamFilter/sections/general_url.txt` in
  <https://github.com/AdguardTeam/AdguardFilters>, GPL-3.0), and `igshid`
  from the rule it has for Instagram.
- `utm_*` is how the global rules of ClearURLs
  (<https://github.com/ClearURLs/Rules>, LGPL-3.0) take out what Google
  Analytics reads, where AdGuard names each parameter.

Only the widely seen ones were kept. The list is short on purpose: a
parameter taken out by mistake breaks a page, and the user cannot tell why.

In the order of the manifest: HubSpot; Google (Analytics' link between two
sites, ads and shopping clicks); Meta; Yandex; other ad networks (Microsoft,
TikTok, X, Impact, Rockerbox, Adobe); mailings (Mailchimp, Marketo,
MailerLite, Omeda, Vero, Wicked Reports).

## layouts

The four layouts of the window, as data: a sidebar on the left (the
default, and the one the browser falls back to), a sidebar on the right, a
tab strip, and one compact row. The two with a sidebar have the option that
gives the address a bar of its own at the top, which the settings had
before the layouts were mods.

## examples

Not shipped: mods to start from, copied into a profile's `mods` folder.

- `reading-desk`: a layout with a choice and a switch among its options,
  one of its views placed in the sidebar by the layout, a button in the
  toolbar that opens a popover, and a page of its own.
