# The ACP we speak

ACP **protocol version 1** (the stable one; Zed 1.26 sends `protocolVersion: 1` and its minimum is
V1). This file is the spec for the implementation in `crates/acp/src/acp/`: exact JSON, and how
each message maps onto our gateway. Source: agentclientprotocol.com (schema page, 2026-11-10),
checked against Zed's client.

When something here disagrees with what Zed actually sends, **Zed wins**: capture the real traffic
(Zed: command palette → `dev: open acp logs`, see [ZED.md](ZED.md)) and fix this file in the same
commit.

## 1. Framing and JSON-RPC

- Transport: the agent's **stdin** (client → agent) and **stdout** (agent → client), UTF-8.
- **One JSON-RPC message per line**, terminated by `\n`. A message must not contain a raw newline:
  serialize with `serde_json::to_string` (compact; newlines inside strings are escaped as `\n`).
  Accept `\r\n` on input (trim the `\r`).
- **stderr** is free-form logging; Zed shows it in its log. Never write anything but protocol
  lines to stdout (README decision D6).
- Messages:
  - Request: `{"jsonrpc":"2.0","id":<number|string>,"method":"…","params":{…}}` → must be answered
    with exactly one response with the same `id`.
  - Response: `{"jsonrpc":"2.0","id":…,"result":…}` or `{"jsonrpc":"2.0","id":…,"error":{"code":…,"message":"…","data":…}}`.
  - Notification: `{"jsonrpc":"2.0","method":"…","params":{…}}` (no `id`, no answer).
