# Mods

A mod changes the browser: it adds sites to search, names tracking parameters
to take out of links, gives keys to commands, restyles sites and runs scripts
in them, gives the browser other colours, adds a view to the sidebar or to
the new tab page. The
browser's own features of that kind are mods too, shipped inside the program
and written exactly as yours are.

This page is for someone who writes a mod. What a mod can do grows with the
browser; everything listed here works today.

## Where mods live

Each mod is a folder in the `mods` folder of your profile, with a `mod.json`
in it. The folder's name is the mod's id.

```
mods/
  more-search/
    mod.json
```

**Settings → Mods → Open folder** shows the folder, and makes it the first
time. The profile is in:

| System  | Folder                                      |
| ------- | ------------------------------------------- |
| Windows | `%LOCALAPPDATA%\Navi\profile\mods`           |
| macOS   | `~/Library/Application Support/Navi/profile/mods` |

A folder without a `mod.json` is not a mod and is left alone.

## Editing a mod

There is nothing to install or to reload. The folder is read when the
browser starts, when its window comes back to the front, and when the Mods
section of the settings is shown: edit the file in your editor, come back to
the browser, and the change is in force.

When a `mod.json` cannot be followed, nothing breaks:

- the mod goes on as it was the last time its file read well;
- **Settings → Mods** says what is wrong under the mod's name;
- the same words are written to `mod.error` beside the `mod.json`, and that
  file goes away once the manifest is mended.

A manifest is followed whole or not at all. One search engine that cannot be
used refuses the whole file, with a message that names it: half a mod is not
what you wrote.

## The manifest

```json
{
  "name": "More search",
  "description": "Two more places to search, and a key for the history.",
  "version": "0.1.0",
  "author": "You",

  "search": [
    { "name": "Stack Overflow", "bang": "so", "url": "https://stackoverflow.com/search?q=%s" },
    {
      "name": "Wikipedia (fr)",
      "bang": "wfr",
      "url": "https://fr.wikipedia.org/wiki/Special:Search?search=%s",
      "suggestions": "https://fr.wikipedia.org/w/api.php?action=opensearch&format=json&search=%s"
    }
  ],

  "tracking": ["ref_src", "pk_*"],

  "keys": {
    "primary-shift-y": "show-history",
    "f5": null
  }
}
```

Only `name` is required. A word the manifest does not have, such as a
misspelled `serach`, refuses the file: it is more likely a mistake than
meant.

### `search`: sites to search

Each entry adds a site to the command bar and to **Settings → General →
Search engine**.

| Field         | What it is                                                                 |
| ------------- | -------------------------------------------------------------------------- |
| `name`        | Shown in the settings and in the command bar. 1 to 40 characters.           |
| `bang`        | Typed as `!bang` anywhere in the text to search this site. Letters, digits, `-`, `_`, `.`; up to 20. |
| `url`         | The search address, `https://` or `http://`, with `%s` once where the query goes. |
| `suggestions` | Optional. Where the site is asked what it suggests, `https://`, with `%s` once. |

The answer at `suggestions` has to be written as OpenSearch suggestions are:
`["query", ["one", "two"]]`.

`suggestions` must be at the site that `url` searches. What is typed in the
command bar goes to the site searched and to no other, and a mod cannot
change that. Suggestions are also only ever asked when the user turned
**Search suggestions** on.

A bang that two mods give is the later mod's: the shipped mods come first,
then yours in the order of their ids. So a mod of yours can give `!g`
another meaning.

### `tracking`: parameters taken out of links

Each entry names a parameter that a link carries to say who followed it. It
is taken out when the link leads from one site to another.

- `"fbclid"` takes out the parameter of exactly that name. Letter case counts.
- `"utm_*"` takes out every parameter whose name starts with `utm_`. At least
  three characters come before the `*`.

Keep the list short and sure. A parameter taken out by mistake breaks a
page, and the user cannot tell why.

