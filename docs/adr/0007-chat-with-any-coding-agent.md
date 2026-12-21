# The chat runs the user's own coding agent, through the Agent Client Protocol

[ADR 0002](0002-chat-through-claude-code.md) put the chat on the user's own
Claude Code. People already pay for and sign in to other coding agents:
Gemini CLI, Cursor's agent, Codex, opencode, GitHub Copilot and more. This
ADR makes the chat work with whichever one the user already runs. The
browser still keeps no credential and bills no one. The user picks the
agent in **Settings → Agents → Chat → Chat agent**.

**Decision.** The chat speaks the **Agent Client Protocol** (ACP) to every
agent, with no exception: Claude Code goes through its ACP adapter,
`claude-agent-acp`, as Codex goes through `codex-acp`. The stream-JSON
path of ADR 0002 is gone from the chat. The browser's tools reach every
agent the same way: as the stdio MCP server `navi mcp`, known to the
browser by the chat's token.

A first draft kept Claude Code on its own stream-JSON. On 2026-12-21 the
user decided that every agent goes the same way, Claude Code included.

## The Agent Client Protocol

ACP (agentclientprotocol.com, Apache-2.0, first made by Zed and now in the
`agentclientprotocol` organisation) is to coding agents what LSP is to
language servers. The client starts the agent as a subprocess, and they
exchange JSON-RPC 2.0, one message per line, on its stdin and stdout.
Version 1 is stable: the version is an integer, and new features come as
capabilities. A version 2 is in preview since 2026-11-20. Agents negotiate
it per connection, so a version 1 client sees no change.

What the chat uses:

- `initialize`, version 1. The client gives no file system and no terminal
  (`fs.readTextFile: false`, `writeTextFile: false`, `terminal: false`), so
  the agent uses its own.
- `session/new`, with the mods folder as `cwd` and one MCP server in
  `mcpServers`: `{"name":"navi","command":<this program>,"args":["mcp"],
  "env":[{"name":"NAVI_CHAT_TOKEN","value":…}]}`. A stdio server is the
  one transport every agent must support. The spec says agents "SHOULD
  connect to all MCP servers specified by the Client".
- `session/prompt` for each message. The first message carries the
  browser's instructions as a text block before it, because the protocol
  has no system prompt. (`sessionCapabilities.systemPrompt` exists, but
  few agents offer it.) The turn ends with the answer's `stopReason`:
  `end_turn`, `cancelled`, `max_tokens`, `max_turn_requests` or `refusal`.
- `session/update` notifications. The chat shows `agent_message_chunk`
  (text as it is written), `tool_call` and `tool_call_update` (its steps,
  their ends and their output). It reads `agent_thought_chunk`, `plan`,
  commands, modes, usage and anything newer, and shows none of them yet.
- `session/request_permission`, sent by the agent before a tool runs. A
  call of one of the browser's own tools, named as the browser's, is
  allowed once by itself (see below). Any other is shown as the chat's
  Allow and Deny card, plus **Always allow** when the agent offers
  `allow_always`. The answer is the option the agent
  offered (`{"outcome":"selected","optionId":…}`). The agent keeps any
  "always" decision; the browser keeps none.
- `session/cancel` for **Stop**. Questions still open are answered
  `cancelled`, as the protocol asks. The five seconds of ADR 0002 still
  apply: an agent that hasn't ended the turn by then is ended.
- An error `-32000` (authentication required), or a message about signing
  in, becomes "Cursor isn't signed in. Run `cursor-agent login` in a
  terminal…". The chat never calls `authenticate`: signing in stays in the
  agent's own terminal flow (`claude` for Claude Code, as before).
- Every other request from the agent (`fs/*`, `terminal/*`, elicitation,
  anything newer) is answered `-32601`.

The agents the first slice knows, with the line that runs each:

| Agent | Run as | Needs | Sign in |
|---|---|---|---|
| Claude Code | `claude-agent-acp`, from npm's `@agentclientprotocol/claude-agent-acp` or its release archive | Node ≥ 22, or none with the archive | `claude` |
| Gemini CLI | `gemini --acp` | Node (npm) or Homebrew | `gemini` |
| ~~Cursor~~ | `cursor-agent acp`: removed on 2026-12-21, see below | | |
| opencode | `opencode acp` | its installer | `opencode auth login` |
| Codex | `codex-acp`, from npm's `@agentclientprotocol/codex-acp` | Node | `codex login` |

