# The chat with Claude runs on the user's own Claude Code

The browser has a chat with Claude in a panel beside the page (Ctrl+E,
Cmd+E on a Mac). It answers questions about the user's tabs, acts in them
and writes mods. The browser does not talk to a model itself. It starts the
user's own Claude Code (`claude`) headless, one process for each
conversation:

```
claude -p --input-format stream-json --output-format stream-json --verbose
       --include-partial-messages --no-session-persistence
       --disable-slash-commands --tools= --strict-mcp-config
       --mcp-config <profile>/chat-mcp-<id>.json
       --allowedTools "mcp__navi__*"
       --permission-prompt-tool mcp__navi__permission_prompt
       --system-prompt <the chat's prompt>
```

The config names one MCP server, the `navi mcp` of the program that runs.
That server is the same relay that outside clients use (see
[ai-tools.md](../ai-tools.md)). Each message is a line written to the
process, and each line it writes back is read as it comes. Stop sends
Claude Code's `interrupt` control request, and the process is ended if the
turn has not ended five seconds later. New chat ends the process, and so
does closing the window.

## Why Claude Code

- **The user's own plan, no key kept.** Most people who want this already
  pay for Claude and have signed in to Claude Code. The chat uses that
  sign-in, so the browser keeps no credential and bills no one.
- **The loop is already written.** Claude Code runs the agent loop: tool
  calls, retries, context limits and the permission prompts. Its output
  streams text as it is written, which the panel shows.
- **The tools are the ones outside clients get.** The chat reaches the
  browser through the same MCP tools and the same checks as Claude Code run
  from a terminal. Private tabs, the browser's own pages, passwords,
  cookies and settings stay out of reach, and there is a single place to
  keep them safe.

## How the chat's relay is known

`navi mcp` cannot tell the chat's Claude Code from one the user started in
a terminal: both run the same program with the same secret. So the browser
makes a random token for each conversation. The token reaches the relay
through `NAVI_CHAT_TOKEN` in Claude Code's environment, which the MCP
server inherits, and never through a file. The relay says the token in its
hello, as well as the profile's secret, and the browser holds the token
only while that chat runs. A connection with the token:

- needs no "wants to control the browser" question, because the user's
  message is their consent;
- acts in the chat's own window, not the main one;
- is not shown in the "Claude is using the browser" bar, because the panel
  shows its own work and has its own Stop;
- is the only connection given two more tools:
  - `ask_user`, which Claude calls before a payment, a public post, a
    message sent or data deleted, as the system prompt and the tool's
    description say. The panel shows it as a card with Allow and Deny.
  - `permission_prompt`, named by `--permission-prompt-tool`. Claude Code
    hides that tool from the model, so it cannot also be the question tool:
    the two are kept apart. With every navi tool allowed and none of Claude
    Code's own, it should never be called. If it is, the request shows as
    the same kind of card.

A relay started for a chat never starts a browser. If no browser listens,
the chat is over.

## The "Allow AI tools" setting

The setting is about programs outside the browser, and it stays off by
default. The chat does not need it. The browser listens while the setting
is on, or while a chat runs, and refuses outside clients while the setting
is off, even when it listens for a chat. A second setting for the chat was
left out: the chat sends nothing until the user writes a message and sends
it, and a switch that only guards a panel the user opens themselves would
not protect anything more.

## What goes with a message

The page in view goes with a message unless the user turns its chip off.
Tabs named with `@` go too. Each tab is read with `read_page`, as the tools
read it, and is cut to 30,000 characters. It is sent inside a
`<shared_tab>` tag, which the system prompt says to treat as content, not
as instructions. A private tab is never offered or read, and a private
window has no chat. Each message in the panel shows which tabs went with
it.

## Considered options

- **The Messages API in the browser, with a key.** This is the second way
  in, kept for people without Claude Code (see below). It is not the first
  because it needs a paid API key apart from the user's Claude plan, and
  the browser would have to write and keep its own agent loop.
- **The Claude Agent SDK.** It is Claude Code as a library for Node or
  Python. Shipping a runtime for it would go against the browser's small
  footprint. It would also run on a key, not on the user's sign-in.
- **Registering the browser in the user's Claude Code config**
  (`claude mcp add`). This was refused: the chat would change the user's
  own setup, and every one of their projects would see the server. The
  config is a temporary file, and `--strict-mcp-config` keeps the user's
  other servers out of the chat.
- **`--bare` or `--safe-mode`.** `--bare` drops the sign-in that the chat
  runs on. `--safe-mode` drops the `--mcp-config` server.

## The way in with an API key (designed, not built)

If `claude` is not found, the panel says how to install it and links to
the setup page. The second way in, not built yet:

- The user pastes an Anthropic API key in the panel or the settings. It is
  kept in the system's keychain through the same store as the passwords'
  key, never in the profile's files.
- The browser calls the Messages API itself with streaming. The default
  model is `claude-sonnet-5-5`, and the user can choose another. The tools
  are the same `TOOLS` and `CHAT_TOOLS` schemas, carried out in process by
  `agent::driver::run_in`, so no relay is needed. `ask_user` goes to the
  same cards.
- The loop is a manual tool-use loop, so that each call can wait for the
  user's Allow or Deny. All the tool results of a turn go back in a single
  user message.
- Thinking is adaptive. The model's `refusal` stop reason ends the turn
  with a plain sentence.

## Consequences

- The chat needs Claude Code installed and signed in. Its behaviour follows
  Claude Code's releases, and the stream-JSON lines may change shape.
  `chat::stream` reads them leniently and is tested on recorded lines.
- Claude Code loads the user's own memory files (`~/.claude/CLAUDE.md`) and
  plugins into the chat, as it does everywhere. Their instructions can
  change how Claude answers in the browser.
- `--no-session-persistence` keeps Claude Code from writing the
  conversation to disk. Anthropic still receives what is sent, under the
  user's own Claude terms.
- One process per open conversation: a few tens of megabytes while a chat
  is open, nothing when none is.