- **Both sides send requests.** Our outgoing request ids are our own counter (use numbers starting
  at 1; the client's ids are a separate namespace). A line with `id` and `result`/`error` but no
  `method` is a response to *our* request.
- Field names are **camelCase**; enum values (discriminators like `sessionUpdate`, `kind`,
  `status`, `stopReason`) are **snake_case**.
- Unknown fields must be ignored. Every params/result object may carry `_meta` (ignore it on
  input; we never need to send it).
- Paths are absolute; lines are 1-based.

Error codes:

| Code | When we use it |
|---|---|
| -32700 | A line that isn't JSON (answer with `id: null`, keep reading) |
| -32600 | JSON that isn't a JSON-RPC message |
| -32601 | A method we don't serve (logged once per method under target `athena_acp::missing`) |
| -32602 | Missing/invalid params (e.g. no `sessionId`, unknown session) |
| -32603 | Internal error; also a turn that failed (message = the error, written for a human) |
| -32000 | Authentication required (we never require auth; not used) |
| -32002 | Resource not found (a `session/load` of an unknown id) |
| -32800 | Request cancelled (`$/cancel_request`, not needed in v1) |

## 2. Methods we serve (client → agent)

### `initialize` (request)

Client sends (Zed, abridged):
```json
{"jsonrpc":"2.0","id":0,"method":"initialize","params":{
  "protocolVersion":1,
  "clientCapabilities":{"fs":{"readTextFile":true,"writeTextFile":true},"terminal":true,
    "auth":{"terminal":true},"elicitation":{"form":{},"url":{}},
    "_meta":{"terminal_output":true,"terminal-auth":true}},
  "clientInfo":{"name":"zed","title":"Zed","version":"1.26.2"}}}
```
We answer:
```json
{"jsonrpc":"2.0","id":0,"result":{
  "protocolVersion":1,
  "agentCapabilities":{
    "loadSession":true,
    "promptCapabilities":{"image":true,"audio":false,"embeddedContext":true},
    "mcpCapabilities":{"http":false,"sse":false},
    "sessionCapabilities":{"list":{},"close":{},"resume":{}}
  },
  "agentInfo":{"name":"athena","title":"Athena","version":"<CARGO_PKG_VERSION>"},
  "authMethods":[]}}
```
- Always answer `protocolVersion: 1`. If the client asks for a lower version than 1, still
  answer 1 (the client decides whether to disconnect).
- Remember from the request: `clientCapabilities.elicitation.form` present (→ clarify uses forms,
  §4.2) and `clientInfo.name` (log it).
- Advertise only what is served: a capability advertised but not served breaks the editor.

### `session/new` (request)

```json
{"method":"session/new","params":{"cwd":"C:\\Users\\alexandros\\repos\\proj","mcpServers":[]}}
```
→ gateway `session.create {"cwd": <cwd>}` (provider and model: the desktop app's default). Answer:
```json
{"result":{"sessionId":"<our session id>",
  "modes":{"currentModeId":"auto","availableModes":[…]},
  "configOptions":[…]}}
```
- ACP `sessionId` **is** our store's session id (no mapping table).
- `mcpServers`: log their names at info and ignore (README "left out").
- No provider/model configured → error -32603, message:
  `"Athena has no model set up. Open the Athena desktop app, go to Settings ▸ Providers, add one, then start a new thread."`
- After answering, send `available_commands_update`.

### `session/load` (request; needs `loadSession: true`)

```json
{"method":"session/load","params":{"sessionId":"…","cwd":"C:\\…","mcpServers":[]}}
```
1. gateway `session.resume {"session_id": …}` (also subscribes our outbox to the session).
   Unknown id → error -32002 `"Session not found: <id>"`.
2. **Before answering**, replay the whole transcript as `session/update` notifications (§3,
   [history](#history-replay)). Zed registers the thread before awaiting the response and expects
   the replay inside the request's lifetime.
3. Answer `{"result":{"modes":…,"configOptions":…}}`.
- The `cwd` may differ from the stored one (the user opened the thread in another folder): keep the
  stored cwd and log the difference (the frozen system prompt names the folder).
- `session/resume` (`sessionCapabilities.resume`) is the same without the replay; `session/close`
  ends the session's turn, and deletes the thread if this connection made it and it is still empty.

### `session/list` (request; needs `sessionCapabilities.list: {}`)

```json
{"method":"session/list","params":{"cwd":"C:\\…","cursor":null}}
```
```json
{"result":{"sessions":[{"sessionId":"…","cwd":"C:/…","title":"…","updatedAt":"2026-11-10T09:30:00Z"}],
           "nextCursor":"<last sessionId of this page>"}}
```
- Source: `runtime.store().list_sessions(…)` (in `spawn_blocking`), newest first, archived ones
  left out (`archive.rs`).
- `cwd` filter: compare normalized (both to forward slashes, trailing slash trimmed,
  case-insensitive — Windows paths). Our store keeps `/` separators.
- Paging: page size 50; the cursor is the last
  `sessionId` of the previous page; an unknown cursor gives an empty page; `nextCursor` only when
  more remain.
- `updatedAt`: ISO 8601 UTC from the record's `updated_at` (ms since epoch).

### `session/prompt` (request)

```json
{"method":"session/prompt","params":{"sessionId":"…","prompt":[
  {"type":"text","text":"Fix the failing test"},
  {"type":"resource_link","uri":"file:///C:/Users/…/src/lib.rs","name":"lib.rs"},
  {"type":"resource","resource":{"uri":"file:///C:/…/a.rs","text":"fn main(){}","mimeType":"text/x-rust"}},
  {"type":"image","data":"<base64>","mimeType":"image/png"}]}}
```
1. Build the text and images ([prompt blocks](#prompt-blocks)).
2. If the text starts with `/` and the prompt is text-only → slash command path (§6).
3. Otherwise gateway `prompt.submit {"session_id", "text", "submission_id": <new uuid>}`
   (images first: `image.attach_bytes`, see `crates/acp/src/gateway/attachments.rs` for its params).
4. Stream every gateway event of this session as updates (§3) until `message.complete`.
5. Answer `{"result":{"stopReason": …}}`:

| `message.complete` `status` | Answer |
|---|---|
| `complete` | `{"stopReason":"end_turn"}` |
| `interrupted` | `{"stopReason":"cancelled"}` |
| `error` | error -32603 with `message` = the payload's `error` (after flushing open tool calls as `failed`) |

- Only one prompt per session at a time. If a prompt arrives while one is running (Zed cancels
  first, but don't rely on it), wait until the running one has answered, then submit.
- Every agent message chunk of one reply carries the same `messageId` (a uuid made per reply);
  a new reply after tool calls gets a new one.

### `session/cancel` (notification)

```json
{"method":"session/cancel","params":{"sessionId":"…"}}
```
→ gateway `session.interrupt {"session_id"}`. No answer (it's a notification). The running
`session/prompt` then ends with `stopReason: "cancelled"`. Any of our permission requests still
open for that session will be answered by the client with `{"outcome":"cancelled"}` → answer the
gateway with `deny` / skip (§4).

### `session/set_mode` (request) and `session/set_config_option` (request)

See §5.

### Anything else

-32601. Liveness probes some clients send (`ping`, `health`, `healthcheck`) also get -32601
(clients treat that as "alive"); they are not logged as missing.

## 3. `session/update` notifications we send (agent → client)

Envelope: `{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"…","update":{"sessionUpdate":"<kind>", …}}}`

| `sessionUpdate` | Fields | Sent when |
|---|---|---|
| `agent_message_chunk` | `content: {type:"text", text}`, `messageId` | `message.delta` |
| `agent_thought_chunk` | `content: {type:"text", text}`, `messageId` | `reasoning.delta` |
| `user_message_chunk` | `content`, `messageId` | history replay only |
| `tool_call` | `toolCallId`, `title`, `kind`, `status`, `rawInput`, `locations`, `content` | `tool.start` |
| `tool_call_update` | `toolCallId` + changed fields (`status`, `content`, `rawOutput`, `title`, `locations`) | `tool.complete`; turn end for still-open calls; permission outcome |
| `plan` | `entries: [{content, priority, status}]` (whole plan each time) | `tool.complete` of `todo_list` |
| `available_commands_update` | `availableCommands: [{name, description, input?: {hint}}]` | after new/load |
| `session_info_update` | `title?`, `updatedAt?` | `session.info` with a new title |
| `usage_update` | `used`, `size` (tokens), `cost?` | after each turn |
| `current_mode_update` | `currentModeId` | mode changed by us |
| `config_option_update` | `configOptions` | model/effort changed by us |

Enums: **ToolKind** `read | edit | delete | move | search | execute | think | fetch | switch_mode | other`;
**ToolCallStatus** `pending | in_progress | completed | failed`;
**PlanEntryStatus** `pending | in_progress | completed`; **PlanEntryPriority** `high | medium | low`.

**ToolCallContent** (array items in `content`):
- `{"type":"content","content":{"type":"text","text":"…"}}`
- `{"type":"diff","path":"C:\\abs\\file.rs","oldText":"…" | null,"newText":"…"}` (`oldText` null = new file)
- `{"type":"terminal","terminalId":"…"}` — not used (D4).

**ToolCallLocation**: `{"path":"C:\\abs\\file.rs","line":12}` (`line` optional).

### Gateway event → ACP update (translate.rs)

The gateway's events are frames on our Outbox:
`{"jsonrpc":"2.0","method":"event","params":{"type":"<event>","session_id":"…","payload":{…}}}`.
Ignore frames whose `method` isn't `event`. Payload shapes: `crates/acp/src/transcript.rs`
(`TurnStream::agent_event`) and `crates/acp/src/gateway/turn.rs` `submit`; verify each against the code before relying on it.

| Gateway event | Payload (ours) | ACP |
|---|---|---|
| `message.start` | — | start a new `messageId` for the reply |
| `message.delta` | `{text}` | `agent_message_chunk` (skip empty text) |
| `reasoning.delta` | `{text}` | `agent_thought_chunk` |
| `tool.start` | `{tool_id, name, args}` | close the current `messageId` (next text is a new message); `tool_call` with `toolCallId = tool_id`, `status: "in_progress"`, title/kind/locations/rawInput from §3.1; for `write_file`/`patch` also the diff's old text (§3.2) |
| `tool.complete` | `{tool_id, name, result, result_text}` | `tool_call_update` `status: completed` or `failed` (§3.1), `content`, `rawOutput: result`; for `todo_list` also a `plan` |
| `approval.request` | `{prompt_id, command, description, choices, kind, execution_generation}`, and `asker: {subagent_id, who, label}` when a subagent asks | `session/request_permission` (§4.1), on its own task |
| `clarify.request` | `{prompt_id, question, choices, multi_select, …}`, `asker` as above | `elicitation/create` or a permission card (§4.2) |
| `approval.settled` / `clarify.settled` (if we ever emit them) | `{prompt_id}` | abort our pending card task for that prompt |
| `status.update` | `{kind: compacting/compacted, text}` | `agent_thought_chunk` with the text (Zed has no status line) |
| `session.info` | session info incl. title | `session_info_update` when the title changed |
| `message.complete` | `{text, status, error, usage, persisted_turn}` | close open tool calls (`failed`), `usage_update`, then answer the prompt (§2) |
| `subagent.start` / `subagent.tool` / `subagent.complete` | — | lines on the card of the open `delegate_task` call (`▸ Subagent: goal`, `· tool preview`) |
| `tool.progress` | — | live output lines on the call's card |
| `background.complete`, `btw.complete`, others | — | ignored. What background work came to (CP11.25) is told to the agent at its next step or with the next prompt; ACP has no turn the client did not ask for, so nothing wakes it |

### 3.1 Tool calls (tools.rs)

Kinds (`kind` in `crates/acp/src/acp/tools.rs`, with **our** tool names; unknown → `other`):

| Kind | Our tools |
|---|---|
| `read` | `read_file`, `skill_view`, `skills_list`, `vision_analyze`, `video_analyze` |
| `edit` | `write_file`, `patch`, `skill_manage` |
| `search` | `search_files`, `session_search` |
| `execute` | `terminal`, `run_script`, `process_manage` (Zed draws an execute card as a command; one with text instead of a terminal can't be expanded) |
| `fetch` | `web_search`, `web_extract` |
| `think` | — |
| `other` | `delegate_task` (its log and result must be expandable), `todo_list`, `memory`, `clarify`, everything else (MCP tools) |

Titles (`title` in `tools.rs`; keep them short, the editor shows them as the card header):
- `terminal`: the command (first line, max 80 chars), e.g. `cargo test -p foo`
- `read_file`: `Read <path>` (+ ` (lines a–b)` when offset/limit given)
- `write_file`: `Write <path>`; `patch`: `Edit <path>`
- `search_files`: `Search "<pattern>"` (+ ` in <path>`)
- `web_search`: `Web search "<query>"`; `web_extract`: `Fetch <url>`
- `delegate_task`: `Delegate: <first task's goal, max 60 chars>` (+ ` (+N more)`); the call is `tasks: [{goal, context}]`
- anything else: the tool name with `_` → space.

Locations (`locations` in `tools.rs`): from args keys `path` / `file_path` / `file` (resolved
against the session cwd when relative, made absolute with `\` separators), with `line` /
`offset` when present.

Status on complete: `failed` when the result says so (`failed` in `tools.rs`: the result
JSON has `"error"` or `"success": false`, or the text starts with `Error`); else `completed`.

Content on complete (`complete_content` in `tools.rs`):
- `write_file` / `patch`: the `diff` item (§3.2) and nothing else on success.
- `todo_list`: a short text summary; the plan goes in its own `plan` update.
- everything else: one text item with the result text, truncated to 5000 chars with
  `… (truncated)`; for `terminal` wrap it in a ```` ``` ```` fence.

### 3.2 Diffs for file edits

Zed renders a `diff` item as a reviewable diff. To build one we need the file before and after:
- On `tool.start` of `write_file` / `patch`: read the target file (in `spawn_blocking`, max 1 MB,
  `None` if missing or binary) and keep it in the turn state under `tool_id`.
- On `tool.complete` (success): read the file again → `{"type":"diff","path":abs,"oldText":before,"newText":after}`.
- `patch` with several files (check the tool's args schema): one diff item per file.
This is done by the ACP layer, not inside the edit tool.

### 3.3 Plan from the todo list

`todo_list` results hold the full list (`crates/tools/src/todo.rs` has the JSON). Map each
item: `content` → `content` (prefix `[cancelled] ` for cancelled ones), status `pending` →
`pending`, `in_progress` → `in_progress`, `completed`/`cancelled` → `completed`; priority
`medium`. Send the whole list (`plan_from_todo` in `tools.rs`).

### History replay

For `session/load`, from `session.resume`'s `messages` (rows built by `crates/acp/src/transcript.rs`):

| Row | Updates |
|---|---|
| `role: user` | `user_message_chunk` with the text |
| `role: assistant` | `agent_thought_chunk` with its reasoning if any, then `agent_message_chunk` with the text (new `messageId` per row) |
| `role: tool` | `tool_call` (`status: completed`, title/kind/locations/rawInput from name+args) then `tool_call_update` with the result content (no diffs: we don't have the old text) |

Skip empty texts. A failed row must not fail the load (log and continue).

### Prompt blocks

(`crates/acp/src/acp/prompt.rs`.) Text parts are joined with blank lines:

| Block | Becomes |
|---|---|
| `text` | its text |
| `resource_link` with a `file://` uri | `@file:<absolute path>` on its own line (our `crates/tools/src/references.rs` expands it, like the composer's `@` mentions); other schemes: `[<name>](<uri>)` |
| `resource` with `text` | ```` <name or path>:\n```<lang>\n<text>\n``` ```` (fenced, so the model sees the editor's unsaved content) |
| `resource` with `blob` | `[attached <name>: binary, not included]` |
| `image` | decoded bytes → `image.attach_bytes` before `prompt.submit` |
| `audio` | not advertised; ignore with a log line |

`file://` URIs on Windows: `file:///C:/Users/x/a.rs` → `C:\Users\x\a.rs` (percent-decode; drop the
leading `/` before a drive letter). Use the `url` crate (already in Cargo.lock): `Url::to_file_path`.

## 4. Requests we send (agent → client)

A subagent's requests (`asker`) go out the same way, on the parent's session: the title starts with
"Subagent 2: ", the text with "Subagent 2 · its task wants to run this:"; a question with "Subagent 2 ·
its task asks:". Several may be open at once, each a request of its own.

### 4.1 Approvals → `session/request_permission`

```json
{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{
  "sessionId":"…",
  "toolCall":{"toolCallId":"perm-<prompt_id>","title":"<description>: <command>","kind":"execute",
              "status":"pending","content":[{"type":"content","content":{"type":"text","text":"<description>\n$ <command>"}}],
              "rawInput":{"command":"…","description":"…"}},
  "options":[
    {"optionId":"allow_once","name":"Allow once","kind":"allow_once"},
    {"optionId":"allow_session","name":"Allow for session","kind":"allow_always"},
    {"optionId":"allow_always","name":"Allow always","kind":"allow_always"},
    {"optionId":"deny","name":"Deny","kind":"reject_once"}]}}
```
Client answers `{"result":{"outcome":{"outcome":"selected","optionId":"allow_once"}}}` or
`{"result":{"outcome":{"outcome":"cancelled"}}}`.

| Outcome | gateway `approval.respond {"prompt_id", "choice"}` |
|---|---|
| selected `allow_once` | `once` |
| selected `allow_session` | `session` |
| selected `allow_always` | `always` |
| selected `deny`, unknown option, `cancelled`, an error response, or the client went away | `deny` |

Offer only the choices the payload's `choices` lists (ours: `APPROVAL_CHOICES`, re-exported by `crates/acp/src/hub.rs`).
After the answer, send `tool_call_update {toolCallId: "perm-<prompt_id>", status: completed|failed}`
so the card doesn't stay pending.
Don't time out on our side: the runtime's own approval timeout applies.

### 4.2 Clarify questions

If the client advertised `clientCapabilities.elicitation.form`, ask with `elicitation/create`:
```json
{"method":"elicitation/create","params":{"sessionId":"…","mode":"form","message":"<question>",
  "requestedSchema":{"type":"object","properties":{"answer":{"type":"string","enum":["a","b"]}},"required":["answer"]}}}
```
(no `enum` for a free question; `{"type":"array","items":{…enum…}}` for multi-select). Response
`{"action":"accept","content":{"answer":…}}` → that answer (an array joined with `, `, which
`crates/acp/src/hub.rs` splits again); `decline`/`cancel` → `""` (skip).

Otherwise (or if `elicitation/create` returns an error), a permission card: one option per choice
(`optionId: "choice-<i>"`, kind `allow_once`, name = the choice) plus `{"optionId":"skip","name":"Skip","kind":"reject_once"}`;
a free-text question without choices can only be skipped this way (say so in the card text:
`"Answer in your next message."`). Then gateway `clarify.respond {"prompt_id","answer"}`.

> Elicitation is newer than the rest of v1. If Zed 1.26 rejects or ignores `elicitation/create`,
> drop to the permission card for every client and note it here.

## 5. Modes and config options

Modes (the session's approval modes, `crates/acp/src/acp/controls.rs`; the first is `auto`, a new
thread starts in Settings' `approvals.mode`: `auto` by default since v0.5.2, else the one it names
(`manual`, `accept_edits`, `plan`, `yolo`); t3code's in `manual`):
```json
"modes":{"currentModeId":"auto","availableModes":[
  {"id":"auto","name":"Auto","description":"…"},{"id":"manual",…},{"id":"accept_edits",…},
  {"id":"plan",…},{"id":"yolo",…}]}
// also as configOptions {"id":"mode","category":"mode"}: Zed ignores `modes` when it gets those
```
`session/set_mode {sessionId, modeId}` sets the session's approval mode in the runtime
(`set_approval_mode`); answer `{}`; unknown mode → -32602.

Config options (Zed renders `category: "model"` as its model picker, `thought_level` as effort):
```json
"configOptions":[
  {"id":"model","name":"Model","category":"model","type":"select","currentValue":"<provider>/<model>",
   "options":[{"value":"<provider>/<model>","name":"<model>","description":"<provider name>"}]},
  {"id":"effort","name":"Reasoning effort","category":"thought_level","type":"select","currentValue":"medium",
   "options":[{"value":"off","name":"Off"},{"value":"minimal","name":"Minimal"},{"value":"low","name":"Low"},
              {"value":"medium","name":"Medium"},{"value":"high","name":"High"},{"value":"xhigh","name":"Extra High"},
              {"value":"max","name":"Max"},{"value":"ultra","name":"Ultra"}]},
  {"id":"mode","name":"Mode","category":"mode","type":"select",…}]
```
- Model list: gateway `model.options {"session_id"}`. The provider's list can take seconds, so
  `session/new` answers at once with the cached list (kept in `<data>\acp-model-options.json`)
  and a `config_option_update` follows when the fresh one arrives. Value format
  `<provider id>/<model id>` can be ambiguous when a model id contains `/` (OpenRouter): split at
  the **first** `/` only; provider ids never contain `/`.
- `session/set_config_option {sessionId, configId:"model", value}` → gateway `config.set` for the
  session's model (`crates/acp/src/gateway/settings.rs`); answer with the full `configOptions`
  again. `configId: "effort"` → the same call for the effort (`off` is sent as `none`). An option
  or value we never offered → -32602.
- Switching model rebuilds the frozen system prompt: it applies from the next turn (ground rule
  8); a pick during a turn is deferred by the gateway.

## 6. Slash commands

- After `session/new` / `session/load`: gateway `commands.catalog` → `available_commands_update`
  with `{name (without "/"), description, input: {hint}}` for each command that takes arguments.
  Commands the gateway runs but its catalog doesn't list are added from `GATEWAY_COMMANDS` in
  `crates/acp/src/acp/controls.rs` (`/status`, `/usage`, `/undo`, `/retry`, `/context`, `/insights`,
  `/diff`, `/tools`, `/memory`, `/refine`): the editor refuses a command that isn't listed.
- A text-only prompt starting with `/`: gateway `slash.exec {"session_id","command": <text without "/">}`
  (check the arm for the exact params). If it answers with output text, send it as one
  `agent_message_chunk` and end with `end_turn`. If the command started a turn (e.g. `/plan`,
  `/review`), the events stream as for a prompt: wait for `message.complete` the same way.
