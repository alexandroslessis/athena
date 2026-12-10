# ACP: using Athena from Zed and t3code

`athena-acp.exe` (package `athena-acp`, `crates/acp`) is Athena's agent for editors. The editor
starts it as a child process and talks the **Agent Client Protocol** to it over stdin and stdout.
It is checked by the test suite (`crates/acp/tests/acp.rs`) and, in the real editors, by the
checklists in [ZED.md](ZED.md) and [T3CODE.md](T3CODE.md). Read this folder before changing the
code, and keep it true.

| File | What it is |
|---|---|
| [README.md](README.md) | This file: what it is, the decisions, the architecture, the file layout |
| [PROTOCOL.md](PROTOCOL.md) | The parts of ACP v1 we speak, with exact JSON, and every mapping table (gateway event to ACP update, tool to kind, approval to permission) |
| [TESTING.md](TESTING.md) | How ACP is tested: unit tests, the black-box `tests/acp.rs` harness, the probe script, the editor checklists |
| [ZED.md](ZED.md) | Setting Zed up to run Athena, and debugging it there (for the user and for you) |
| [T3CODE.md](T3CODE.md) | The same for t3code, and how t3code differs from Zed |

Read [AGENTS.md](../../AGENTS.md) first if you haven't: its ground rules (copy never depend, never
block async workers, frozen store schema, leave the docs true) apply here too.

## What ACP is, in one paragraph

The **Agent Client Protocol** (agentclientprotocol.com) lets an editor ("client": Zed, t3code,
JetBrains, Neovim plugins...) drive a coding agent ("agent": us). The editor starts the agent as a
child process and they talk **JSON-RPC 2.0 over the child's stdin/stdout, one JSON object per
line**. The editor sends `initialize`, `session/new`, `session/prompt`, `session/cancel`; the agent
streams progress back as `session/update` notifications (text chunks, thoughts, tool calls, plans)
and asks the editor things with requests of its own (`session/request_permission`). Python
analogy: it is LSP for agents. C++ analogy: two processes exchanging a tagged-union message type
over a pipe.

## What the user gets

- In Zed's Agent panel: "New Athena Thread" (the name of the entry in `agent_servers`), chat with
  the Athena agent (same model, tools, memory, skills and prompts as the desktop app), see its tool
  calls with file diffs, approve dangerous commands, answer its clarify questions, see its todo
  list as Zed's plan, stop a turn, reopen past threads, pick the model, the effort and the mode.
- The sessions are the desktop app's sessions (same `sessions.db`): a thread started in an editor
  shows in the desktop app's sidebar and vice versa.
- The same agent in t3code, which speaks the same protocol ([T3CODE.md](T3CODE.md)).

## Decisions

| # | Decision | Why | Rejected alternative |
|---|---|---|---|
| D1 | **A console exe of its own:** `athena-acp.exe` runs the ACP server on stdio and never opens a window. The installer ships it next to `athena.exe`. | Editors on Windows cannot drive a GUI-subsystem program (no console, no stdio): it exits right after `initialize`. | A `--acp` flag on the GUI exe: that is what failed. |
| D2 | **ACP is a client of a trimmed gateway, in-process.** The ACP layer calls `Gateway::dispatch("session.create" / "prompt.submit" / "approval.respond" ...)` with its own `Outbox` channel and translates the gateway's events (`message.delta`, `tool.start`, `approval.request` ...) into ACP updates. The gateway (`crates/acp/src/gateway/`) is the JSON-RPC layer the old page used, trimmed to the methods the ACP server calls; it turns `athena_core`'s typed answers into that JSON. | Queueing, titles, model routing, effort, aux models, slash commands, approvals and compression notices come from the core with no duplicated turn logic. | Driving `athena_runtime::Runtime` directly: duplicates turn options, provider choice, titling and queueing, and drifts. |
| D3 | **No ACP SDK crate.** Hand-written newline-delimited JSON-RPC over stdio with `serde_json::Value` and `json!`. Exact shapes are in [PROTOCOL.md](PROTOCOL.md). | The Rust SDK (`agent-client-protocol`) changes its API every major version; the schema is small; plain JSON is easy to read, test and debug, and adds no dependency. | The SDK or its schema crate. Typed structs can replace the `json!` builders module by module if wanted. |
| D4 | **Tools run in our process, on the real filesystem**, as in the desktop app. We do not use the editor's `fs/*` or `terminal/*` client methods. | Our tools have their own guards (paths, approvals, checkpoints). | Routing reads and writes through the editor (sees unsaved buffers, but every tool would need a second code path). Possible later for `read_file` only. |
| D5 | **Separate process, shared data folder.** `athena-acp.exe` uses the same `%APPDATA%\athena` (or `ATHENA_HOME`) as the desktop app, which may be running at the same time. | Sessions, memory, skills, settings and keys are shared, which is what the user wants. SQLite is in WAL mode with a busy timeout (`crates/store/src/lib.rs`), so two processes are fine. A turn running in the other process locks its thread: the editor's prompt then fails with a message naming "another Athena window". | A private data folder: the user would have two disconnected agents. |
| D6 | **stdout is the protocol.** Logging goes to `logs\acp.log` in the data folder and to stderr, never stdout; nothing else may print to stdout. | One stray line on stdout breaks the editor's parser. `the_stdout_rule_holds_through_a_whole_tool_turn` (in `tests/acp.rs`) guards it. | - |
| D7 | **No auth methods.** `authMethods: []`. With no provider configured, `session/new` fails with a readable message telling the user to set one up in the desktop app. | Providers and keys are set up in the desktop app (Settings, Providers). | A terminal auth flow: no CLI here. |
| D8 | **Background jobs stay in the desktop app.** The gateway is built with `Gateway::new_for_acp`: it doesn't schedule the curator or the auto-archive sweep. | Two processes must not run the curator on the same skills folder at once. | - |

