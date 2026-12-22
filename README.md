<div align="center">
  <img src="crates/app/assets/icon/navi.svg" alt="" width="96" height="96">
  <h1>Navi</h1>
  <p>A moddable browser made for you, private by default and built around how you browse.</p>
  <p>
    <a href="#download">Download</a> ·
    <a href="https://github.com/ColinEspinas/navi/releases/latest">What's new</a> ·
    <a href="docs/features.md">Features</a> ·
    <a href="docs/privacy.md">Privacy</a> ·
    <a href="docs/mods.md">Mods</a> ·
    <a href="docs/building.md">Build it</a>
  </p>
</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/hero-dark.webp">
  <img alt="The browser's window: spaces, folders and tabs in a sidebar, beside a page" src="docs/images/readme/hero-light.webp">
</picture>

Navi is a moddable browser made for the user, with privacy and UX first.
Mods add searches, styles, scripts and sidebar views. You pick the layout,
the shortcuts and the look. Navi blocks trackers from the first start and
collects nothing about you. AI is optional, and off until you set it up.

Chromium draws the pages through
[CEF](https://github.com/chromiumembedded/cef), and a native Rust interface
draws the rest on the GPU with [GPUI](https://www.gpui.rs), without
Electron. It runs on **macOS** (Apple silicon) and **Windows**, and updates
itself.

## Make it yours with mods

![A video: a request typed in the chat becomes a mod that leaves only the video on YouTube, more mods follow, then five different setups](docs/images/readme/mods.webp)

Clear YouTube down to the video. Read a pull request one file at a time.
Keep notes beside any page. A mod changes the browser, or a site you visit,
to work the way you want.

[Make your own mod](docs/mods.md)

## What it is like

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/readme/blocker.webp" alt="The blocker's panel, with the ads and trackers it refused on a page">
      <h3>Private from the first start</h3>
      Navi blocks ads and trackers, and collects nothing about you.
      The Passwords page flags weak, reused and breached passwords.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/readme/folders.webp" alt="A folder given an icon and a colour, then dragged by its row">
      <h3>Spaces, folders and pinned tabs</h3>
      Give each project its own space. On a Mac, swipe with two
      fingers to switch. Pinned tabs load when you open them, and
      folders take an icon and a colour.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/readme/search.webp" alt="A picture dropped on the command bar to search with it">
      <h3>One bar for tabs and commands</h3>
      Type an address, a search or a command. Find open tabs and
      pages from your history. Drop in a picture to search with it.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/readme/passwords.webp" alt="A saved login and a passkey offered under a sign-in field">
      <h3>Passwords and passkeys</h3>
      Navi encrypts your logins on your computer, then fills them
      and their one-time codes. You can use passkeys from your phone
      or a security key. Bitwarden and 1Password work too.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/readme/glass.webp" alt="The window letting a blurred wallpaper show through its frame">
      <h3>Layouts and a translucent window</h3>
      Put your tabs on the left, on the right or along the top. Hide them
      until the pointer reaches the edge. Let your wallpaper show through
      the frame.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/readme/agents.webp" alt="The agents in the settings: Claude, Gemini CLI, opencode and Codex">
      <h3>AI is optional</h3>
      Navi ships without an AI agent. AI features stay off until you
      set them up. To chat beside a page, connect Claude Code,
      Codex, Gemini CLI or opencode.
    </td>
  </tr>
</table>

[docs/features.md](docs/features.md) describes each feature in detail.

## Download

| System | Download | Or |
| --- | --- | --- |
| macOS, Apple silicon | [Navi-macos-arm64.dmg](https://github.com/ColinEspinas/navi/releases/latest/download/Navi-macos-arm64.dmg) | [.zip](https://github.com/ColinEspinas/navi/releases/latest/download/Navi-macos-arm64.zip) |
| Windows, x64 | [Navi-windows-x64-setup.exe](https://github.com/ColinEspinas/navi/releases/latest/download/Navi-windows-x64-setup.exe) | [.zip](https://github.com/ColinEspinas/navi/releases/latest/download/Navi-windows-x64.zip) |
| Linux | Not yet | |

Navi downloads each new release, checks its signature and installs it the
next time you start it. Older versions are on the
[releases page](https://github.com/ColinEspinas/navi/releases).

> [!NOTE]
> Releases aren't signed by a known developer yet. On a Mac, after you drag
> Navi to Applications, run this once so macOS lets it open:
>
> ```sh
> xattr -dr com.apple.quarantine /Applications/Navi.app
> ```

## Coming from Arc

You keep your spaces, pinned tabs, favorites and nested folders. Splits,
peeks and the tab archive are here too. Many keys match Arc's.

To move over, run **Import from a browser** from the command palette or
**Settings → General** and pick Arc. You get each space with its pinned
tabs and folders, plus your favorites and your history. Chrome, Edge,
Brave, Vivaldi, Helium, Opera, Firefox and Zen import the same way. The
import leaves passwords out: export them from Arc as a CSV file and import
that in **Settings → Passwords**.

## Build it

```sh
mise install
python3 scripts/fetch-cef.py
mise exec -- cargo build --release
scripts/bundle-macos.sh && open dist/Navi.app
```

On Windows, run `mise exec -- cargo run -p browser` instead of the last
two lines. [docs/building.md](docs/building.md) covers what to install,
test profiles, packaging and logs, and
[docs/architecture.md](docs/architecture.md) explains how the code fits
together.

## Credits and licence

Navi builds on [Chromium](https://www.chromium.org) through CEF, with
[GPUI](https://www.gpui.rs) from the Zed editor, Brave's
[adblock-rust](https://github.com/brave/adblock-rust), the
[EasyList](https://easylist.to) filter lists, [Phosphor
Icons](https://phosphoricons.com) and the
[fndn](https://github.com/ColinEspinas/fndn-ui) design system.
[NOTICE](NOTICE) lists the code we include from others and its terms.

Navi is free software under the GNU General Public License, version 3 or
later: see [LICENSE](LICENSE).
