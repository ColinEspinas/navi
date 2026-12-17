# Mods

A mod changes the browser: it adds sites to search, names tracking parameters
to take out of links, gives keys to commands, restyles sites and runs scripts
in them, gives the browser other colours. The browser's own features of
that kind are mods too, shipped inside the program and written exactly as
yours are.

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

## The shipped mods

The mods the browser comes with are in [`mods/`](../mods) of its source, and
listed in **Settings → Mods** under "Shipped with Navi":

- `search-engines`: the sites the command bar searches.
- `clean-links`: the tracking parameters taken out of links.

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
mod that is off adds nothing and stays listed. With every search engine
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
