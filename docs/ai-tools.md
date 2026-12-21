# Agents and other AI tools

Everything below is in **Settings → Agents**: the chat, its agent and API
key, the saved prompts, the helpers, and the control of the browser by
tools outside it.

Coding agents (Claude Code, Gemini CLI, opencode, Codex), Claude
Desktop and any other client of the Model Context Protocol (MCP) can
control Navi: open tabs, read pages, click, type, run
commands and write mods. They do it in the user's own window and profile,
signed in where the user is, and the user sees it happen.

It is off until the user turns it on, and each client asks once before it
acts.

## Setting it up

1. Open **Settings → Agents → Browser control** and turn on **Allow AI
   tools to control the browser**.
2. The card then shows what adds Navi to the chat's agent, with the path of
   the Navi that runs. **Copy** it. For Claude Code, Gemini CLI and Codex
   it is a line to run once in a terminal:

   ```sh
   claude mcp add --scope user navi -- "C:\Users\you\AppData\Local\Programs\Navi\navi.exe" mcp
   gemini mcp add --scope user navi "…/navi.exe" mcp
   codex mcp add navi -- "…/navi.exe" mcp
   ```

   For opencode it is the server to add to
   `~/.config/opencode/opencode.json`. A profile for trying
   (`BROWSER_PROFILE`) is named in it too.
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

## The chat in the browser

**Chat** (Ctrl+E, Cmd+E on a Mac, or the command bar) opens a
panel on the right of the page. You can drag its edge to make it wider or
narrower, and double-click the edge to reset the width. The chat runs on
your own coding agent, installed and signed in, or on an Anthropic API key
of yours (see below). With neither, the panel says how to set up the
agent and links to the key's setting. See
[ADR 0002](adr/0002-chat-through-claude-code.md) and
[ADR 0007](adr/0007-chat-with-any-coding-agent.md) for how it works and
why.

**Default agent**, in **Settings → Agents → Chat**, picks the agent a new
chat runs. In the chat, the menus in the field pick the agent of that chat
(among those set up, and the API key when one is saved), its model and its
effort. The model and effort are remembered for each agent. The header
lists the window's chats: **New chat** starts another and keeps the one
before running, and the menu switches between them or closes one. When an
agent isn't signed in, **Sign in** opens its sign-in page in your browser
(opencode and Gemini CLI ask a question first, in a terminal window), and the
chat starts the agent again once you're signed in.
The agents: Claude (Claude Code), Gemini CLI, opencode or Codex.
**Default agent** lists only those set up, and the Claude API once its key
is saved. Without a choice, or when the one chosen is removed, new chats use
the first set up, in that order. Every agent is spoken to through the Agent Client
Protocol. Claude Code and Codex speak it through their adapters, programs
of their own. **Settings → Agents → Agents** installs any of them in one
click, from the registry of ACP agents, into the browser's own folder:
Claude (its adapter, with Claude Code) and opencode as downloads,
Gemini CLI and Codex with npm, which needs Node.js. Each row says how the
agent stands, and has **Sign in** and **Remove** for what the browser installed. Agents you
installed yourself are found too. Agents keep their own tools (shell,
file edits), which ask in the chat before they run, with **Allow**,
**Always allow** and **Deny**. The browser's tools run without asking.

- **Enter** sends, **Shift+Enter** starts a new line, and **Escape** gives
  the keys back to the page. The field grows to eight lines, then scrolls.
  Nothing is sent while an input method is composing.
- The page in view goes with your message. Its chip above the field turns
  that off. Type `@` to add other open tabs. The chips stay on one line:
  long titles are cut short, and past two named tabs a **+N** chip counts
  the rest. Each message shows the tabs that went with it. When the tab in
  view is private, the chip says so and the suggestions are hidden.
- **Saved prompts**: the bookmark under a message you sent saves it as a
  prompt, named from its first words. Type `/` at the start of the field to
  pick one; it fills the field. Rename or delete them in **Settings →
  Agents → Saved prompts**. They are kept with the profile's
  settings.
