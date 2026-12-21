# The chat runs the user's own coding agent, through the Agent Client Protocol

[ADR 0002](0002-chat-through-claude-code.md) put the chat on the user's own
Claude Code. People already pay for and sign in to other coding agents:
Gemini CLI, Cursor's agent, Codex, opencode, GitHub Copilot and more. This
ADR makes the chat work with whichever one the user already runs. The
browser still keeps no credential and bills no one. The user picks the
agent in **Settings → General → Claude and AI tools → Chat agent**.

**Decision.** The chat speaks the **Agent Client Protocol** (ACP) to every
agent except Claude Code. Claude Code stays on its own stream-JSON, as in
ADR 0002, behind the same seam. The browser's tools reach every agent the
same way: as the stdio MCP server `navi mcp`, known to the browser by the
chat's token.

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
- `session/request_permission`, sent by the agent before a tool runs. It
  is shown as the chat's Allow and Deny card, plus **Always allow** when
  the agent offers `allow_always`. The answer is the option the agent
  offered (`{"outcome":"selected","optionId":…}`). The agent keeps any
  "always" decision; the browser keeps none.
- `session/cancel` for **Stop**. Questions still open are answered
  `cancelled`, as the protocol asks. The five seconds of ADR 0002 still
  apply: an agent that hasn't ended the turn by then is ended.
- An error `-32000` (authentication required), or a message about signing
  in, becomes "Cursor isn't signed in. Run `cursor-agent login` in a
  terminal…". The chat never calls `authenticate`: signing in stays in the
  agent's own terminal flow, as it was for Claude Code.
- Every other request from the agent (`fs/*`, `terminal/*`, elicitation,
  anything newer) is answered `-32601`.

The agents the first slice knows, with the line that runs each:

| Agent | Run as | Needs | Sign in |
|---|---|---|---|
| Claude Code | `claude -p --input-format stream-json …` (ADR 0002) | its installer | `claude` |
| Gemini CLI | `gemini --acp` | Node (npm) or Homebrew | `gemini` |
| Cursor | `cursor-agent acp` | Cursor's installer | `cursor-agent login` |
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

## Options considered