Others speak ACP too and would be one row each in `AgentKind`. Copilot CLI
runs as `copilot --acp`, Goose as `goose acp`, Kiro as `kiro-cli acp`,
Qwen Code with `--acp`, and the registry lists about 45 more. Gemini's
`--experimental-acp` is deprecated in favour of `--acp`.

Cursor's `cursor-agent acp`, version 2026.09.08, was run on this machine
for `initialize` alone, with no session and no prompt. It answered protocol
1, `loadSession`, MCP over http and sse (stdio is implied), images in
prompts, `session/list`, and one auth method ("Run 'agent login' first").
That line is the recorded handshake in the tests. No other agent could be
tried without signing in.

`claude-agent-acp` 0.118.1 was read, not run (it isn't installed here).
It speaks version 1 unless asked for 2, and runs the Claude CLI of its own
package, or the one `CLAUDE_CODE_EXECUTABLE` names (2.1.327 or newer). The
chat names none: the adapter's own CLI shares the user's sign-in with
their `claude`. It gives an MCP tool's call its name (`mcp__navi__…`) as
`name` on `tool_call`, and in `_meta.claudeCode.toolName` on a permission
request.

## Options considered

- **One integration per agent, each on its own headless CLI** (what ADR
  0002 did for Claude Code: `claude -p --output-format stream-json`,
  `gemini -p --output-format stream-json`, `cursor-agent -p
  --output-format stream-json`, `codex exec --json`). Every one has its own
  event format, its own way to give MCP servers (a config file, flags, the
  user's global config), its own permission model, and often no way at all
  to ask the client before a tool runs. That means N readers to keep up
  with N release cycles, and no answer for an agent the browser doesn't
  know.
- **ACP for every agent but Claude Code** (the first draft). Claude Code
  would have kept `--tools=` (none of its own tools), `--strict-mcp-config`
  and `--no-session-persistence`, with no Node and no second copy of its
  CLI. It also kept two code paths, and Claude Code a case apart in every
  feature to come. Not chosen.
- **ACP for every agent, Claude Code included (chosen)**, through the
  adapter `@agentclientprotocol/claude-agent-acp`. One reader, written once
  against a stable, versioned protocol that the agent makers keep up, and
  any new ACP agent is a row in a table. The adapter is a Node program
  (≥ 22) wrapping the Claude Agent SDK, or a release archive that holds its
  own `claude` and needs no Node. Its `--hide-claude-auth` switch refuses a
  claude.ai subscription, except a Claude Enterprise plan; the chat doesn't
  pass it, so the adapter runs on whatever the user signed in with, as
  `claude` does in a terminal.
- **The ACP Rust SDK** (`agent-client-protocol` 5.9, Apache-2.0, needs no
  Tokio). It went 1.0 in June 2026 and has had several breaking majors
  since. It pins its schema crate exactly, wants `Send` handlers, and
  brings `futures-concurrency`, `tracing`, `anyhow`, `uuid` and a proc
  macro. The chat needs eight messages, and the browser's other readers
  (`chat::stream`, `chat::api`) are small and sans-IO, tested on recorded
  lines. So `chat::agents::acp` is the same: about 450 lines, lenient
  about what it doesn't know. The SDK becomes worth it if the chat ever
  serves `fs/*` or `terminal/*`, or speaks version 2.
- **Installing agents from the ACP registry (chosen, 2026-12-21)**
  (`cdn.agentclientprotocol.com/registry/v1/latest/registry.json`: id,
  version, and per platform an archive with its program, `args` and
  usually a SHA-256, or an `npx` package). A normal user doesn't install
  an adapter from GitHub in a terminal, so **Settings → Agents → Agents**
  has **Install** for each (`chat::agents::registry`,
  `chat::agents::install`):
  - Claude (`claude-acp`, its adapter with its own Claude CLI, about
    180 MB) and opencode (`opencode`) are archives:
    downloaded through the engine's network stack, so the system's proxy
    and certificates apply, checked against the registry's SHA-256, and
    unpacked into the browser's own `agents` folder (the profile's, for a
    profile for trying), never into the system's. A name that leads out
    of the folder, or a link that does, refuses the whole archive. Files
    written by the browser carry no quarantine attribute on macOS.
  - An entry without a checksum (Cursor's was one) is taken on HTTPS from
    where the registry names alone, as its maker's installer does.
  - Gemini CLI and Codex's adapter are npm packages only: installed with
    the user's `npm` (`npm install --prefix …`, no shell), which needs
    Node.js; without it the row says so.
  - Each agent keeps a manifest of its version, program and arguments.
    `AgentKind::find` looks there before the user's own installs, and the
    program runs with the registry's arguments. **Remove** deletes it.
- **Serving the tools over the ACP connection itself** (MCP-over-ACP, an
  unstable draft: `{"type":"acp"}` in `mcpServers`, then `mcp/message`
  requests on the same pipe). There would be no `navi mcp` subprocess and
  no token. Only the Claude and Codex adapters implement it, opencode says
  it won't, and it targets MCP 2026-07-28 alone. Revisit once it is stable.

## How the browser's tools reach the agent

As before, the tools reach the agent only as MCP. The server goes in
`session/new`'s `mcpServers`, and the token goes in its `env` on the
agent's stdin. It is also in the agent's own environment, for an agent
that drops the `env` it is given. No file is written for it.

The relay, its hello with the token, `ask_user`, the chat's own window and
"no Claude is using the browser bar" (ADR 0002) are unchanged, and work the
same for every agent. The token is never among the arguments. The seam's
test `no_agent_is_given_the_token_among_its_arguments` checks this for
every agent.

## What an agent can do in the chat

ADR 0002 started Claude Code with no tool of its own and none of the
user's MCP servers. ACP has no such switches, so that is gone for Claude
Code too. Every agent comes with its own tools: shell, file edits in the
mods folder, web fetch. It also loads the MCP servers, rules and settings
in the user's own config. What keeps that in check:

- Their tools ask through `session/request_permission`, so the user sees
  each one in the chat with Allow and Deny. An agent the user set to run
  everything without asking (`--yolo`, or Claude Code's allow rules in its
  settings) will not ask.
- The agent runs in the mods folder, not in a project.
- The chat gives it no file system or terminal of the browser's.
- Only `navi mcp`, with the token, acts in the browser. The browser's
  rules on private tabs, its own pages, passwords and cookies hold for
  every agent.

The browser's own tools run without asking, as they did for Claude Code
with `--allowedTools mcp__navi__*`, now for every agent: a permission
request for a call the agent names by the browser's server
(`mcp__navi__read_page`, `navi__read_page`, `navi/read_page`, `navi:
read_page`, `navi.read_page`, `read_page (navi MCP Server)`, in `name`, a
`_meta` `toolName` or the title) is answered with the agent's `allow_once`.
The tools that act ask the user themselves, through `ask_user`, before a
payment, a post, a message or a deletion. A bare name (`read_page`) could
be a tool of the agent's own, so it is asked. A shell command whose title
merely contains a tool's name is neither allowed nor labelled as the tool.
Cursor's ACP once ignored `mcpServers` from `session/new`. Cursor's staff
say it was fixed in 2026. If an agent still ignores it, the chat answers
without the browser's tools, which needs checking with each agent once
someone can sign in.

## What changes for users

- **Settings → Agents** gathers the chat, its saved prompts, the helpers
  and the browser's control by outside tools, all once in **General**.
- **Settings → Agents → Agents** sets every provider up: each agent
  (install, sign in, remove) and the **Claude API** (its key, saved or
  removed). **Settings → Agents → Chat → Default agent** lists only what is
  set up, as the chat does. Without a choice, or when the one chosen is no
  longer set up, new chats use the first set up: Claude first, then the
  others in the table's order, then the Claude API. The user decided
  (2026-12-21) against an "Automatic" choice and against listing what
  isn't set up: the earlier rule that a chosen agent missing is never
  replaced gave way to it.
- **The chat knows only what is set up**: the agents installed, and the
  API key when one is kept. Setting up (installing, the key) is the
  settings' job; a chat with nothing set up says so and opens them.
  Claude Code is called **Claude** in the chat and the settings.
- **Default agent**, in the settings, is the way a new chat goes. A menu
  in the chat's field picks another for that chat alone. Beside it, the
  **model** and the **effort** the agent offers through ACP's session
  config options (categories `model` and `thought_level`, set with
  `session/set_config_option`), or, with the key, the models and the
  efforts of the Messages API. What the user picks is remembered for that
  agent (`chat_options`) and given to its next session. So that the
  choices are there before the first message, the agent starts as the
  chat opens; nothing is sent to it until the user writes.
- **Several chats a window.** The header names the chat shown, in a menu
  of the window's chats (each with its agent, and "working" while it
  answers) that switches to another or closes it. **New chat** starts
  another and keeps the one before running. Picking another agent in a
  chat that has begun starts a new chat with it.
- **Sign in** sits beside a failure that says an agent isn't signed in.
  The chat declares ACP's `auth.terminal`, reads the terminal sign-ins the
  agent offers in `authMethods` (Claude's adapter offers `--cli auth login
  --claudeai`), or takes the one its makers document (`opencode auth
  login`). A sign-in that only waits on a web page runs with no window:
  Claude's opens the user's browser itself; one that prints its page has
  the browser open it in a tab. The chat says "Finish signing in in your browser" with Cancel,
  and starts the agent again once it is signed in. A sign-in that asks
  questions first (opencode's provider, Gemini CLI's way in), or one that
  fails at once without a page, runs in a terminal window of the system's
  (a `.command` file on macOS). Its questions name the agent too ("Gemini
  CLI asks to use a tool").
- **Logos.** Each agent shows its maker's mark, from the ACP registry's
  icons: Claude's and Gemini's in their colours, opencode's and OpenAI's,
  of one colour, in the theme's ink (fndn's `Glyph`).
- **Cursor is removed** (the user, 2026-12-21). Its ACP server offers no
  choice of model, so neither the chat's model menu nor the helpers' could
  pick one, and its command line's `--model` would have made it a case
  apart. Its handshake, recorded above, stays in the tests as a real
  agent's answer.
- **Claude Code needs its adapter.** Someone who chats through Claude Code
  today installs `claude-agent-acp` once (`npm install -g
  @agentclientprotocol/claude-agent-acp`, or the release archive). Until
  then the chat shows the setup steps in place of the conversation. Their
  sign-in carries over.
- In the chat, Claude Code now has its own tools and the user's MCP
  servers and settings, as every agent does, and asks before it runs one.
- **Always allow** appears on a question from an agent that offers it.
- The API key, its model and the saved prompts don't change.
- **The helpers** (tab titles, download names, summaries) have an agent of
  their own, apart from the chat's, which can change from chat to chat:
  **Settings → Agents → Helpers → Agent**, among what is set up, the
  first set up without a choice. Decided by the user on 2026-12-21.
  Each question is one short ACP session (`chat::agents::ask`), in an empty
  folder of its own, with no MCP server and no token. Every tool the agent
  asks for is refused, so it can only answer. It ends after 90 seconds at
  most. **Helpers → Model** picks the model they ask (decided by the user
  on 2026-12-21): the agent's models as its sessions offer them (ACP's
  `model` config option), learned from a chat or, when no chat has seen
  them, from a short session that asks nothing; the Claude API's models
  with the key. Without a choice it takes the quickest the agent offers by
  its name (Haiku, Flash, Mini…), or the agent's own. Each helper's
  session sets that model, and the lowest effort the agent offers, before
  its question (`chat::agents::Brief`).
- **Browser control** shows what adds the browser to the chat's agent: the
  `mcp add` line of Claude Code, Gemini CLI or Codex, or the server to add
  to opencode's `opencode.json`.

## Migration

There is nothing to migrate in a profile. `chat_agent` is new and absent,
which means the first set up, Claude where it is installed, as before. In the code:

- `chat::claude_code` is gone. Its process became `agents::process`
  (`Runner`, `Process`, `Launch`), and the instructions moved to
  `chat::instructions`. `helpers::claude` became `helpers::model`, its
  `claude -p` an `Agent` asked through `chat::agents::ask`.
  `chat::stream` (Claude Code's stream-JSON) is gone, but for `Said`, now
  `chat::said`.
- `chat::agents` is the seam:
  - `AgentKind`: the table above, with finding, launching, setup steps and
    the sign-in sentence.
  - `acp::Acp`: sans-IO. It says which lines to write and reads lines into
    `Said` and questions.
  - `Session`: the protocol and a process, started by a `Runner`. The
    application's `System` runner runs the real program; the tests' runner
    is a fake agent.
- The panel keeps one `agents::Session` instead of Claude Code's
  `Running`. `Way::ClaudeCode` became `Way::Agent(AgentKind)`, and
  `Reply::Agent(Question)` answers an agent's own question.

## What the chat lacks as a daily driver

Found by reading `chat::panel`, `chat::transcript` and the protocols. No
message was sent to any agent: that needs an account.

1. **History.** A conversation is gone after **New chat**, after closing
   the window, or after a restart. There is no list of past chats.
   ACP's `session/list`, `session/load` and `session/resume` (Cursor
   offers `list`) are unused.
2. **Retry and edit.** A failed or stopped turn offers nothing: the user
   types the message again. A sent message can't be edited and sent
   again, and an answer can't be asked for again.
3. **Errors.** "Claude Code stopped" hides why, because what the program
   wrote on stderr goes to the log only. A retry under way is not shown,
   so a turn looks stuck. Nothing tells
   the user they are offline. Failures have no **Show details**.
4. **Onboarding.** Sign-in is found out on the first message, by a failed
   turn. ACP's `auth/status` could check it when the panel opens. There is no "check the connection" in Settings.
5. **Permissions.** Only Allow and Deny, and Always where the agent
   offers it. There is no
   "for this site" or "for this conversation" on `ask_user`. The card
   shows a tool's input as raw JSON, cut at 400 characters. An agent's
   own tools can't be turned off, only refused one by one.
6. **What goes with a message.** Only the text of whole pages (read as the
   tools read them, cut at 30,000 characters). There is no screenshot of
   the page, no selection only, no file or picture dropped in, and no
   paste of an image. ACP's `resource` and `image` blocks (Cursor:
   `image: true`) would carry them.
7. **What the agent shows.** Its thinking, its plan (`plan`), its usage
   and cost (logged only), its slash commands
   (`available_commands_update`) and its modes and models (ACP config
   options) are not shown or offered. `NAVI_CHAT_MODEL` names a model for
   the API key alone. A
   picture a tool gave reads "[a picture]".
8. **Reading answers.** There is no copy button on a message or a code
   block, no syntax colours, and no tables in the Markdown reader. Links
   open in a new tab only.
9. **Keys.** There is no key to stop a turn (Escape gives the keys back
   to the page), no Up to edit the last message, and no key for New chat.
10. **Scale.** The whole transcript is laid out again for each piece of
    text. A long conversation will slow down: there is no list that draws
    only what is in view.
11. **One chat per window**, and not after a restart. It can't be moved to
    its own window.
12. **The look.** Redesigned on fndn after this decision (the canvas "Navi
    chat"): a flat transcript, fndn's empty state, tags, card, alert, menu
    and popover, one field for the composer. With it came **Try again**
    on a failed turn and **Copy** on a block of code, so items 2 and 8 are
    partly answered.

## Questions for the user

- The browser's own tools run without asking when the agent names them by
  the browser's server, as Claude Code's did. Keep that, or ask for each
  until **Always allow**?
- Should Claude Code in the chat be held to the browser's tools again,
  through the adapter's own session options (`_meta.claudeCode.options`)?
  That is an ACP extension of Claude's, so a case apart again.
- The helpers should run on something quick (the user, 2026-12-21). The
  card recommends it, and the API key, on Claude Haiku with no program to
  start, as the quickest. Asking an agent for a quicker model of its own
  waits for ACP's session config options.

## Consequences

- Each agent loads its user's own memory files, rules and MCP servers into
  the chat, Claude Code included, whose `--strict-mcp-config` is gone.
- Whether a third-party client may run a user's Pro or Max plan through
  Claude Code's adapter is a question about Anthropic's terms, not about
  code. The chat runs the user's own program on their own sign-in, and
  keeps no credential.
- An agent that is the user's own sends what they write, and the pages
  they share, to that agent's maker, under the user's terms with them. The
  Settings row says so.
- `chat::agents::acp` follows ACP version 1. A newer agent that answers
  another version is refused with a sentence. Version 2 will be a new
  reader behind the same seam.
- Every agent is one process per open conversation, as in ADR 0002, plus
  Node for those installed through npm, Claude Code's adapter among them.
  Claude Code's adapter brings its own copy of the Claude CLI.