- Tool calls show as short steps, such as "Read the page" or "Clicked
  “Send”". Click a step to see what the browser answered. When there are
  three or more steps in a row, they fold under one line.
- Before it pays, posts, sends a message or deletes something, Claude asks
  in the chat with **Allow** and **Deny**.
- When Claude writes a mod, the turn ends with a line naming the mod and
  an **Open mods** button. The browser picks the change up within a second.
- **Stop** ends the turn, and **New chat** starts over with a new
  conversation.

The chat doesn't need **Allow AI tools to control the browser**: that
setting is for programs outside the browser. Every agent is given the
browser's tools as the MCP server `navi mcp`, in the agent's session: no
file is written for it, and nothing is added to the agent's config. The
agent also loads your own MCP servers, rules and settings, as it does in a
terminal. The chat acts in its own window, and a private window has no
chat.

To try the API key on a cheaper model, start the browser with
`NAVI_CHAT_MODEL` set, for example `NAVI_CHAT_MODEL=haiku`.

### With an API key

Without Claude Code, or if you'd rather be billed on an API account, open
**Settings → Agents**, paste a key in the **Claude API** row (**Get a key**
opens the Claude Console) and select **Save**. The Claude API then shows in
**Default agent** and in the chat's agent menu, like an agent. The chat's
model menu picks Claude Sonnet 5.5 (the default), Opus 5.5 or Haiku 5.5,
and its effort menu low, medium or high.

- The key is kept by the system: Windows Credential Manager (entry
  "Navi Claude API key"), or the keychain on macOS. It is never written to
  the profile's files or to the log. **Remove** deletes it. A profile for
  trying (`BROWSER_PROFILE`) keeps it in its own `keys` folder instead.
- The browser sends the conversation to `api.anthropic.com` itself,
  through its own network stack (the system's proxy, none of your
  cookies), and streams the answer into the panel.
- Claude gets the same tools as `navi mcp` and the chat's `ask_user`. They
  run in the browser, in the chat's window, exactly as on the Claude Code
  path; private tabs stay out of reach.
- Errors are said plainly in the panel: a refused key, a rate limit, no
  credit left, Anthropic busy or unreachable. If Claude declines a
  request, the turn ends saying so, and the next message starts afresh.

## The tools

Tabs are named by the ids `list_tabs` gives, and windows by the ids
`list_windows` gives. A tool that takes `tab` acts in the window that has
the tab, and on the tab in view when it is left out. A tool that takes
`window` acts in the window in front when it is left out. The chat acts in
its own window unless a tab or a window is named.

| Tool | What it does |
| --- | --- |
| `list_tabs` | The tabs of every window: id, title, address, whether in view, space, window, whether that window is in front, pinned, asleep, loading. A pinned tab or a favorite is listed once, in the window that has its page. |
| `list_windows` | The windows: id, the space shown, the tab in view, how many tabs of its own, which one is in front. |
| `open_tab` | Opens an http or https address in a new tab, in view unless `background`. |
| `activate_tab` | Shows a tab, waking it if it sleeps. |
| `close_tab` | Closes a tab; one with unsaved work asks the user first. |
| `move_tab` | Moves a tab to another `window`, or to a new one when none is named. Its page goes with it as it is. Pinned tabs and favorites are in every window and don't move. |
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
| `list_spaces`, `switch_space` | The spaces, with the one a window shows, and shows one there. |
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

- **Off by default.** Nothing listens until the switch is on or a chat is
  open. Turning the switch off ends every connection from outside, and
  outside programs are refused while it is off, even while a chat runs.
- **The chat is known by its token.** Each conversation has a random token,
  which reaches its `navi mcp` through the environment. Only a connection
  with a live token skips the question and is given `ask_user`.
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
  are not offered, nor those of the notes: no tool opens, reads or writes
  them. The browser's own pages (settings, history, passwords)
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
- The browser's own commands run in the window in front, as from its
  command bar, or in the `window` named.