Things deliberately **left out**: the editor's per-session MCP servers (`mcpServers` in
`session/new` is logged and ignored: the runtime's MCP manager is global and configured in the
desktop app), audio prompts, `session/fork`, the unstable ACP v2 protocol, the ACP registry
listing, and edit-approval modes in the style of other agents (our modes are the session's approval
modes: `auto`, `manual`, `accept_edits`, `plan`, `yolo`).

## Architecture

```
Editor (client)                      athena-acp.exe  (one process, no window)
───────────────                      ───────────────────────────────────────────────────────────
                stdin  (lines)       acp::rpc  reader task --> parse --> request?  --> spawn handler
  JSON-RPC  ───────────────────────►                                   response? --> pending client
                                                                                      request (oneshot)
                stdout (lines)       acp::rpc  writer task <-- mpsc<String> <-- every outgoing message
  JSON-RPC  ◄───────────────────────
                                     acp::server::AcpServer
                                       ├─ initialize / session/new / load / resume / list / close
                                       │  prompt / cancel / set_mode / set_config_option
                                       ├─ sessions: HashMap<SessionId, Session>   (turn state)
                                       │
                                       │  Gateway::dispatch(method, params, &outbox)   (D2)
                                       ▼
                                     gateway::Gateway  (trimmed JSON-RPC layer over athena_core::Core)
                                       │   events --> Outbox (mpsc<String>, frames {"method":"event"...})
                                       ▼
                                     acp::server event pump: frame --> acp::translate --> session/update
                                       │                     approval.request --> session/request_permission
                                       ▼
                                     athena_runtime::Runtime --> agent loop --> tools --> provider
```

- One reader task, one writer task, one **event pump** task (reads the gateway Outbox), and one
  spawned task per incoming request (so a long `session/prompt` never blocks `session/cancel`).
- Incoming requests are answered when their handler finishes. `session/prompt` finishes when the
  gateway emits `message.complete` for that session.
- Outgoing requests (`session/request_permission`, `elicitation/create`) get ids from a counter;
  their responses come back on stdin and are routed to a `oneshot` by id.

## Where the code is

```
crates/acp/
  Cargo.toml            package athena-acp: lib athena_acp, bin athena-acp
  src/bin/athena-acp.rs main(): athena_acp::acp::run()
  src/lib.rs            the modules below; small helpers (Git Bash choice, log_missing)
  src/acp/
    mod.rs              run(): logging (D6), tokio runtime, Core + Gateway (D8), serve stdio
    rpc.rs              framing: line reader/writer, JSON-RPC message kinds, ids, pending requests
    server.rs           AcpServer: the method match, per-session state, the event pump
    translate.rs        gateway event -> ACP session/update(s)   (pure, unit-tested)
    tools.rs            tool name -> kind/title/locations/content, diffs   (pure)
    prompt.rs           ACP content blocks -> our prompt text + images     (pure)
    history.rs          stored transcript rows -> replay updates for session/load   (pure)
    permissions.rs      approval/clarify request -> ACP options; outcome -> gateway answer   (pure)
    controls.rs         modes, the model and effort pickers, the slash commands offered   (pure)
  src/gateway/          the trimmed JSON-RPC layer the server calls (sessions, turn, slash,
                        settings, usage, attachments, rows, rpc)
  src/hub.rs            the core's events as the frames the server pumps; approval and question bridge
  src/transcript.rs     stored messages as the rows `session/load` replays, and a turn's events
  src/commands.rs       the slash-command catalog
  src/attachments.rs    image bytes attached to a prompt
  tests/acp.rs          black-box tests: spawn the exe against a scripted OpenAI-compatible model
scripts/acp/
  acp-probe.mjs         talk to the exe like an editor and print every line (debugging)
```

[PROTOCOL.md](PROTOCOL.md) uses **our** tool names (`todo_list`, `process_manage`, ...); list them
from `crates/tools` and `crates/acp/src/acp/tools.rs` before changing a table.
