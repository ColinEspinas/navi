# Mods

A mod changes the browser: it adds sites to search, names tracking parameters
to take out of links, gives keys to commands, restyles sites and runs scripts
in them, gives the browser other colours, adds a view to the sidebar or to
the new tab page, adds commands and rows to the command bar. The
browser's own features of that kind are mods too, shipped inside the program
and written exactly as yours are.

This page is for someone who writes a mod. What a mod can do grows with the
browser; everything listed here works today.

## Where mods live

Each mod is a folder in the `mods` folder of your profile, with a `mod.json`
in it. The folder's name is the mod's id.

```
mods/
  AGENTS.md
  navi.d.ts
  more-search/
    mod.json
```

**Settings → Mods → Open folder** shows the folder. The profile is in:

| System  | Folder                                      |
| ------- | ------------------------------------------- |
| Windows | `%LOCALAPPDATA%\Navi\profile\mods`           |
| macOS   | `~/Library/Application Support/Navi/profile/mods` |

A folder without a `mod.json` is not a mod and is left alone.

Navi writes two files beside the mods each time it starts, for the version
that runs:

- `AGENTS.md`: this guide, with a short part before it on how to work in
  the folder. An agent asked to write a mod there finds it first.
- `navi.d.ts`: the TypeScript declarations of the module a view imports,
  with every command and icon named. Start a view's script with
  `// @ts-check` and `/// <reference path="../navi.d.ts" />`, and put
  `/** @param {import("navi").Cx} cx */` above `render(cx)`, for an editor
  to complete and check it.

Both are written again at each start: edits to them are lost. Notes of your
own go in `AGENTS.local.md`, which Navi never touches.

## Editing a mod

There is nothing to install or to reload. The browser watches the folder:
save a file in your editor and the change is in force within a second,
without leaving the editor. The folder is also read when the browser
starts, when its window comes back to the front, and when the Mods section
of the settings is shown.

When a `mod.json` cannot be followed, nothing breaks:

- the mod goes on as it was the last time its file read well;
- **Settings → Mods** says what is wrong under the mod's name;
- the same words are written to `mod.error` beside the `mod.json`, and that
  file goes away once the manifest is mended.

A manifest is followed whole or not at all. One search engine that cannot be
used refuses the whole file, with a message that names it: half a mod is not
what you wrote.

### From a terminal

The program checks a mod without opening a window:

```
navi check mods/more-search
```

It reads the manifest as the browser does, starts each of the mod's views
and draws it once, in a window of one tab, then prints `ok` or what is
wrong, and ends with 1 when something is. `navi status` lists the mods of
the profile, the shipped ones first, with whether each is on and what is
wrong with it: its manifest, or the view that stopped in the running
browser. On Windows, as Navi is installed, the program is `navi.exe` in
its folder.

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

### `navi`: the versions it is for

```json
"navi": ">=0.2"
```

The versions of Navi the mod works with, written as Cargo writes version
requirements: `">=0.2"`, `">=0.2, <0.4"`. It is optional, and read before
the rest of the manifest. A mod that needs a later Navi is refused, with
its mod saying so in **Settings → Mods** and in `mod.error`:

```
Needs Navi 0.3 or later. This is 0.2.0.
```

Write `>=`. A bare `"0.2"` means `^0.2`, which before 1.0 takes 0.2 and
not 0.3.

### `search`: sites to search

Each entry adds a site to the command bar and to **Settings → Search**, which
says that the mod gives it.

| Field         | What it is                                                                 |
| ------------- | -------------------------------------------------------------------------- |
| `name`        | Shown in the settings and in the command bar. 1 to 40 characters.           |
| `bang`        | Typed as `!bang` anywhere in the text to search this site. Letters, digits, `-`, `_`, `.`; up to 20. |
| `url`         | The search address, `https://` or `http://`, with `%s` once where the query goes. |
| `suggestions` | Optional. Where the site is asked what it suggests, `https://`, with `%s` once. |
| `images`      | Optional. How the site is searched with an image: see below.                |

The answer at `suggestions` has to be written as OpenSearch suggestions are:
`["query", ["one", "two"]]`.

