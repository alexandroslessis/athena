# Testing ACP

Four layers, in order of preference. The first two run in `cargo test -p athena-acp` and are the
gate for every commit; the probe is for debugging; the editor is the user's check.

| Layer | Where | Catches |
|---|---|---|
| 1. Unit tests | `#[cfg(test)]` in `crates/acp/src/acp/` (`rpc.rs`, `translate.rs`, `tools.rs`, `prompt.rs`, `history.rs`, `permissions.rs`, `controls.rs`) and in `hub.rs`, `transcript.rs`, `commands.rs`, `attachments.rs`, `gateway/rpc.rs`, `gateway/tests.rs` | Wrong shapes, wrong mappings, edge cases (Windows paths, empty text, unknown tools) |
| 2. Black-box protocol tests | `crates/acp/tests/acp.rs` | The whole path: stdio framing, server, gateway, runtime, scripted model, events, updates |
| 3. Probe script | `scripts/acp/acp-probe.mjs` | Seeing the raw traffic; trying a real model; checking the release exe |
| 4. Zed and t3code | the checklists in [ZED.md](ZED.md) and [T3CODE.md](T3CODE.md) | What only the real editors show |

Build and run (from the repo root, PowerShell):
```powershell
$env:CARGO_TARGET_DIR = "target/claude"
cargo test -p athena-acp --lib              # the unit and module tests
cargo test -p athena-acp --test acp         # the black-box tests (Cargo builds athena-acp.exe first)
cargo test -p athena-acp                    # both
```
Test folders are made with `athena_testdir::tempdir()` (see [docs/TESTING.md](../TESTING.md)).

## 1. Unit tests

Pure functions, plain inputs, assertions on `serde_json::Value`, tests named as sentences. What
the modules cover:

- **`acp/rpc.rs`:** request, notification and response parsing; ids as numbers and strings; a
  `\r\n` line ending; invalid JSON is -32700; a request gets *its* response.
- **`acp/translate.rs`:** gateway frames as `json!` literals in, `Action`s out: deltas become
  chunks in order; one `messageId` per reply and a new one after a tool call; `tool.start` and
  `tool.complete` paired by `tool_id`; open calls failed at the end; `complete`, `interrupted`,
  `error`; subagent lines on the delegate card; the context meter.
- **`acp/tools.rs`:** a kind for every tool, titles, absolute locations (`C:\x`, `C:/x`, a
  relative path against the cwd), failure detection, truncation, diffs from patches, the plan from
  a todo list.
- **`acp/prompt.rs`:** each block type; a `file:///C:/Users/a%20b/x.rs` link as a Windows path;
  text joining.
- **`acp/history.rs`:** a stored conversation as the replay updates for `session/load`.
- **`acp/permissions.rs`:** options built from `choices`; every outcome to the right gateway
  answer, including `cancelled` and an unknown `optionId` as `deny`; clarify forms and cards.
- **`acp/controls.rs`:** the mode list and ids, the model picker from `model.options`, the effort
  list and the `off` / `none` mapping.
- **`hub.rs`, `transcript.rs`, `commands.rs`, `attachments.rs`, `gateway/`:** the core's events as
  frames, stored rows as replayable rows, the slash catalog, image attachments, the gateway's
  JSON-RPC answers.

When a test needs a wire frame, copy a real one (the log at debug level shows them,
`RUST_LOG=info,athena_acp::acp=debug`); don't invent payload fields.

## 2. Black-box protocol tests (`crates/acp/tests/acp.rs`)

`athena-acp` has a library and a binary; Cargo builds the exe for integration tests and gives its
path in `env!("CARGO_BIN_EXE_athena-acp")`. The tests spawn it and talk to it over pipes exactly
like Zed does. (Python analogy: a pytest that runs the CLI with `subprocess.Popen` and speaks to
its stdin and stdout.)

The harness is in the same file:

- **A scripted model** (`Model`, on wiremock): an OpenAI-compatible server that answers
  chat-completion requests from a list of scripted replies (`text_reply`, `thinking_reply`,
  `tool_reply` build the streamed bodies), optionally after a delay, and records every request
  (`model.requests()`) so a test can assert what the model was sent.