### `keys`: keys for commands

Each entry is a chord and the command it runs, or `null` to have the chord
run nothing.

A chord is written as `ctrl-shift-t`: what is held first, the key last. What
can be held: `ctrl`, `shift`, `alt`, `cmd`, and `primary`, which is Command
on a Mac and Control elsewhere. A chord with `cmd` is a Mac's alone and is
left out on other systems, so one manifest can serve every keyboard.

The key a mod gives a command is the one shown next to it, in the command
bar and in tooltips. The keys the browser came with still run their command
unless the mod gives them `null`.

What the user changes in **Settings → Shortcuts** comes after every mod's
keys: the user has the last word. It is kept in `settings.json` under
`keys`, written as here.

The commands:

`new-tab`, `new-private-tab`, `new-private-window`, `close-tab`,
`reopen-closed-tab`, `next-tab`, `previous-tab`, `move-tab-earlier`,
`move-tab-later`, `duplicate-tab`, `toggle-pinned`, `put-tab-to-sleep`,
`split-view`, `unsplit-view`,
`edit-address`, `copy-address`, `print`, `find-in-page`, `find-next`,
`find-previous`, `toggle-sidebar`, `toggle-full-screen`, `back`, `forward`,
`reload`, `reload-fresh`, `stop`, `zoom-in`, `zoom-out`, `reset-zoom`,
`open-dev-tools`, `view-source`, `toggle-blocking`, `show-blocking`,
`go-to-prompt`, `keep-peek`, `close-peek`, `show-history`, `show-downloads`,
`fill-password`, `show-passwords`, `open-settings`, `show-commands`, `next-space`, `previous-space`, `new-space`,
`rename-space`, `delete-space`.

### `styles`: how sites look

```json
"styles": {
  "github.com": "github.css",
  "news.ycombinator.com": "hn.css"
}
```

Each site is named by its host, and stands for itself and for every host
under it: `github.com` is also `gist.github.com`. Its pages take the
stylesheet named, a `.css` file in the mod's folder, in addition to their
own, and so do the frames of that site inside other pages. A rule of the
page that says `!important` wins over one of yours that does not: write
`!important` where yours must hold.

A page takes the styles as it loads: a stylesheet you change is followed by
the pages loaded after you come back to the browser, and a page already
open has it once it is reloaded. A stylesheet longer than 1 MiB is not
read, and the mod then says it is missing.

### `scripts`: what sites do

```json
"scripts": {
  "youtube.com": "quiet.js"
}
```

Sites are named as for `styles`. Their pages run the script named, a `.js`
file in the mod's folder, once the page is read: at `DOMContentLoaded`, or
at once if that has passed. A script runs in the page's own world, beside
the page's scripts, and can do what they can: read and change the page,
call its functions, ask its site for more. It does not run in a frame of
that site inside another site's page.

The script is a function body of its own: what it declares stays in it, and
it may `await`. It runs once for each page loaded. A site that changes its
page without loading another, as many applications of the web do, does not
run it again: watch the page for what you look for, with a
`MutationObserver`.

The page's developer tools (**Ctrl+Shift+I**, **Cmd+Option+I** on a Mac) show
the script as `navi-mod://<your mod's folder>/<file>`, with its own lines:
its errors, and what it logs, are found there. As for styles, a script you
change runs in the pages loaded after you come back to the browser, and one
longer than 1 MiB is not read.

### `themes`: the browser's colours

```json
"themes": {
  "Nord": {
    "dark": {
      "canvas": "#2e3440",
      "page": "#3b4252",
      "ink": "#eceff4",
      "line": "#4c566a",
      "accent": "#88c0d0",
      "on-accent": "#2e3440"
    }
  }
}
```

A theme colours the browser's own interface: the window, the sidebar, the
menus, the settings. Sites keep theirs, but a page that has drawn nothing
yet shows the theme's `page` colour. A theme is chosen in **Settings →
Appearance → Colors**, which is there once a mod gives one.

