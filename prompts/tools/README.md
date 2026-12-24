# Tool schemas

The JSON schemas Athena sends to the model. Each says only what our implementation does, so the
model is never promised something the tool doesn't do. When a tool gains a feature, update its
schema in the same change.

**Short schemas (Phase 11 CP11.1).** `skill_manage`, `session_search`, `memory` and `delegate_task` are the exceptions: their `description` strings (top level and parameters) are shortened, because the tool list is sent with every request, and end with `Details: skill_view athena-tools-guide`. The long text lives in the bundled skill `assets/skills/autonomous-ai-agents/athena-tools-guide/SKILL.md` (a section per tool: when to use, every parameter, examples, gotchas, and the old description word for word). Rules for these four: change only `description` strings (the shape is pinned by `crates/prompts/tests/fixtures/tool_shapes.json`); anything that decides how a call must be *formed* (a required parameter, an enum, a limit, a recovery step) and every rule that keeps junk out of memory and skills (what not to store, no logs in skills, don't repeat a finished call) stays in the short text; rationale, examples and rare edge cases go in the skill; every parameter must be named in the skill (a test checks). Byte budgets are in `crates/prompts/src/tools.rs` (`SHORTENED`) and fail when exceeded. A schema that grows past its budget is a decision: raise the number and say why here. Raised: `delegate_task` from 1,400 to 1,600 bytes for `model` and `effort` of a task (CP11.23): the agent must know the form of a name and when to leave it out.

**Deferred schemas (Phase 11 CP11.2).** In the `tokens` profile only the core tools' schemas ride in a request; `session_search`, `delegate_task`, `web_search`, `web_extract`, `vision_analyze`, `process_manage` and `clarify` (list: `athena_prompts::deferred::BUILTIN`) are loaded on demand by `tool_search`, whose schema is `tool_search.json` here (not in `tool_names()`: only a deferred session has it). Nothing about these schemas changes; keep the descriptions as short as CP11.1 made them, because a load puts the whole schema into the context once. `skill_manage` is not offered to the main agent in `tokens` (the review keeps it); any description that tells the model to call it must be handled in `athena_prompts::deferred` (today: `memory`'s "via skill_manage" clause).

| Tool | What its schema says |
|---|---|
| `todo_list` | The task list. |
| `clarify` | Asks the user a question. |
| `read_file` | `paths` (several files in one call, at most 20, 160,000 characters in all, one `files` entry each with its own error) beside the single `path`. No document extraction (Office, PDF, notebooks, SQLite) yet. `limit` states no number (no `default`/`maximum`): the line limit follows the budget profile, and a schema is fixed for a session while the profile can change. |
| `write_file` | Lint covers JSON/YAML/TOML in-process and .py/.js when python/node are installed (no LSP). |
| `patch` | Fuzzy matching is exact, then whitespace/indentation/line-ending tolerant. Syntax checks as `write_file`. |
| `search_files` | `group_by_file` (matches grouped per file as `N:text` / `N-text`, merged context). Walks with the `ignore` crate; gitignore/hidden/binary behavior is stated. |
| `terminal` | No `pty`, `heartbeat`, `persist_on_release`; `notify` is boolean only (no line patterns); no automatic promotion to background above 600 s. Timeout restart behavior stated. |
| `run_script` | One PowerShell, Python (the thread's picked environment, else through uv) or bash script, run once, approved as a whole (see `crates/tools/src/script.rs`). The description tells the model what asks the user. |
| `process_manage` | No `handoff`; no cross-conversation result retention. |
| `web_search` | The keyless tier only, no backend choice yet. |
| `web_extract` | Says so rather than guessing when a page cannot be read (no browser tools). |
| `vision_analyze` | Native path only: on a model without vision the tool says so instead of using an auxiliary vision model. |
| `delegate_task` | Joined mode only (results return in the call; no background delivery, so no `action` list/steer/stop or `group`); no `output_schema` or `images` per task; flat (children never delegate); the parallel limit is not stated as a number (it follows the budget profile; the refusal names it). The configured models are not in this file: `crates/runtime/src/child_models.rs` puts "Models: ..." before the pointer, once per thread. |
| `skill_manage`, `session_search`, `memory`, `delegate_task` | Descriptions shortened to the call-forming facts plus a pointer to the `athena-tools-guide` skill, which keeps the long text. `session_search`'s `session_id` description says what the code does (alone = read the whole session; with `around_message_id` = scroll). `memory` has `tier`/`tags`/`links`/`note`. |
| `tool_search` | The `tokens` profile's loader: `names` (exact, at most 8) loads tools and returns their schemas, `query` lists matches. About 735 bytes. |