- **One integration per agent, each on its own headless CLI** (what ADR
  0002 does for Claude Code: `claude -p --output-format stream-json`,
  `gemini -p --output-format stream-json`, `cursor-agent -p
  --output-format stream-json`, `codex exec --json`). Every one has its own
  event format, its own way to give MCP servers (a config file, flags, the
  user's global config), its own permission model, and often no way at all
  to ask the client before a tool runs. That means N readers to keep up
  with N release cycles, and no answer for an agent the browser doesn't
  know. Kept for Claude Code alone, for the reasons below.
- **ACP for every agent, Claude Code included**, through the adapter
  `@agentclientprotocol/claude-agent-acp`. That adapter is a Node program
  (≥ 22) wrapping the Claude Agent SDK, or a bundle that ships its own
  `claude`. It would add a Node runtime, or a second copy of Claude Code,
  to what works today with the user's `claude` alone. Its source also
  carries a `--hide-claude-auth` switch whose comment says the integration
  "must never bill a claude.ai subscription, except a Claude Enterprise
  plan". Whether a third-party client may run a user's Pro or Max plan
  through it is a question about Anthropic's terms, not about code. ADR
  0002's direct `claude -p` is the user running their own CLI, as in a
  terminal. Not chosen now. If the user wants one protocol for all, it is
  a small change behind the seam (`Speaks::Acp` for Claude Code).
- **ACP for every agent but Claude Code (chosen).** One reader for all the
  others, written once against a stable, versioned protocol that the agent
  makers keep up. Any new ACP agent is a row in a table. Claude Code loses
  nothing it has today: `--tools=`, `--strict-mcp-config`,
  `--no-session-persistence` and the permission prompt tool stay.
- **The ACP Rust SDK** (`agent-client-protocol` 5.9, Apache-2.0, needs no
  Tokio). It went 1.0 in June 2026 and has had several breaking majors
  since. It pins its schema crate exactly, wants `Send` handlers, and
  brings `futures-concurrency`, `tracing`, `anyhow`, `uuid` and a proc
  macro. The chat needs eight messages, and the browser's other readers
  (`chat::stream`, `chat::api`) are small and sans-IO, tested on recorded
  lines. So `chat::agents::acp` is the same: about 450 lines, lenient
  about what it doesn't know. The SDK becomes worth it if the chat ever
  serves `fs/*` or `terminal/*`, or speaks version 2.
- **Installing agents from the ACP registry**
  (`cdn.agentclientprotocol.com/registry/v1/latest/registry.json`: id,
  icon, and per-platform binaries with SHA-256 or an `npx`/`uvx` package).
  It would let the chat offer "Install" in one click. Left for later. It
  means downloading and running programs, and choosing whose binaries to
  trust. The first slice finds what the user installed, and links to each
  agent's own install page.
- **Serving the tools over the ACP connection itself** (MCP-over-ACP, an
  unstable draft: `{"type":"acp"}` in `mcpServers`, then `mcp/message`
  requests on the same pipe). There would be no `navi mcp` subprocess and
  no token. Only the Claude and Codex adapters implement it, opencode says
  it won't, and it targets MCP 2026-07-28 alone. Revisit once it is stable.

## How the browser's tools reach the agent

As before, the tools reach the agent only as MCP:

- **Claude Code:** `--mcp-config <profile>/chat-mcp-<id>.json` names
  `navi mcp`, and the token is in Claude Code's environment, which the
  server inherits.
- **ACP agents:** the same server goes in `session/new`'s `mcpServers`,
  and the token goes in its `env` on the agent's stdin. It is also in the
  agent's own environment, for an agent that drops the `env` it is given.

The relay, its hello with the token, `ask_user`, the chat's own window and
"no Claude is using the browser bar" (ADR 0002) are unchanged, and work the
same for every agent. The token is never among the arguments. The seam's
test `no_agent_is_given_the_token_among_its_arguments` checks this for
every agent.

## What an ACP agent can do that the chat's Claude Code can't

Claude Code is started with no tool of its own and none of the user's MCP
servers. ACP has no such switches. The other agents come with their own
tools: shell, file edits in the mods folder, web fetch. They also load the
MCP servers in the user's own config. What keeps that in check:

- Their tools ask through `session/request_permission`, so the user sees
  each one in the chat with Allow and Deny. An agent the user set to run
  everything without asking (`--yolo` in its own config) will not ask.
- The agent runs in the mods folder, not in a project.
- The chat gives it no file system or terminal of the browser's.
- Only `navi mcp`, with the token, acts in the browser. The browser's
  rules on private tabs, its own pages, passwords and cookies hold for
  every agent.

The browser's own tools also ask through `request_permission`, where Claude
Code ran them with `--allowedTools mcp__navi__*`. The answer is **Always
allow**, offered on the card. The browser doesn't allow them by itself: it
can only tell an MCP call from a shell command by the title the agent
gives, and that is not reliable enough to decide on. It uses the title
only to label the step (`read_page (navi MCP Server)` reads "Read the
page"). A shell command whose title merely contains a tool's name is
labelled as it was written. Cursor's ACP once ignored `mcpServers` from
`session/new`. Cursor's staff say it was fixed in 2026. If an agent still
ignores it, the chat answers without the browser's tools, which needs
checking with each agent once someone can sign in.

## What changes for users

- **Settings → Claude and AI tools → Chat agent** lists every agent known,
  marked "(not installed)" when it isn't found. **Automatic** is the
  default: Claude Code first, then the others in the table's order.
  Someone who has Claude Code sees no change.
- A chosen agent that isn't installed is never replaced by another. Its
  data goes where the user said, or nowhere. The row, and the chat's empty
  state, give that agent's setup steps (install it, then sign in once in a
  terminal) and an **Install** link to its page.
- The chat's header names the agent ("Claude Code", "Cursor") in a menu
  that picks another: it takes over at the next conversation, or at once
  when none has started. Its questions name it too ("Cursor asks to use a
  tool"). With the API key it says
  "Claude".
- **Always allow** appears on a question from an ACP agent that offers it.
- The API key, its model and the saved prompts don't change. The helpers
  (tab titles, download names, summaries) still ask Claude alone: through
  Claude Code when it is installed, whichever agent the chat runs, or
  through the key. They don't use other agents.

## Migration

There is nothing to migrate in a profile. `chat_agent` is new and absent,
which means Automatic, which means Claude Code where it is installed, as
before. In the code:

- `chat::claude_code` moved to `chat::agents::claude_code`. Its process
  became `agents::process` (`Runner`, `Process`, `Launch`), and its reading
  became `StreamJson`, a `Protocol`. `chat::stream` (Claude Code's lines)
  is unchanged.
- `chat::agents` is the seam:
  - `AgentKind`: the table above, with finding, launching, setup steps and
    the sign-in sentence.
  - `Protocol`: sans-IO. It says which lines to write and reads lines into
    `Said` and questions.
  - `Session`: a protocol and a process, started by a `Runner`. The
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
   Claude Code runs with `--no-session-persistence`, and ACP's
   `session/list`, `session/load` and `session/resume` (Cursor offers
   `list`) are unused.
2. **Retry and edit.** A failed or stopped turn offers nothing: the user
   types the message again. A sent message can't be edited and sent
   again, and an answer can't be asked for again.
3. **Errors.** "Claude Code stopped" hides why, because what the program
   wrote on stderr goes to the log only. A retry under way
   (`Said::Retrying`) is not shown, so a turn looks stuck. Nothing tells
   the user they are offline. Failures have no **Show details**.
4. **Onboarding.** Sign-in is found out on the first message, by a failed
   turn. ACP's `auth/status`, or a `claude auth status`, could check it
   when the panel opens. There is no "check the connection" in Settings.
5. **Permissions.** Only Allow and Deny (and Always for ACP). There is no
   "for this site" or "for this conversation" on `ask_user`. The card
   shows a tool's input as raw JSON, cut at 400 characters. An ACP
   agent's own tools can't be turned off, only refused one by one.
6. **What goes with a message.** Only the text of whole pages (read as the
   tools read them, cut at 30,000 characters). There is no screenshot of
   the page, no selection only, no file or picture dropped in, and no
   paste of an image. ACP's `resource` and `image` blocks (Cursor:
   `image: true`) would carry them.
7. **What the agent shows.** Its thinking, its plan (`plan`), its usage
   and cost (logged only), its slash commands
   (`available_commands_update`) and its modes and models (ACP config
   options; `NAVI_CHAT_MODEL` for Claude Code) are not shown or offered. A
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

- Should Claude Code move to ACP too (`claude-agent-acp`), for one code
  path, at the cost of Node or a bundled CLI, and with the billing
  question above open?
- Should the chat install agents itself from the ACP registry, or keep
  linking to their pages?
- Should the browser's own tools be allowed without asking for ACP agents,
  as they are for Claude Code? That needs a way to know a call is
  `navi`'s that doesn't rest on the agent's title, such as MCP-over-ACP,
  where the browser itself serves the call.
- Should the helpers follow the chat's agent (a one-shot ACP session per
  question), or stay on Claude?

## Consequences

- Each agent loads its user's own memory files, rules and MCP servers into
  the chat, as Claude Code's `CLAUDE.md` did. That is more than Claude
  Code's `--strict-mcp-config` lets in.
- An agent that is the user's own sends what they write, and the pages
  they share, to that agent's maker, under the user's terms with them. The
  Settings row says so.
- `chat::agents::acp` follows ACP version 1. A newer agent that answers
  another version is refused with a sentence. Version 2 will be a new
  reader behind the same seam.
- Every agent is one process per open conversation, as in ADR 0002, plus
  Node for those installed through npm.