- **`Agent`:** one exe process per test. Its data folder (`ATHENA_HOME`) and its working folder
  are fresh test folders; the data folder gets a `config.json` that points the `mock` provider at
  the scripted model (background review and checkpoints off). `RUST_LOG` is
  `info,athena_acp::acp=debug`. It reads the exe's stdout on a task and keeps every line it saw,
  and its helpers (`initialize`, `new_session`, `with_session`, `request`, `prompt`, `notify`,
  `agent_request` for a request the agent sends such as `session/request_permission`, `reply`,
  `updates` and `reply_text` for what streamed) all wait under a timeout (`WAIT`), so a hang fails
  the test with what was seen instead of blocking forever. `Agent::sharing` starts a second
  process on the same data folder; `start_without_a_model` and `start_profile` vary the setup.
- **Cleanup:** dropping an `Agent` kills the process tree (`taskkill`), so the test folders can
  be removed.
- **Never the user's data:** `ATHENA_HOME` is always set to a test folder.

What the tests cover (names are sentences; `grep "async fn" crates/acp/tests/acp.rs` lists them):
the handshake, unknown methods and bad lines; streaming, thinking and message ids; cancel; errors
and the no-model message; independent sessions; tool calls, diffs, patches, failures and the plan;
permission cards (allow, deny, cancel); questions as forms or cards; the stdout rule
(`the_stdout_rule_holds_through_a_whole_tool_turn`: every stdout line is JSON); load, resume,
list, close, titles and the context meter; slash commands, linked files, unsaved buffers and
images; the model, effort and mode pickers and each mode's behaviour (manual, accept edits, plan,
yolo); `/undo` and `/retry`; the refusal while another process runs a turn on the thread; two
agent processes sharing threads; subagent progress; a panicking handler; t3code's policy mode.

Patterns the tests use:

- **Cancel:** script a reply the model delays, send `session/prompt` without awaiting, wait for
  the first update, send `session/cancel`, expect `stopReason: "cancelled"` soon.
- **Permission:** script a `tool_reply` for a command the approval patterns flag, send the
  prompt, take the `session/request_permission` request with `agent_request`, reply with the
  chosen outcome, await the prompt, assert on the file system and on what the model was sent next.

## 3. The probe (`scripts/acp/acp-probe.mjs`)

For seeing what goes over the wire, and for runs against a real model. Node is not on `PATH`:

```powershell
tools/node/node.exe scripts/acp/acp-probe.mjs `
  --exe target/claude/debug/athena-acp.exe `
  --home target/acp-home `
  [--cwd <folder>] [--prompt "Say hello"] [--allow] [--forms]
```

- `--home` is `ATHENA_HOME`: use a folder of your own (`target/acp-home`), never the real one
  unless you mean to. Put a `config.json` in it with a provider (the mock as the tests do, or a
  real model; never write an API key into a file or print it).
- Without `--prompt` it does `initialize`, `session/new` and `session/list`, then closes stdin.
  With it, it sends the prompt and prints the answer.
- Permission and question requests are answered: denied, or allowed with `--allow`; `--forms`
  makes it advertise form support.
- Prints every line with its direction (`->` to the agent, `<-` from it) and milliseconds since
  start; stderr lines are prefixed `!`.
- Exits 1 when a stdout line isn't JSON (the stdout rule) or the agent errors out.

## 4. Zed and t3code

The real clients. Setup and checklists are in [ZED.md](ZED.md) and [T3CODE.md](T3CODE.md).

- **Don't edit the user's Zed settings** (`%APPDATA%\Zed\settings.json`) without asking; give them
  the snippet. If the user agrees to you running Zed yourself, use an isolated profile
  (`zed.exe --user-data-dir <repo>\target\zed-profile`), never their own.
- What the user reports back is best captured as **ACP logs**: Zed command palette,
  `dev: open acp logs`, shows every message both ways; ask them to copy the relevant part. Our
  side: `<data folder>\logs\acp.log` (`%APPDATA%\athena\logs\acp.log` by default).

## Before you commit

```powershell
$env:CARGO_TARGET_DIR = "target/claude"
cargo test -p athena-acp                        # includes tests/acp.rs
cargo test -p athena_runtime --test turns       # if the runtime changed
cargo build --workspace
```
All green, the editor checklist written for the user if the change shows in an editor, docs
updated.
