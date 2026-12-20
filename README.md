# Navi

A small desktop web browser, driven from the keyboard, private by default and
built to be extended with mods. It is Chromium under a native interface
written in Rust: no Electron, no web page drawing the window.

It runs on **Windows** and, newly, on **macOS**; Linux is planned.

![The browser's window: tabs in a sidebar, two of them pinned, and a page](docs/images/window.png)

## Why another browser

- **A command bar instead of a toolbar.** `Ctrl+T` or `Ctrl+L` opens one field
  that goes to addresses, searches, switches to open tabs, finds visited pages
  and runs commands. The window around the page stays almost empty.
- **Private from the first start.** Ads and trackers are refused before they
  leave the computer, third-party cookies are refused, tracking parameters are
  taken out of links, and sites are told the user does not want their data
  sold. Nothing is sent to the browser's maker, because nothing is collected.
- **Light.** One native window drawn on the GPU by [GPUI](https://www.gpui.rs),
  with pages by Chromium through [CEF](https://github.com/chromiumembedded/cef).
  Only the tab in view is loaded at start; the others sleep until used.
- **Made to be changed.** Four layouts, every action a named command behind
  one keymap the user changes in the settings, and mods: a folder with a
  manifest that adds searches, keys, themes, styles and scripts for sites,
  and views to the sidebar, written in JavaScript.
- **One design system.** Every control comes from
  [fndn](https://github.com/ColinEspinas/fndn-ui), ported to GPUI in
  `crates/fndn`, with its motion: short transitions that say where a thing went,
  the same for a key as for the pointer.

## A look around

| | |
| --- | --- |
| ![The command bar over a page, listing a search and an open tab](docs/images/command-bar.png) | ![The command palette listing commands with their keys](docs/images/command-palette.png) |
| **The command bar** finds open tabs, visited pages and searches as you type. | **The command palette** (`Ctrl+Shift+P`) lists every command with its keys. |
| ![The blocker's panel under the address field](docs/images/blocker.png) | ![The settings, on the theme and the layouts](docs/images/settings.png) |
| **The blocker** says what it refused on the page, and has switches for the site. | **Settings** are a tab like any other. |

![The tab strip layout in the dark theme](docs/images/tab-strip-dark.png)

The same window with the tabs in a strip, in the dark theme. Sites that have a
dark version are told to show it.

## What it does

The short version. Every behaviour is described in
[docs/features.md](docs/features.md).

**Tabs and layouts**
- Tabs in a sidebar on the left or the right that folds to a rail, in a tab
  strip, or in one compact row with the address.
- Drag tabs into the order you want; pin the ones you keep (`Ctrl+D`).
- Folders of pinned tabs, folders inside folders: they are the bookmarks.
  Closing a pinned tab puts it back on the address it was pinned on.
- Private tabs (`Ctrl+Shift+N`) that leave nothing behind: no history, and
  what sites store is in memory only.
- The session comes back at start. Closed tabs reopen with `Ctrl+Shift+T`.
- Peek: `Shift` and a click on a link shows it in a card over the page you
  are on. Close it (`Esc`) or make a tab of it (`Ctrl+O`).

**Getting around**
- The command bar: addresses, searches, open tabs, history and commands.
  Bangs such as `!w`, `!gh` and `!mdn` search a site directly, resolved on
  the computer.
- Search suggestions from the chosen engine, off until you turn them on, and
  careful about what they send.
- A new tab page with the sites visited most, and a history page (`Ctrl+H`)
  searched by word and narrowed to a period.

**Privacy and blocking**
- EasyList and EasyPrivacy from the first start, with optional lists for
  annoyances and for the sites of another language.
- A count in the address field of what was refused on the page, a panel with
  switches for the site, and figures over time in the settings. The figures
  stay on the computer and never name the pages visited.
- Global Privacy Control, no third-party cookies, no tracking parameters in
  links, no local addresses through WebRTC, nothing fetched ahead of the
  user. [docs/privacy.md](docs/privacy.md) says what this rests on and what
  it does not cover.
- Always use secure connections: a site without HTTPS is loaded only once
  the user chooses to go on to it.
- Secure DNS: names of sites can always be looked up over HTTPS through
  Cloudflare, Quad9, Mullvad, Google or a server of the user's choice.
- Pages run in Chromium's sandbox, on Windows and on macOS: a page that
  takes over the process it runs in through a fault of Chromium holds only
  that process.

**In a page**
- Find in page, zoom, print, full screen (`F11`), view source (`Ctrl+U`).
- A menu on the other button of the pointer, or on the menu key, for links,
  images, selected text and fields, with spelling corrections.
- Downloads with a list that is kept between runs (`Ctrl+J`).
- Chromium's developer tools (`F12`), and "Inspect" on anything in a page.

**What a page may ask**
- Camera, microphone, screen, location, notifications and clipboard are asked
  for in a prompt that does not block the page, and the answer is kept for
  the site.
- Sign-in prompts, `alert`, `confirm` and `prompt` are the browser's own,
  under the name of the site that speaks.
- A page with unsaved work asks before its tab, or the browser, closes.
- Quitting while a file downloads asks first.
- Navi can be made the default browser from Settings.
- A link for another program (`mailto:`, a meeting, an editor) is never
  opened without asking, unless the user chose to always open links of its
  kind.

**Mods**
- A mod is a folder with a `mod.json` in the profile. It adds sites to
  search with their bangs, names tracking parameters to take out of links,
  gives keys to commands or takes them away, restyles sites and runs
  scripts in them, gives the browser other colours, and adds a view to the
  sidebar: a block under the tabs, drawn by a script with the browser's own
  parts, which reads the window's tabs and runs commands.
- The browser's own search engines and tracking parameters are mods too,
  shipped in the program and written as anybody's: each can be turned off,
  or copied and changed. So is a focus timer for the sidebar, off until it
  is turned on.
- A mod is followed as soon as its file is saved and the browser is back in
  front. One that cannot be followed goes on as it last worked, and says
  what is wrong in the settings and in a file beside it.
- How to write one: [docs/mods.md](docs/mods.md).

**When something goes wrong**
- A page that crashed says so where it was, with a button to reload it. The
  other tabs are not affected.
- A page that could not be loaded says why in plain words.

## Coming from Arc

Arc stops on 22 December 2026. What Arc users rely on most is here:

- **Spaces** with a name, an icon and a colour, each with its own tabs.
- **Pinned tabs that are saved links.** One that is not open costs nothing.
  Closing it puts it back on its pinned address, where it was.
- **Favorites**: a grid of site icons shared by every space, each a tab
  that stays open as you switch spaces.
- **Folders** of pinned tabs, inside each other, that stay open or closed.
- **Archive**: tabs unseen for a while close by themselves and wait in
  Archived tabs (off for profiles from before it, a week for new ones).
- **Splits**, **peeks** (`Shift` and a click), a sidebar that folds to a
  rail, and a command bar in place of a toolbar.

To bring your Arc sidebar over, run **Import from a browser** from the
command palette (`Ctrl+Shift+P`), or use **Settings → General → Import from
another browser**, and choose Arc. Each Arc space becomes a space with its
pinned tabs and folders, your favorites stay favorites, and your
history comes too. Passwords and cookies stay in Arc: export passwords from
Arc as CSV and import them in **Settings → Passwords**. Chrome, Edge, Brave,
Vivaldi, Helium, Opera and Firefox bookmarks and history import the same
way.

## Keys

The ones used most, as a Windows keyboard has them; they are Arc's where
Arc has one. The settings list all of them, and
[docs/keyboard.md](docs/keyboard.md) has the Mac's beside them. On a Mac
they are given with `⌘` where another browser there would: `⌘T`, `⌘L`,
`⌘W`, `⌘⇧T`, `⌘F`, `⌘[` and `⌘]` for back and forward, `⌘,` for the
settings, `⌘S` for the sidebar, `⌃Tab` from tab to tab, `⌥⌘↓`/`↑` and
`⌥⌘→`/`←` from tab to tab and space to space as in Arc, `⌃1` to `⌃9` for
the spaces. Keys a PC gives with `Alt+Shift` a Mac gives with `⌃⌥`, and
`⌘.` stops a page loading.

| Keys | What they do |
| --- | --- |
| `Ctrl+T` | New tab, in the command bar |
| `Ctrl+L`, `Alt+D` | Edit the address |
| `F6`, `Shift+F6` | Keys to the next or previous area: page, sidebar, address |
| `Alt+Shift+T` | Keys to the sidebar's rows |
| `Ctrl+Shift+P` | Command palette |
| `Ctrl+W` | Close tab |
| `Ctrl+Shift+T` | Reopen closed tab |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Last used tab, and back |
| `Ctrl+Page Down`, `Ctrl+Page Up`, `Alt+Shift+↓`, `Alt+Shift+↑` | Next and previous tab |
| `Ctrl+1` to `Ctrl+8`, `Ctrl+9` | Tab by position, last tab |
| `Alt+1` to `Alt+9` | Space by position |
| `Ctrl+Shift+Page Up`, `Ctrl+Shift+Page Down` | Move the tab earlier or later |
| `Ctrl+D` | Pin or unpin the tab |
| `Ctrl+Shift+K` | Duplicate the tab |
| `Alt+Shift+V`, `Alt+Shift+U` | Split view, unsplit view |
| `Alt+Shift+Right`, `Alt+Shift+Left` | Next and previous space |
| `Shift` and a click on a link | Peek at the link |
| `Ctrl+O`, `Esc` | Make a tab of the peek, close the peek |
| `Ctrl+Shift+N`, `Alt+Shift+N` | New private tab, new private window |
| `Ctrl+S`, `Ctrl+Shift+B` | Fold or unfold the sidebar |
| `Alt+Shift+P` | Picture in picture |
| `F11` | Full screen |
| `Alt+Left`, `Alt+Right` | Back and forward |
| `Ctrl+R`, `Ctrl+Shift+R` | Reload, reload without the cache |
| `Ctrl+F`, `F3`, `Shift+F3` | Find in page, next, previous |
| `Ctrl+=`, `Ctrl+-`, `Ctrl+0` | Zoom in, out, reset |
| `Ctrl+Shift+C` | Copy the page's address |
| `Ctrl+H`, `Ctrl+J`, `Ctrl+,` | History, downloads, settings |
| `Ctrl+U`, `F12` | View source, developer tools |
| `Ctrl+Shift+L` | Fill a saved password, or a one-time code in a code field |
| `Alt+Shift+A` | Give the keys to the prompt a page shows, and back |

A page that has its own use for `Ctrl+S`, `Ctrl+F`, `Ctrl+G`, `Ctrl+P`,
`Ctrl+D`, `Ctrl+U`, `Ctrl+O`, `Esc`, `Ctrl+Shift+K`, `Ctrl+Shift+L` or the
`Alt+Shift` arrows keeps it. `Ctrl+K` and `Ctrl+B` are left to web
applications.

## Status

Early. Releases are on the [releases page](https://github.com/ColinEspinas/navi/releases):
a folder to unzip on Windows, a disk image on macOS (Apple silicon). Once
installed, Navi updates itself: it fetches each new release, checks its
signature, and installs it when it starts again. Each change is also built
by the [build workflow](.github/workflows/build.yml), whose runs keep the
result to download. Neither is signed by a known developer. On macOS the system
refuses such a download until it is told the application may run, once it
has been dragged to the Applications folder:

```sh
xattr -dr com.apple.quarantine /Applications/Navi.app
```

| | |
| --- | --- |
| Windows | Works. |
| macOS | New, on Apple silicon: it starts, shows pages and takes the keyboard, and has been used little. |
| Linux | Not started. Pages will have to be drawn off screen there, as Wayland does not let one program's window sit inside another's. |

If Navi quits on its own, the reason is often in what Chromium logged, in
the profile: `%LOCALAPPDATA%\Navi\profile` on Windows,
`~/Library/Application Support/Navi/profile` on macOS. Until Navi starts
again it is `engine/engine.log`; the next start keeps it as
`engine/engine.last.log`, and the start after that replaces it, so attach
it to the report before starting Navi twice. On macOS the system's crash
report is in `~/Library/Logs/DiagnosticReports`.

Not built yet:

- Mods that change the layout, or add views elsewhere than the sidebar and
  the new tab page. What mods do today is in [docs/mods.md](docs/mods.md).
- Taking up a download the browser was closed on where it stopped: it can
  be downloaded again, from the start.
- Protection against a site recognising the machine by its fonts, canvas,
  screen or graphics card.

## Building

Requirements: Rust (the toolchain is pinned in `rust-toolchain.toml`), Visual
Studio 2022 build tools with the Windows SDK, and CMake and Ninja. With
[mise](https://mise.jdx.dev) the last two come from `mise.toml`:

```sh
mise install
mise exec -- cargo run -p browser
```

The first build downloads the Chromium Embedded Framework (about 1 GB) into
`.cef/`, where it survives `cargo clean`.

On macOS the requirements are Rust, Xcode's command line tools, CMake and
Ninja. Chromium runs there only from an application bundle, so the program
is not started with `cargo run`: build, then make `dist/Navi.app` and open
it.

```sh
mise exec -- cargo build --release
scripts/bundle-macos.sh
open dist/Navi.app
scripts/package-macos.sh   # the disk image, to give to someone else
```

A bundle is signed for no one in particular, and the keychain then asks for
the profile's keys again after every build. Run
`scripts/make-signing-identity-macos.sh` once: it makes a certificate this
Mac signs its builds with, in a keychain of its own, and "Always Allow"
then holds for every build after. It means nothing to another Mac.

On Windows `scripts/package-windows.ps1` gathers the program and the engine's
files into `dist/Navi`. Only that package runs pages in Chromium's sandbox:
its `navi.exe` is CEF's sandbox launcher, which runs the browser from
`navi.dll`. `cargo run` runs `navi-app`, the same browser without the
sandbox, for development.

```sh
mise exec -- cargo test --workspace
mise exec -- cargo clippy --workspace --all-targets
```

Two environment variables help while developing:

- `BROWSER_PROFILE=<directory>` uses another profile, leaving your own tabs
  and history alone. Such a profile for trying keeps its keys in its own
  `keys` folder, readable by your account only, and Chromium keeps a fixed
  key of its own, so a build made for trying never asks for the keychain
  however often it is built again.
- `BROWSER_LOG=info|debug|trace` says more on the terminal.
- `BROWSER_SLEEP_AFTER=<seconds>` has tabs go to sleep after that many
  seconds unseen in place of what the settings say, unless they say never,
  to see it happen. Debug builds only.

Chromium logs to `engine/engine.log` in the profile, and the run before is
kept as `engine/engine.last.log`: after a crash, that is where the reason is.
The profile is `%LOCALAPPDATA%\Navi\profile` on Windows and
`~/Library/Application Support/Navi/profile` on macOS.

## How it is put together

Seven crates, each a small interface over what it hides:

| Crate | What it is |
| --- | --- |
| `crates/core` | The browser's own logic: the session, what typed text means, the keymap, the history, suggestions, settings, permissions, downloads. No UI toolkit and no engine: all of it is tested without a window. |
| `crates/fndn` | The fndn design system for GPUI. Tokens and icons are generated from fndn's spec files at build time. |
| `crates/engine` | The web engine: pages, where they go in the window, what happens in them, and which of their requests may leave. Nothing outside this crate knows Chromium. |
| `crates/blocker` | Whether a request is for an ad, a tracker or an annoyance, what to hide in a page, the filter lists and the counts. No UI, no engine, no network. |
| `crates/updater` | Updates: the signed manifest of a release, and putting the version it has in the place of the one installed, all of it or none. No engine and no network. |
| `crates/app` | The shell: the window, the sidebar, the bars, the command bar, the built-in pages, and the loop that keeps the engine working. A library, run by `navi-app` or, on Windows, by Chromium's sandbox launcher. |
| `crates/windows-dll` | The browser as `navi.dll`, the library Chromium's sandbox launcher runs on Windows. Nothing else. |

A few rules hold it together:

- **The session is the truth.** Keys, buttons and page events change the
  session; one function then makes the pages, the keyboard and the saved
  profile follow.
- **One path for every key.** A key becomes a chord whether it came from the
  window or from a page; the keymap turns it into a command.
- **The engine is asked, never driven.** Requests to it are queued and
  carried out at the top of the event loop.
- **A built-in page is a tab like another.** Settings, history and the new
  tab page have addresses, so they are listed, closed and restored as any
  tab.
- **Views show and report.** They are given what to show and say what the
  user asked for; they change nothing themselves.

More in the documents:

- [docs/features.md](docs/features.md): everything the browser does, in
  detail.
- [docs/architecture.md](docs/architecture.md): the crates, the blocker,
  motion, and how pages share the window with the interface.
- [docs/privacy.md](docs/privacy.md): what sites are kept from learning, and
  what is not covered.
- [docs/mods.md](docs/mods.md): how to write a mod.
- [CONTEXT.md](CONTEXT.md): the vocabulary used in the code and the
  documents.

## Credits and licence

Built on [Chromium](https://www.chromium.org) through CEF,
[GPUI](https://www.gpui.rs) from the Zed editor, Brave's
[adblock-rust](https://github.com/brave/adblock-rust), the
[EasyList](https://easylist.to) filter lists and
[Phosphor Icons](https://phosphoricons.com). [NOTICE](NOTICE) lists what is
included from others and under which terms.

Navi is free software under the GNU General Public License, version 3 or
later: see [LICENSE](LICENSE).

The crates declare `GPL-3.0-or-later`.