`suggestions` must be at the site that `url` searches. What is typed in the
command bar goes to the site searched and to no other, and a mod cannot
change that. Suggestions are also only ever asked when the user turned
**Search suggestions** on.

A bang that two mods give is the later mod's: the shipped mods come first,
then yours in the order of their ids. So a mod of yours can give `!g`
another meaning. An engine the user added in the settings keeps its bang
whatever a mod gives.

#### `images`: searching with an image

A site takes an image as a file sent to it, by the address the image has on
the web, or both. One that says neither is not offered for images.

```json
"images": {
  "upload": {
    "url": "https://images.example.com/search?from=browser",
    "field": "image",
    "fields": { "size": "{width},{height}" }
  },
  "address": "https://example.com/images?url=%s",
  "words": "q"
}
```

| Field           | What it is                                                               |
| --------------- | ------------------------------------------------------------------------ |
| `upload.url`    | Where the image is posted, as a form (`multipart/form-data`).            |
| `upload.field`  | The field of the form the image goes in, with its name and its type.     |
| `upload.base64` | Optional. `true` where the field takes the image written in base64, as text, and not a file. |
| `upload.fields` | Optional. What else the form has. `{width}` and `{height}` are those of the image sent, `{original-width}` and `{original-height}` those it had before it was made smaller. |
| `address`       | The search address for an image on the web, with `%s` once where the image's address goes. |
| `words`         | Optional. The parameter that words typed beside the image go in, for a site that takes both. Without it, the command bar says that the words are left out. |

Both addresses must be `https://` and at the site that `url` searches, or at
another host of the same domain (`lens.google.com` for `www.google.com`): an
image goes to the site searched and to no other. `http://` is taken for this
computer only (`localhost`, `127.0.0.1`).

With both, an image that has a public address is searched by it and nothing
is uploaded; from a private tab the image itself is sent, and the site is
not told where it was found.

An image is made smaller before it is sent when it has more than a million
points and a side longer than 1000, and always written anew, as a JPEG, or
as a PNG when it can be seen through. What a photo says beside its picture
(where, when, by whom) is not in what is sent.

Yandex is not among the engines Navi comes with. It takes images both ways,
and is a good example:

```json
{
  "name": "Yandex",
  "bang": "ya",
  "url": "https://yandex.com/search/?text=%s",
  "images": {
    "upload": {
      "url": "https://yandex.com/images/search?rpt=imageview",
      "field": "upfile",
      "fields": {
        "original_width": "{original-width}",
        "original_height": "{original-height}",
        "prg": "1"
      }
    },
    "address": "https://yandex.com/images/search?rpt=imageview&url=%s"
  }
}
```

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
run nothing. A command is named as in the list below, `"show-history"`, or
as a mod's command, `"focus-timer.start"` (see
[`commands`](#commands-commands-of-the-mod)). One that takes arguments is
written with them:

```json
"keys": {
  "alt-m": { "command": "open", "args": { "url": "https://mail.example.com" } },
  "alt-2": { "command": "show-space", "args": { "position": 2 } },
  "alt-shift-f": { "command": "focus-timer.start", "args": { "minutes": 50 } }
}
```

The browser's commands that take arguments:

| Command      | Arguments                         | What it does                          |
| ------------ | --------------------------------- | ------------------------------------- |
| `open`       | `url`: an `https://` or `http://` address | Opens it in a new tab.        |
| `select-tab` | `position`: 1 to 99               | Goes to the tab at that place.        |
| `show-space` | `position`: 1 to 99               | Shows the space at that place.        |

An argument a command does not take, or one it needs and is not given,
refuses the manifest. A mod's command takes any object, which its views
are given as it is (4 KiB at most).

A chord is written as `ctrl-shift-t`: what is held first, the key last. What
can be held: `ctrl`, `shift`, `alt`, `cmd`, and `primary`, which is Command
on a Mac and Control elsewhere. A chord with `cmd` is a Mac's alone and is
left out on other systems, so one manifest can serve every keyboard.

The key a mod gives a command is the one shown next to it, in the command
bar and in tooltips. The keys the browser came with still run their command
unless the mod gives them `null`.

The same key written twice in one manifest, as `primary-k` and `ctrl-k`
are on a PC, refuses it. A key two mods give is the later mod's, as a bang
is.

What the user changes in **Settings → Shortcuts** comes after every mod's
keys: the user has the last word. It is kept in `settings.json` under
`keys`, written as here, contexts and arguments included. So the keys are
the browser's first, then the mods', then the user's, each over the ones
before: user > mod > browser.

In **Settings → Shortcuts**, a command whose keys a mod gave or took away
says "Set by the … mod", with the mod's name (the last mod's, when several
did). Its keys stay the mod's until the user changes them; the row's reset
gives the mod's keys back, and so does "Reset all", which only drops the
user's changes. A mod turned off or removed takes its keys with it, and
the browser's come back, unless the user changed them.

