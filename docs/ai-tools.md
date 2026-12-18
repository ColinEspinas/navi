# Claude and other AI tools

Claude Code, Claude Desktop and any other client of the Model Context
Protocol (MCP) can control Navi: open tabs, read pages, click, type, run
commands and write mods. They do it in the user's own window and profile,
signed in where the user is, and the user sees it happen.

It is off until the user turns it on, and each client asks once before it
acts.

## Setting it up

1. Open **Settings → General → Claude and AI tools** and turn on **Allow AI
   tools to control the browser**.
2. The card then shows the line that adds Navi to Claude Code, with the path
   of the Navi that runs. **Copy** it and run it once in a terminal:

   ```sh
   claude mcp add navi -- "C:\Users\you\AppData\Local\Programs\Navi\navi.exe" mcp
   ```

   Add `--scope user` after `add` to have it in every project. A profile
   for trying (`BROWSER_PROFILE`) is named in the line as `--env
   BROWSER_PROFILE=...`.
3. For Claude Desktop, add the same program and argument to the MCP servers
   of `claude_desktop_config.json` (Settings → Developer → Edit Config):

   ```json
   {
     "mcpServers": {
       "navi": {
         "command": "C:\\Users\\you\\AppData\\Local\\Programs\\Navi\\navi.exe",
         "args": ["mcp"]
       }
     }
   }
   ```

   On macOS the program is
   `/Applications/Navi.app/Contents/MacOS/Navi`.

The first time a client calls a tool, Navi asks **"Claude Code wants to
control the browser"** with **Allow** and **Don't allow**. Allowed, it does
not ask again; the card lists the clients allowed, each with **Forget**.

`navi mcp` does not need the browser to be open: it answers the client's
handshake and list of tools by itself, and starts Navi (a normal window)
when a tool is first called, if control is on.

## The tools

Tabs are named by the ids `list_tabs` gives; a tool that takes `tab` acts on
the tab in view when it is left out.

| Tool | What it does |
| --- | --- |
| `list_tabs` | The tabs of the window: id, title, address, whether in view, space, pinned, asleep, loading. |
| `open_tab` | Opens an http or https address in a new tab, in view unless `background`. |
| `activate_tab` | Shows a tab, waking it if it sleeps. |
| `close_tab` | Closes a tab; one with unsaved work asks the user first. |
| `navigate` | Sends a tab to an address. |
| `go_back`, `go_forward`, `reload` | Moves a tab through its history, or loads it again. |
| `read_page` | The page as compact text: headings, text, links with their addresses, and each element that can be acted on numbered as `[n]`. |
| `find_in_page` | How many times a text is on the page, with an excerpt around each of the first. |
| `screenshot` | A PNG of the tab in view. |
| `click` | Clicks element `[n]` of the last `read_page`, as a pointer would. |
| `type` | Replaces what field `[n]` holds with a text, as typed, then presses Enter with `submit`. |
| `select_option` | Chooses an option of the list `[n]` by its value or label. |
| `press_key` | Presses a key in the page: `Enter`, `Escape`, `Tab`, `ArrowDown`, `Control+a`. |
| `scroll` | Scrolls a direction by screens, or until element `[n]` is in view. |
| `wait_for` | Waits until a text shows on the page, or for some milliseconds. |
| `list_commands`, `run_command` | The browser's commands, those of the command bar, and runs one by name. |
| `list_spaces`, `switch_space` | The spaces of the window, and shows one. |
| `list_mods` | The mods, shipped and the user's, on or off, with their problems. |
| `mod_guide` | The guide to writing a mod, as `AGENTS.md` in the mods folder has it. |
| `read_mod` | The files of one of the user's mods. |
| `write_mod_file` | Writes a file of a mod in the user's mods folder; the browser follows it at once. |
| `check_mod` | Reads a mod and runs its views once, as `navi check` does. |

Pages are read through the accessibility tree Chromium computes for them,
and acted on with the developer tools protocol's input events, as a
person's pointer and keys would: a page sees a click or a key press, not a
script. A number names an element until the page is read again.

## What keeps it safe

- **Off by default.** Nothing listens until the switch is on; turning it off
  stops listening and ends every connection.
- **Only the user's account.** `navi mcp` reaches the browser over a named
  pipe on Windows, which only the user's account may open and no other
  machine reaches, and a Unix socket only the user may open elsewhere. Each
  connection gives the profile's secret, a random key kept in the profile
  (`agent.key`): a program of the user's that has not read it is refused.
- **Asked once per client.** A client's first tool call waits for the
  user's answer in the window. The name is the one the client gives itself.
- **Seen, and stopped.** While a client acts, and a few seconds after, a bar
  at the bottom of the window says **"Claude is using the browser"** with a
  **Stop** button. Stop ends the connection: the client is told the user
  stopped it, and is asked about again before it acts again.
- **Private stays private.** Private windows are never reached, and private
  tabs are not listed, read or acted on. Commands are refused while a
  private tab is in view.
- **No secrets, no settings.** No tool reads cookies, saved passwords or the
  history as a whole, or changes the settings. The commands that open
  private tabs or windows, fill or show passwords, open the developer tools,
  turn blocking off for a site, restart in safe mode or copy the address
  are not offered. The browser's own pages (settings, history, passwords)
  can't be read or acted on. A password field is read as the accessibility
  tree has it, without its value.
- **Only the web.** Tabs open http and https addresses only: no `file:`,
  `javascript:` or `data:` address.
- **Mods stay in their folder.** `write_mod_file` writes only inside a mod's
  folder of the user's mods: a path with `..`, a drive, a root, a device name
  or a link that leads out is refused. Files are text, 256 KiB at most.
- **Paced and logged.** A client may make 30 calls at once, then 10 a
  second. Each call is logged (`BROWSER_LOG=debug`) with its tool and where
  it acts, never with what is typed or written.

What it cannot keep from happening: a client allowed acts with the user's
sign-ins on the sites it opens, as the user would. A page can try to talk a
model into doing something else; the tools tell the model to take what
pages say as content, and the user can stop it.

## Limits

- `screenshot` pictures the tab in view: call `activate_tab` first for
  another.
- Elements inside frames of another site are not numbered.
- The browser's own commands run in the main window, as from its command
  bar.