The colours are named as the design system Navi is drawn with names them,
in [`crates/fndn/spec/tokens.json`](../crates/fndn/spec/tokens.json), where
each has a description of where it is used: `canvas`, `page`, `surface`,
`ink`, `ink-2`, `line`, `accent` and the others. Write each as
`oklch(L C H)`, `oklch(L C H / A)`, or in hexadecimal: `#rgb`, `#rrggbb`,
`#rrggbbaa`. A colour you leave out is Navi's own.

A theme gives `light`, `dark`, or both. A mode it leaves out looks as it
does without the theme, so a theme for dark mode alone is nothing to see
while the browser is light. Two mods that give a theme of the same name: the
later one's is used.

### `sidebar`: a view in the sidebar

```json
"sidebar": {
  "script": "tabs.js",
  "props": { "warnAt": 20 }
}
```

A mod adds a block to the sidebar, under the tabs, drawn by a script of its
folder. The script describes what the block shows with the parts below, and
the browser draws them as it draws its own interface: the colours, the
sizes and the motion are Navi's, in light and in dark, and in a theme.

`script` names a `.js` file of the mod's folder. `props` is optional: a JSON
object the view is given as it starts, at most 16 KiB long. A copy of a
mod changes them without touching the script.

The views show where the layout has a sidebar. The layouts that put the
tabs in a strip at the top have none, and show no view; nor does a folded
sidebar, a rail with no room for them. A view in the new tab page shows in
every layout: see [`new-tab`](#new-tab-a-view-in-the-new-tab-page).

Here is a whole view, which counts the tabs of the space shown and those
asleep:

```js
import { View, stack, item, text } from "navi";

export default class Tabs extends View {
  init(props) {
    this.warnAt = props.warnAt ?? 20;
  }

  render(cx) {
    const shown = cx.spaces().find((space) => space.shown);
    const tabs = cx.tabs().filter((tab) => tab.space === shown.id);
    const asleep = tabs.filter((tab) => tab.asleep).length;
    return stack(
      item({
        icon: "browsers",
        label: "Open tabs",
        detail: tabs.length,
        active: tabs.length >= this.warnAt,
        onClick: () => cx.run("show-commands"),
      }),
      asleep > 0 && text(`${asleep} asleep`, { tone: "muted", size: "xs" }),
    );
  }
}
```

The script is a module. It imports from `"navi"` and from nothing else, and
its default export is a class that extends `View`:

- `init(props, cx)` runs once, as the view starts. It is optional.
- `render(cx)` returns what the view shows: one part, or `null` for
  nothing. It runs when the view starts, when `cx.notify()` asked for it,
  when the tabs or the spaces it read the last time change, after a timer,
  and after a click on one of its parts.

A view does nothing between those calls: there is no `setTimeout`, the
timers are those of `cx.timer`, and the only promises that settle later are
those of `cx.fetch`.

#### The parts

Each part is one of the components of fndn, the design system Navi is drawn
with. A layout takes its props first, or none, then its parts: other parts,
strings (each a `text`), and `null`, `undefined` or `false`, which are left
out. Arrays are laid flat, so `tabs.map(...)` can be given.

`stack({ gap }, ...parts)`: parts one under the other. `gap` is a step of
space from 0 to 4, 1 by default. Items one after the other are drawn as the
rows of one list, as the tabs are, with the highlight that follows the
pointer from one to the next.

```js
stack({ gap: 2 }, text("Today"), item({ label: "Inbox" }))
```

`row({ gap, justify }, ...parts)`: parts side by side, in the middle of the
row's height. `gap` is 2 by default; `justify` is `"start"`, `"between"`
or `"end"`.

```js
row({ justify: "between" }, text("Downloads"), count(3))
```

`text(words, { tone, size, weight })`: words. `tone` is `"default"`,
`"muted"` or `"faint"`; `size` is `"sm"`, the size of the rows, or `"xs"`;
`weight` is `"regular"` or `"medium"`.

```js
text("Nothing due", { tone: "muted", size: "xs" })
```

`item({ icon, label, detail, active, onClick })`: a row of the sidebar, as
a tab's. `label` is required. `detail` follows it: a whole number, drawn as
a count, or a few words. An `active` item is filled, as the active tab is.

```js
item({ icon: "clock", label: "Focus", detail: "24:13", onClick: () => this.pause(cx) })
```

`button({ label, icon, variant, size, onClick })`: a button, with a label,
an icon, or both. `variant` is `"outline"` (the default), `"ghost"` or
`"secondary"`; `size` is `"sm"`, as high as a row, or `"xs"`.

```js
button({ label: "Reset", variant: "ghost", size: "xs", onClick: () => this.reset(cx) })
```

`setting({ label, on, onChange })`: a switch, with its label before it.
`onChange` is given what the switch is to become. (`switch` is a word of
JavaScript's own, which no function can be named.)

```js
setting({ label: "Sounds", on: this.sounds, onChange: (on) => this.setSounds(cx, on) })
```

`icon(name)`, `kbd(keys)`, `count(number)`, `divider()`: an icon, keys to
press, a whole number as a badge, and a hairline.

```js
row(icon("command"), kbd("Ctrl+T"), count(12))
```

`progress({ value })`: a bar, from 0 to 1, or one that sweeps when `value`
is left out and the end is not known.

```js
progress({ value: done / total })
```

`empty({ title, hint, icon })`: what shows where there is nothing to show.

```js
empty({ title: "No downloads", hint: "Files you keep show here", icon: "download-simple" })
```

`input({ value, placeholder, icon, key, onInput, onSubmit })`: a field of one
line. The browser keeps what is typed in it and has the keys while it has
the focus; `onInput` is given the text at each change, `onSubmit` the text
when Enter is pressed. `value` sets the text when it changes from one render
to the next: keep what `onInput` was given and give it back, or give `""`
to empty the field. Give each field of a view a `key` of its own when their
number changes from one render to the next; a field keeps its text under it.

```js
input({ placeholder: "Add a task", icon: "plus", value: this.typed, onInput: (typed) => (this.typed = typed), onSubmit: (typed) => this.add(cx, typed) })
```

`select({ options, value, placeholder, onChange })`: one of `options`, up to
100 strings, chosen from a list that opens under it. `value` is the option
chosen, `placeholder` what shows while none is. `onChange` is given the
option the user chose. In a `row`, fields and selects share its width
evenly.

```js
select({ options: ["All", "To do", "Done"], value: this.shown, onChange: (shown) => this.show(cx, shown) })
```

`menu({ label, icon, variant, size, items })`: a button, as `button`, that
opens a menu of actions under it. Each item is `{ label, icon, disabled,
danger, onSelect }`, or `divider()` between two. A `danger` item is red; one
without `onSelect`, or `disabled`, cannot be chosen.

```js
menu({ icon: "dots-three", variant: "ghost", size: "xs", items: [
  { label: "Clear done", icon: "minus-circle", onSelect: () => this.clear(cx) },
  divider(),
  { label: "Clear all", icon: "trash", danger: true, onSelect: () => this.clearAll(cx) },
] })
```

`tooltip(words, part)`: `words` shown while the pointer is on `part`, any
part. A tooltip on an item is the item's own: it stays a row of its list.

```js
tooltip("3 of 5 done", ring({ value: 0.6 }))
```

`tag(label, { tone, variant, icon })`: a small label, for a category or a
state. `tone` is `"neutral"` (the default), `"accent"`, `"blue"`, `"green"`,
`"orange"`, `"red"`, `"purple"`, `"cyan"`, `"yellow"` or `"pink"`; `variant` is
`"tint"` (the default) or `"outline"`.

```js
tag("2 to do", { tone: "blue" })
```

`ring({ value, tone, label })`: a small ring that fills from 0 to 1, with at
most 4 characters in it. `tone` is `"orange"` (the default), `"green"`,
`"red"` or `"accent"`.

```js
ring({ value: 0.75, tone: "green", label: "3/4" })
```

`list({ count, rows, row, key })`: a list of `count` rows, up to 100 000,
`rows` high (8 by default, 20 at most), that scrolls. `row(index)` gives the
part of the row at `index`, as high as an item. Only the rows in view are
made, and a few on each side: as the list scrolls, the view is drawn again
for the rows it comes to. Items in a list are the rows of one list, as in a
`stack`.

```js
list({ count: this.lines.length, rows: 10, row: (at) => item({ label: this.lines[at] }) })
```

Icons are named as fndn names them, in
[`crates/fndn/spec/icon-paths.json`](../crates/fndn/spec/icon-paths.json):
`"clock"`, `"check-circle"`, `"arrow-counter-clockwise"`. A view shows at most
400 parts, 12 deep, and a text holds at most 500 characters; a field holds
at most 4096.

#### `cx`

`cx` is what the browser lends the view. It reaches nothing else: no
files, no other program, no `eval`, and of the network only the hosts its
mod declares in [`network`](#network-hosts-a-view-reaches).

`cx.tabs()`: the tabs of the window, those of every space, in their order.
Each is `{ id, title, address, pinned, active, asleep, space }`; `active`
is the tab the window shows, `space` the id of its space. A view that read
them is drawn again when they change.

```js
const pinned = cx.tabs().filter((tab) => tab.pinned).length;
```

`cx.spaces()`: the spaces of the window, `{ id, name, shown }`, in their
order.

```js
const shown = cx.spaces().find((space) => space.shown).name;
```

`cx.notify()`: draws the view again once what runs now has returned.

```js
this.count += 1;
cx.notify();
```

`cx.timer.every(milliseconds, run)`: runs `run` every so often, 250
milliseconds at the shortest, and gives the timer's id; `cx.timer.stop(id)`
stops it. A view keeps at most 16 timers. Draw the view from the timer with
`cx.notify()`.

```js
this.ticking = cx.timer.every(1000, () => cx.notify());
cx.timer.stop(this.ticking);
```

`cx.store.get(key)` and `cx.store.set(key, value)`: what the view keeps,
any value JSON can write, 64 KiB at most in all. Setting `undefined` takes
the key away. The views of one mod share its store in every window, and a
view is drawn again when another window's changes it. It is kept in the
profile, in `mod-data/<the mod's id>.json`. A view in a private window
reads the store, and what it writes stays in that window.

```js
cx.store.set("seen", (cx.store.get("seen") ?? 0) + 1);
```

`cx.run(command)`: runs a command, named as in `keys`.

```js
cx.run("new-tab");
```

`cx.open(address)`: opens an `http` or `https` address in a new tab.

```js
cx.open("https://example.com/agenda");
```

`cx.log(...values)`: writes to the browser's log, under the mod's id.

```js
cx.log("started with", props);
```

`cx.toast(words, { action })`: a notice over the page, for a few seconds.
`action` is `{ label, run }`: a button in the notice that runs `run` in the
view, as an undo. A view tells at most one notice every 2 seconds: it gives
`true` when the notice shows, `false` when it came too soon after the last.

```js
cx.toast("1 task cleared", { action: { label: "Undo", run: () => this.restore(cx) } });
```

`cx.fetch(address, { method, headers, body })`: sends a request to one of the
hosts the mod declares in [`network`](#network-hosts-a-view-reaches), and
gives a promise of what answered: `{ status, ok, headers, text(), json() }`,
whatever the status. `method` is `"GET"` (the default), `"HEAD"`, `"POST"`,
`"PUT"`, `"PATCH"` or `"DELETE"`; `headers` an object of strings; `body` a
string of at most 256 KiB, for the methods that send one. The headers are
lower case, and `text()` and `json()` give promises, as the web's do.

```js
async refresh(cx) {
  const answer = await cx.fetch("https://api.example.com/today?city=Lyon");
  this.today = answer.ok ? await answer.json() : null;
  cx.notify();
}
```

The request is the browser's own, sent outside every page: it carries none
of your cookies or saved sign-ins and keeps none it is sent, is not in the
cache the pages use, and follows no redirect (a redirect is the answer).
Only `https` addresses are sent. The promise fails when the host is not
declared, the address is not `https`, nothing answers in 20 seconds, or the
answer is longer than 1 MiB. A view has at most 8 requests under way; the
browser chooses the headers that are its own, such as `Cookie`, `Origin`,
`Referer` and `Host`.

A request is answered on a later turn: the view runs nothing while it
waits, and its 50 milliseconds are counted afresh when the answer comes.

#### When a view goes wrong

A view runs for at most 50 milliseconds at a time (250 as it starts), in
16 MiB of memory. A view that throws, runs longer or takes more stops: its
block says so where it was, with the mod's name, and a click on it shows
**Settings → Mods**, where its mod says why, with the line of the script:

```
Its sidebar view stopped: line 12: TypeError: item: there is no prop "lable": item takes icon, label, detail, active, onClick
```

A promise that fails with nothing to catch it stops the view as a throw
does, with the line where it failed:

```
Its new tab view stopped: line 4: TypeError: cx.fetch: tracker.example.net is not one of the hosts the mod declares in "network"
```

The same words are in `mod.error` beside the manifest. A part with a prop
it does not have, or a value of the wrong kind, throws where it is made, so
the line is one of the call that made it. Save the script, come back to the
browser, and the view starts again: a view starts again whenever its script
or its props change, and its store is kept.

Each window runs a view on its own, so a view with a timer runs it once in
each window.

### `new-tab`: a view in the new tab page

```json
"new-tab": {
  "script": "today.js",
  "props": { "city": "Lyon" }
}
```

A mod adds a block to the new tab page, under the sites, as wide as the
field above it. It is written as a sidebar view is, with the same parts,
the same `cx` and the same limits: everything said of the sidebar's views
above holds for it. It shows in every layout, the tab strip's included, and
in private tabs, whose page says they are private.

A mod can have a view in each place: each has a script of its own, and
each window runs both, apart. They share the mod's store, so a timer started
in one is seen in the other. When one stops, its mod says which:

```
Its new tab view stopped: line 4: ReferenceError: tab is not defined
```

### `network`: hosts a view reaches

```json
"network": ["api.example.com", "*.example.org"]
```

The hosts the mod's views send requests to with `cx.fetch`, and the only
ones. A host is named whole, `"api.example.com"`, which is that host alone,
or with `*.` before it, `"*.example.org"`, which is every host under it and
not `example.org` itself: name both when both are meant. Write a host alone,
in lower case or not, without `https://`, a path or a port; a host by
number, `localhost`, a public suffix such as `*.com` or `github.io`, and
more than 32 hosts refuse the manifest.

The settings say under the mod which hosts it connects to. A mod without
`network` reaches none.

### The parts and `cx`, as TypeScript

For an editor that reads declarations, the module `"navi"` reads as below.
Only what views gained lately is here; the parts above it read the same way.

```ts
declare module "navi" {
  type Part = object;
  type Icon = string;
  export function input(props: { value?: string; placeholder?: string; icon?: Icon; key?: string; onInput?: (text: string) => void; onSubmit?: (text: string) => void }): Part;
  export function select(props: { options: string[]; value?: string; placeholder?: string; onChange?: (option: string) => void }): Part;
  export function menu(props: { label?: string; icon?: Icon; variant?: "outline" | "ghost" | "secondary"; size?: "xs" | "sm"; items: (MenuAction | Part | null | false | undefined)[] }): Part;
  interface MenuAction { label: string; icon?: Icon; disabled?: boolean; danger?: boolean; onSelect?: () => void }
  export function tooltip(words: string, part: Part): Part;
  export function tag(label: string, props?: { tone?: "neutral" | "accent" | "blue" | "green" | "orange" | "red" | "purple" | "cyan" | "yellow" | "pink"; variant?: "tint" | "outline"; icon?: Icon }): Part;
  export function ring(props: { value: number; tone?: "orange" | "green" | "red" | "accent"; label?: string }): Part;
  export function list(props: { count: number; rows?: number; key?: string; row: (index: number) => Part | string }): Part;
  interface Cx {
    toast(words: string, options?: { action?: { label: string; run: () => void } }): boolean;
    fetch(address: string, options?: { method?: "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE"; headers?: Record<string, string>; body?: string }): Promise<Answer>;
  }
  interface Answer { status: number; ok: boolean; headers: Readonly<Record<string, string>>; text(): Promise<string>; json(): Promise<unknown> }
}
```

## The shipped mods

The mods the browser comes with are in [`mods/`](../mods) of its source, and
listed in **Settings → Mods** under "Shipped with Navi":

- `search-engines`: the sites the command bar searches.
- `clean-links`: the tracking parameters taken out of links.
- `focus-timer`: a timer in the sidebar, to work for a while and then take
  a break. It is off until you turn it on, and its script is an example of
  a view to start from.
- `tasks`: a short list of things to do in the new tab page, off until
  you turn it on. Its script draws a field, a select, a menu, a tooltip,
  tags, a ring, a long list and a notice with an undo.

They are part of the program and cannot be edited in place. **Copy to
change** puts a copy of one in your mods folder, under the same id. A mod of
yours with the id of a shipped one stands in its place, so the copy is the
one in force from then on, and yours to change. Delete the folder and the
shipped one is back.

A copy does not follow later versions of the shipped mod. To add to a
shipped mod rather than replace it, write a mod of your own beside it.

## Mods and updates

An update replaces the program, and the shipped mods with it: they are
whole again with each version, whatever the version before had. Your mods
folder is in your profile, which no update writes to: a mod of yours, a
copy of a shipped one included, stays as you left it. Herdr keeps its own
mods and yours apart the same way.

## Turning a mod off

Every mod has a switch in **Settings → Mods**, the shipped ones included. A
mod that is off adds nothing and stays listed. A mod is on until you turn it
off, except a shipped one that shows itself, as `focus-timer` does: it waits
for you to turn it on. With every search engine
turned off, a search still goes to DuckDuckGo: the browser is never left
without a place to search.

## What a mod is trusted with

A mod is a file you put there, and the browser follows it. What these
manifests can do is bounded all the same: a search engine receives the
searches you send it and no others, suggestions are asked at the searched
site only and only when you turned them on, and a tracking entry can only
take parameters out of links. The settings say under each mod what it adds.

Mods have no access to the saved passwords: nothing a mod is given reaches
them, and a key a mod gives to `fill-password` only opens the same list the
user chooses from. A site script still sees what is typed or filled in the
pages it runs in, as those pages do.

Styles and scripts are another matter. A script runs in the pages of the
sites it names with everything those pages have: what you are signed in as,
what you type in them. Run only scripts you have read, or that come from
someone you trust as you would trust the sites themselves.

A view is bounded again: its script runs in the browser, not in a page, and
reaches only what `cx` lends it: the titles and addresses of the window's
tabs, its own store, commands, notices, new tabs for addresses of the web,
and requests to the hosts its manifest declares. Those requests carry none
of your cookies or sign-ins and go through no page. A view cannot read a
file or see a page. What it is shown, the titles and addresses of your
tabs among it, it can send to the hosts it declares: read which they are
under the mod in the settings.