#### Contexts

Keys written flat, as above, apply anywhere. Written in sections, each
section applies in a context only:

```json
"keys": {
  "global": { "primary-shift-y": "show-history" },
  "page": { "ctrl-w": null },
  "peek": { "alt-k": "keep-peek" },
  "command-bar": { "alt-1": { "command": "show-space", "args": { "position": 1 } } }
}
```

| Context       | When it applies                                                    |
| ------------- | ------------------------------------------------------------------ |
| `global`      | Anywhere in the window.                                            |
| `page`        | A page has the keys: the tab's, a tab of a split, or a peek.       |
| `peek`        | A peek is open over the tab in view.                               |
| `command-bar` | The command bar is open.                                           |

When a key is pressed, the contexts that hold are looked at from the most
specific to the least: `command-bar`, `peek`, `page`, then `global`. The
first that names the chord says what it runs; `null` there runs nothing,
whatever the others say. The example above leaves `Ctrl+W` to the page
while a page has the keys, and closes the tab elsewhere. A key of the
`peek` section alone reaches a page first, as Escape does, and runs once
the page made nothing of it.

The sidebar never takes the keys, so it has no context of its own. With
sections, every entry at the top of `keys` is one.

The commands:

`new-tab`, `new-private-tab`, `new-window`, `new-private-window`, `close-tab`,
`reopen-closed-tab`, `next-tab`, `previous-tab`, `move-tab-earlier`,
`move-tab-later`, `move-tab-to-new-window`, `duplicate-tab`, `rename-tab`, `toggle-pinned`, `put-tab-to-sleep`,
`split-view`, `unsplit-view`,
`edit-address`, `copy-address`, `print`, `find-in-page`, `find-next`,
`find-previous`, `reader-view`, `restyle-site`, `capture-page`, `share-qr-code`, `toggle-sidebar`, `toggle-full-screen`, `back`, `forward`,
`reload`, `reload-fresh`, `stop`, `zoom-in`, `zoom-out`, `reset-zoom`,
`open-dev-tools`, `view-source`, `toggle-blocking`, `show-blocking`,
`show-site-settings`,
`go-to-prompt`, `keep-peek`, `close-peek`, `summarize-peek`, `show-history`, `show-downloads`,
`save-session`, `open-session`, `show-sessions`, `show-whats-new`,
`fill-password`, `show-passwords`, `open-settings`, `show-commands`, `next-space`, `previous-space`, `new-space`,
`rename-space`, `delete-space`, `restart-in-safe-mode`, and with arguments `open`, `select-tab`,
`show-space`.

### `commands`: commands of the mod

```json
"commands": [
  { "id": "start", "title": "Start focus timer", "words": ["pomodoro"] },
  { "id": "reset", "title": "Reset focus timer" }
]
```

Each entry gives the mod a command, named `<the mod's id>.<id>`:
`focus-timer.start`. It is listed in the command bar, after the browser's
commands, with the mod's name beside it, and found there by its title, its
`words` and the mod's name. It is listed in **Settings → Shortcuts** too,
under the mod's name, where the user gives it a key, and a manifest's
`keys` can name it.

| Field   | What it is                                                         |
| ------- | ------------------------------------------------------------------ |
| `id`    | Small letters, digits and `-`, up to 40: `start`.                  |
| `title` | What the command bar and the settings show. 1 to 60 characters.    |
| `words` | Optional. Up to 12 more words it is found by.                      |

An id given twice refuses the manifest, and so does a key or a palette
entry that names a command of the mod it does not give. A mod has at most
50 commands.

The command is run by the mod's views: see
[`cx.onCommand`](#cx). Each view of the mod in the window, in the sidebar
and in the new tab page, that listens runs it. When none does, because the
mod has no view, its view stopped or it never called `cx.onCommand`, the
command runs nowhere: its row in the command bar is disabled and says "Not
running", and a key for it says so over the page. A key or an entry that
names the command of a mod that is off, or gone, does nothing until that
mod is back: the key does what it did before.

### `palette`: entries of the command bar

```json
"palette": [
  {
    "title": "Open my mail",
    "words": ["inbox"],
    "command": "open",
    "args": { "url": "https://mail.example.com" }
  },
  { "title": "Short focus", "command": "focus-timer.start", "args": { "minutes": 10 } }
]
```

Each entry is a row of the command bar, after the mod's commands, that runs
a command with arguments: one of the browser's or a mod's. `title` and
`words` are as for `commands`; `command` and `args` as a key writes them.
A mod adds at most 50.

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

A page takes the styles as it loads, and the pages already open take a
stylesheet you change as soon as you save it: the old one goes, the new
one comes, with no reload. A stylesheet longer than 1 MiB is not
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
its errors, and what it logs, are found there. A script you change runs in the
pages loaded after you save it: a page already open keeps the script it
ran until it is reloaded. One longer than 1 MiB is not read.

A mod with [options](#options-what-the-user-can-change) gives its scripts
their values as `navi.options`, a frozen object, read as the page loads:

```js
if (navi.options.hideComments) document.querySelector("#comments")?.remove();
```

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
without `onSelect`, or `disabled`, cannot be chosen. The open menu takes
the keys: the arrows, Home and End move over the actions that can be
chosen, a letter goes to the next that starts with it, Enter or Space
chooses, and Escape closes it and gives the keys back to its button.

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
`rows` high (8 by default, 20 at most), that scrolls, with fndn's thin
scrollbar over its edge while the pointer is on it. `row(index)` gives the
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
is the tab the window shows, `space` the id of its space. The pinned tabs
and favorites are in every window: one whose page another window has is
`asleep` here. A view that read them is drawn again when they change.

```js
const pinned = cx.tabs().filter((tab) => tab.pinned).length;
```

`cx.spaces()`: the spaces, `{ id, name, shown }`, in their order. Every
window has the same spaces; `shown` is the one this window shows.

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

`cx.run(command)`: runs a command, named as in `keys`: one of the
browser's, or a mod's. A command that needs arguments cannot be run from
here.

```js
cx.run("new-tab");
cx.run("focus-timer.reset");
```

`cx.onCommand(run)`: listens for the mod's commands, those of its
`commands`. `run` is given the command's id and its arguments, an object,
empty when it was given none. Call it once, in `init`; a later call
replaces `run`. The view is drawn again after it runs.

```js
init(props, cx) {
  cx.onCommand((id, args) => {
    if (id === "start") this.start(cx, args.minutes ?? 25);
    if (id === "reset") this.reset(cx);
  });
}
```

Each view of the mod in the window that listens runs the command: a mod
with a view in the sidebar and one in the new tab page has both run it, and
they share the store to agree on what was done. Only the views of the
window the command was given in run it; those of the other windows see what
it changed in the store.

`cx.open(address)`: opens an `http` or `https` address in a new tab, or
a page of the same mod, `about:mod/<the mod's id>/<view>`: see
[`views`](#views-views-in-other-places).

```js
cx.open("https://example.com/agenda");
cx.open("about:mod/reading-desk/shelf");
```

`cx.layoutOptions()`: the values of the options of the window's layout, by
key: `true` or `false` for a switch, the value chosen for a choice. A
view that read them is drawn again when they change. See
[`layouts`](#layouts-layouts-of-the-window).

```js
const { side } = cx.layoutOptions();
```

`cx.openOverlay(view)` opens another view of the same mod over the window,
one whose place is `popover` or `dialog`; `cx.closeOverlay()` closes it.
One view is open over the window at a time. A popover opened by a click on
a button, an item or an action of a menu stands by what was clicked (the
menu's button for an action), under it or over it, wherever it fits. A
click outside a popover, or Escape in a dialog, closes it too; a click on
what opened the popover closes it and does not open it again.

```js
button({ icon: "bookmark-simple", onClick: () => cx.openOverlay("list") });
```

`cx.options()`: the values of the mod's [options](#options-what-the-user-can-change),
by their keys, as the user chose them or else as the manifest's defaults. A
view is drawn again, not started again, when the user changes one, so read
them in `render` rather than `init`.

```js
const { minutes = 25 } = cx.options();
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
The sidebar view stopped: line 12: TypeError: item: there is no prop "lable": item takes icon, label, detail, active, onClick
```

A promise that fails with nothing to catch it stops the view as a throw
does, with the line where it failed:

```
Its new tab view stopped: line 4: TypeError: cx.fetch: tracker.example.net is not one of the hosts the mod declares in "network"
```

The same words are in `mod.error` beside the manifest. A part with a prop
it does not have, or a value of the wrong kind, throws where it is made, so
the line is one of the call that made it. Save the script and the view
starts again: a view starts again whenever its script or its props
change, and its store is kept.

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
The new tab view stopped: line 4: ReferenceError: tab is not defined
```

### `views`: views in other places

```json
"views": {
  "note": { "script": "note.js", "place": "sidebar-top" },
  "list-button": { "script": "list-button.js", "place": "toolbar" },
  "list": { "script": "list.js", "place": "popover", "title": "Reading list" },
  "shelf": { "script": "shelf.js", "place": "page", "title": "Shelf" }
}
```

`views` gives a mod as many views as it likes, each by an id of its own
(small letters, digits and `-`) and in a place:

| `place` | Where the view shows |
| --- | --- |
| `sidebar-top` | At the top of the sidebar, over the tabs. |
| `sidebar` | At the foot of the sidebar, under the tabs. `sidebar-bottom` is the same place. |
| `new-tab` | In the new tab page, under the sites. |
| `toolbar` | Among the buttons of the address, after the downloads: in the sidebar or in the bar at the top, wherever the layout has them. Keep it to a button or two. |
| `popover` | Over the window, by the button, the item or the menu whose click opened it with `cx.openOverlay`; under the toolbar when nothing was clicked. |
| `dialog` | In the middle of the window, over a dimmed page, when a view opens it. |
| `page` | As the page of a tab, at `about:mod/<the mod's id>/<view>`. The tab is kept and restored as any other. |

`script` and `props` are as a sidebar view has them. `title`, for a
`page`, a `popover` or a `dialog` only, is what its tab or its top says:
the mod's name when there is none. The `sidebar` and `new-tab` fields above
are the same as a view of id `sidebar` or `new-tab` in that place.

A view a layout names in its sidebar shows there, and not also in its own
place: see below.

### `layouts`: layouts of the window

```json
"layouts": ["desk.json"]
```

A layout is a file of the mod's folder that says where the parts of the
window are. The layouts of every mod that is on are offered in **Settings →
Appearance**, each with a picture, the shipped ones first; the window takes
the one chosen at once, in every window. Its id is `<the mod's id>/<the
file's name>`, as `reading-desk/desk`. When its mod is turned off, the
window goes back to the shipped "Sidebar left".

```json
{
  "name": "Reading desk",
  "description": "The tabs on the right, the note on top, the spaces at the foot.",
  "window": { "sidebar": "right", "top": "address" },
  "sidebar": [
    { "block": "toolbar" },
    { "mod": "reading-desk", "view": "note" },
    { "block": "tabs" },
    { "block": "new-tab" },
    { "block": "spacer" },
    { "slot": "sidebar-bottom" },
    { "block": "spaces" }
  ],
  "options": {
    "side": {
      "kind": "choice",
      "label": "Sidebar",
      "description": "Where the tabs are.",
      "default": "right",
      "choices": [
        { "value": "left", "label": "Left" },
        { "value": "right", "label": "Right" },
        { "value": "none", "label": "None" }
      ],
      "set": {
        "left": { "window": { "sidebar": "left" } },
        "none": { "window": { "sidebar": "none", "top": "tabs-over-address" } }
      }
    },
    "note": {
      "kind": "switch",
      "label": "Note",
      "description": "Show the note at the top of the sidebar.",
      "default": true,
      "set": { "off": { "hide": ["reading-desk-note"] } }
    }
  },
  "look": { "theme": "Paper", "font": "Inter" }
}
```

Only `name` is required. `window` says where the sidebar is, `left`,
`right` or `none`, and what the bar at the top holds: `none`, `address`,
`tabs-over-address` (a strip of tabs over a bar with the address) or
`one-row` (both in one row). Without it, the sidebar is on the left and
the bar holds nothing. `"autohide": true` hides the sidebar, or the bar at
the top in a layout without one, until the pointer reaches that edge of the
window: it then slides in over the page, which keeps all of the window. The
shipped layouts offer it as an option:

```json
"autohide": {
  "kind": "switch",
  "label": "Hide the sidebar",
  "default": false,
  "set": { "on": { "window": { "autohide": true } } }
}
```

`sidebar` lists what the sidebar holds, from the top, as blocks. Each is
one of:

- `{ "block": … }`: a part of the browser's own. `toolbar` is the button that
  folds the sidebar with those of the address and the downloads; `address`,
  `tabs`, `new-tab` (the row that opens a tab: directly after `tabs`, it is
  the last row of their list and scrolls with it), `spaces`, and `spacer`,
  room that pushes what follows to the foot. Each is there once, `spacer`
  as often as you like.
- `{ "slot": "sidebar-top" }` or `{ "slot": "sidebar-bottom" }`: the views
  every mod puts in that place.
- `{ "mod": …, "view": … }`: one view of a mod, of this one or another. The
  view defaults to `sidebar`.

A block has an `id` to name it by in the options: by default its `block`,
its `slot`, or `<mod>-<view>`. `"hidden": true` leaves it out until an
option shows it. A sidebar holds at most 24 blocks.

The address and the tabs are in one place only: when the bar at the top
holds them, their blocks are left out of the sidebar. The tabs are always
somewhere: a layout that would leave them nowhere is refused, and one whose
options would has them at the end of its sidebar, or at the top without
one.

A block whose mod is not installed, is off, or has no such view is left out,
and Settings → Appearance says, under the layout, which block needs which
mod.

`options`, at most 8, are shown under the layout once it is chosen, in the
order they are written. Their keys are as herdr writes them: small letters,
digits and `_`, not starting with a digit. Each has a `label`, an optional
`description`, and a `kind`:

- `switch`: on or off, `default` `true` or `false`. `set` has what `on` and
  `off` change.
- `choice`: 2 to 6 `choices`, each a `value` and a `label`; `default` is a
  value. Three or fewer are shown side by side, more in a list. `set` has
  what each value changes.

What an option changes: `window` (its `sidebar`, its `top` or
`autohide`), `hide` and `show`, lists of block ids. Views read the values
with `cx.layoutOptions()`.

`look` is optional: the `theme` (a theme of a mod, by its name) and the
`font` the window takes while the layout is chosen. A theme chosen in
Settings → Appearance wins over the layout's, and a font the system does
not have is passed over. `material` is `solid` (the default) or `blur`:
with `blur`, what is behind the window shows through around the pages,
blurred, under the theme's `canvas` colour, while the pages stay opaque.
Windows 11 (22H2 and later) draws it with its Mica material and macOS
blurs it; elsewhere the window stays solid. It is what the window has until
the user turns **Translucent window** on or off in Settings → Appearance:
their choice then goes over the layout's, whichever layout they take. How
much of the `canvas` colour covers it is theirs too (**Tint**, there). The
frame's fills, lines and dimmer inks are made from the theme's `ink`,
`canvas` and `surface` while it is translucent, so that they read over any
wallpaper.

A layout that cannot be followed refuses its whole mod, which says why as
any other mistake does.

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

The mods folder holds `navi.d.ts`, the declarations of the module `"navi"`:
every part and every method of `cx`, for an editor that reads them. It is
written again at every start, from the same source as this page.

### `options`: what the user can change

```json
"options": {
  "warnAt": { "kind": "number", "label": "Warn after", "min": 1, "max": 120, "default": 25, "unit": "min" },
  "sounds": { "kind": "switch", "label": "Play a sound", "default": true },
  "style": {
    "kind": "choice",
    "label": "Style",
    "description": "How the time left is drawn.",
    "default": "bar",
    "choices": [
      { "value": "bar", "label": "Bar" },
      { "value": "ring", "label": "Ring" }
    ]
  },
  "greeting": { "kind": "text", "label": "Greeting", "placeholder": "Hello" }
}
```

Options are written as a [layout's](#layouts-layouts-of-the-window) are,
with numbers and texts besides. Each shows under its mod on the Mods page
while the mod is on,
in the manifest's order, with the control its kind calls for. Views read the
values with `cx.options()` and site scripts with `navi.options`. What the
user chose is kept in `settings.json`, under `mods.<the mod's id>.options`;
a value left at its default is not kept, so a later version's default
applies.

| Field         | What it is                                                         |
| ------------- | ------------------------------------------------------------------ |
| `kind`        | `switch`, `number`, `choice` or `text`. Required.                  |
| `label`       | The option's name, 40 characters at most. Required.                |
| `description` | A line under the label, 120 characters at most.                    |
| `default`     | The value before the user changes it, of the option's kind.       |
| `min`, `max`  | For a `number`: its bounds.                                        |
| `step`        | For a `number`: how far its buttons move it, 1 if left out.        |
| `unit`        | For a `number`: a word after it, such as `min`, 12 characters.     |
| `choices`     | For a `choice`: 2 to 12, each a `value` and a `label`. Required.   |
| `placeholder` | For a `text`: what the empty field shows.                          |

A key starts with a letter and holds letters, digits, `-` and `_`, 40 at
most; a mod has at most 24 options. Left out, a default is off, 0 (or the
nearest number its bounds allow), the first choice's value, or an empty
text. A choice's value is what the mod reads, each one once. A field
of another kind, a default that does not fit, or a key written twice
refuses the manifest, as any other mistake does. A value in the settings
that no longer fits, after the mod changed, gives way to the default.

## The shipped mods

The mods the browser comes with are in [`mods/`](../mods) of its source, and
listed in **Settings → Mods** under "Shipped with Navi":

- `search-engines`: the sites the command bar searches.
- `clean-links`: the tracking parameters taken out of links.
- `layouts`: the four layouts of the window: the tabs in a sidebar on the
  left or on the right, a tab strip, and one compact row, each of which can
  hide its sidebar or its top bar until the pointer reaches it. They are
  written as yours would be.
- `focus-timer`: a timer in the sidebar, to work for a while and then take
  a break. It is off until you turn it on, and its script is an example of
  a view to start from; its options set how long it runs and whether its
  bar shows. Its commands, `focus-timer.start`, `.pause` and
  `.reset`, are in the command bar and can be given keys.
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

## Safe mode

A mod that goes wrong can take keys away, or fill the sidebar with a view
that stops. Safe mode starts Navi with none of your mods and none of your
changes in **Settings → Shortcuts**: the shipped mods and the keys Navi
comes with only. Start it in one of three ways:

- hold Shift while Navi starts;
- start it with `--safe-mode`, as `navi --safe-mode`;
- run **Restart in safe mode** from the command palette.

Nothing is changed by it: your mods stay in their folder, unread, and your
keys stay in the settings. While it lasts, a button with a warning sign
sits beside the downloads. Click it to restart normally.

## Adding a mod from a link

**Add mod** on the Mods page, or the `add-mod` command, takes a link to a
mod someone published:

- a GitHub repository, `https://github.com/<owner>/<repository>`, whose
  `mod.json` is at its root;
- a folder of one, `https://github.com/<owner>/<repository>/tree/<branch>/<folder>`;
- a `.zip` file at an `https` address, with a `mod.json` at its root or in
  one folder of it.

The mod's files are fetched into memory, without cookies, and nothing is
written yet. A mod is 64 files and 8 MiB at most, 2 MiB a file; a zip that
names a file outside itself (`..`, or a path from a drive's root) is refused
whole. Its `mod.json` is read as any other, versions of Navi included.

A review then says what the mod is: its name, version, author and
description, what it adds, the sites its scripts run on and those it
restyles, the hosts its views connect to (its `network`), its options, and
where it comes from. A mod with scripts is shown
with a warning: they run in those pages with what the pages have. Nothing is
installed until **Install** is clicked.

The mod's id is the folder's name, or the repository's. When you already have
a mod with that id, or one ships with Navi, the review offers to install the
new one beside it under a free id, such as `focus-timer-2`, or to replace it.
Nothing is ever overwritten without that choice.

### Updates

A mod added from a link keeps where it came from in `.source.json` in its
folder: the link, the version, and a digest of each file. Its row on the
Mods page has **Check for update**, which fetches the link again and compares
the files. When they differ, **Update** opens the same review; it names the
files you changed since, which the update replaces. Nothing is checked or
updated on its own.

Delete `.source.json` to make the mod your own: it then has no link, and no
update.

## The gallery

The **Gallery** tab of the Mods page lists the public GitHub repositories
with the topic `navi-mod`, most starred first, with each one's
`preview.png`. It asks GitHub only when the tab is opened, keeps the list
for ten minutes, and says so when GitHub limits how often it is asked.
**Add** goes through the same review as a link.

## Sharing a mod

A mod is shared as a public GitHub repository:

- `mod.json` at the root, with its files beside it;
- `README.md`: what it does, for people who find it on GitHub;
- `preview.png`: what it looks like, about 2:1, 2 MiB at most, shown in the
  gallery;
- `RECIPE.md`, if you like: how to make it again by hand or with an agent,
  in six parts, as herdr's are: its name and preview, what you see, how it
  behaves, what it is built from, the pitfalls, and how to tell it works;
- the topic `navi-mod` on the repository, so the gallery lists it.

A repository can hold several mods in folders: link to each folder. Give
each release a new `version` in `mod.json`, so the review names it. The row
of a mod you added from a link has a button that copies that link, to send
it on.

## Restyles

**Restyle this site** (`restyle-site`) opens a panel over the page that
changes how its site looks without code: parts hidden, colours, a tint, a
font and its size, and CSS of your own. What it makes is a mod like yours,
written by the browser at each change in the panel:

```
mods/
  restyle-news-example-com/
    mod.json
    restyle.css
```

The id is `restyle-` and the site, its dots made dashes. The site is the
page's host without `www.`, and covers the hosts under it, as any mod's
`styles` do. `mod.json` names the one stylesheet:

```json
{
  "name": "news.example.com restyled",
  "description": "How news.example.com looks, changed in the restyle panel.",
  "version": "1.0.0",
  "styles": {
    "news.example.com": "restyle.css"
  }
}
```

`restyle.css` begins with what the panel shows, as JSON in a comment on
its first line, and then the CSS made of it:

```css
/* navi-restyle {"hidden":[{"selector":"#cookie-notice","label":"We use cookies"}],"colors":"dark","tint":215,"font":"serif","size":110} */
/* Made in the restyle panel, which writes this file again at each change.
   What follows "Your CSS" is yours, kept as you write it. */

/* Hidden */
#cookie-notice { display: none !important; }

/* Colours */
html { filter: invert(1) hue-rotate(180deg) contrast(0.88) !important; }
…

/* Your CSS */
.headline { letter-spacing: 0.01em; }
```

Each part hidden is a selector the panel builds from the part picked: an
`id` that looks lasting stops it (`#cookie-notice`), else the way down from
`body`, by tag, by classes that look lasting (not those a tool generates,
nor states such as `open`), and by place among its kind where the classes do
not tell it apart. A restyle keeps 200 parts at most.

Write what you like after `/* Your CSS */`, from **Edit CSS** or any
editor: the panel keeps it, and the page takes it as soon as it is saved.
The rest of the file, `mod.json` too, is the panel's: what you change there
is lost at its next change. A restyle the panel leaves with nothing in it
is deleted, folder and all.

The panel's switch is the mod's switch, as on the Mods page; the bin
deletes the folder. **Share** saves the folder as `restyle-<site>.zip` in
the downloads. Unzipped in another mods folder, or put at an `https`
address for **Add mod**, it is the same restyle there, which that panel
edits in turn. A folder named `restyle-<site>` that is not a restyle (its
`restyle.css` is missing or does not begin with the panel's line) is never
written to or deleted: the panel says it is in the way.

## What a mod is trusted with

A mod is a file you put there, and the browser follows it. What these
manifests can do is bounded all the same: a search engine receives the
searches you send it and no others, an image you search with goes to the
site of its engine only, suggestions are asked at the searched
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