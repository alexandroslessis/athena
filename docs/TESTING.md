# Testing

Every feature ships with layers of evidence, in this order of preference: unit tests in the
module, a runtime turn test when the agent loop is involved, layout assertions and snapshot
stories for anything in the native interface, and a test over a real `Core` (or a live check
script) when a whole turn matters. Then the user gets a short checklist for what only a human can
see.

Always build into `target/claude` (`$env:CARGO_TARGET_DIR = "target/claude"`, from the repo root
or as an absolute path). The user's own build locks `target/debug`.

## 1. Unit tests (in the module)

- A `#[cfg(test)] mod tests { use super::*; … }` at the bottom of the module you changed.
- Test the plain functions the core and the views call (that's why logic lives outside the views): give
  them a `athena_testdir::tempdir()` (section 5) as the data folder or the working folder, call them, assert on the
  returned `Value` / file contents.
- Name tests as sentences describing behaviour: `a_disabled_toolset_is_not_offered`,
  `branching_keeps_tool_calls`, `credential_files_are_refused`.
- Cover: the happy path, the refusal paths (bad input, missing file, path outside the folder), and
  every decision the module doc mentions (each "unlike the obvious way, …" deserves a test).
- Git-touching tests make their own repo in a tempdir and set `user.name`/`user.email` and the
  branch name explicitly (the machine's global git config sets `init.defaultBranch=master`).
- Run: `cargo test -p <crate> <filter>` (the crate you changed).

## 2. Runtime turn tests (`crates/runtime/tests/turns.rs`)

For anything that changes what happens in a turn (tools offered, guards, delegation, steering,
compression, side questions). The harness is a `wiremock` server that plays a scripted
OpenAI-compatible model:

```rust
#[tokio::test]
async fn switched_off_tools_are_not_offered_and_refused() {   // abridged from turns.rs
    let h = harness(vec![
        tool_reply(&[("t1", "terminal", json!({"command": "echo hi"}))]),
        text_reply("I couldn't run it."),
    ])
    .await;
    h.runtime.set_disabled_tools(["terminal".to_string()]);
    let session = session_in(&h);
    let events = run_turn(&h, &session, "run echo hi").await;
    assert_eq!(finished_status(&events), TurnStatus::Completed);
    let requests = h.requests.lock().clone();
    // What the model was offered, and the tool result it saw on the next request.
    assert!(!requests[0]["tools"].to_string().contains("\"terminal\""));
    assert!(requests[1].to_string().contains("turned off by the user"));
}
```

Read the existing tests near the area you change before writing a new one; the helpers
(`session_in`, `finished_status`, `last_text`, `sent_messages`) are defined in the same file.

- `harness(replies)` → `Harness { runtime, provider, requests, data, work }`; each reply is
  consumed by one chat-completions request, in order (`text_reply`, `tool_reply`, or `sse(...)`
  with `delta(...)` chunks for odd cases). Run out of replies and the mock answers 500.
- `run_turn(&h, session, text)` returns all `RuntimeEvent`s up to `TurnFinished`.
- `h.requests` holds every request body: assert on what the model was sent (`sent_messages`,
  `request["tools"]`). `last_text(&h, session)` reads the stored reply.
- Run: `cargo test -p athena_runtime --test turns`. The harness runs `balanced` unless
  `ATHENA_TEST_PROFILE=requests|tokens` says otherwise (the whole suite passes under each; a test that
  depends on one profile's caps or prompt wording names it with `harness_profile`). The profile also
  decides the system prompt's wording (stored with the session at creation), so read a session's prompt
  through `h.runtime.store().session(id)`.
- Pre-injection tests (`s6_*`, `a_skill_is_attached_once_...`, `resuming_and_rewinding_...`) use the bundled
  `arxiv` skill (`ARXIV_ASK`) under `harness_profile(.., Requests)`; helpers `user_contents(request)` (the user
  messages of a request as text) and `system_of(request)`. The whole suite also passes under
  `ATHENA_TEST_PROFILE=requests`, where messages the index matches get a `<context>` block.
- Review scheduling tests (after the `// Phase 7 CP7.3` banner): `review_budget(profile,
  mode, idle)` / `idle_once(idle)` set a sub-second idle time on the knob directly (the config refuses
  under 3 s), `scheduled_harness` holds the `review` replies back with a delay, `wait_for` polls
  `request_count` or `h.runtime.review_schedule_status(id)`. Tests that run the evidence review by hand
  or count requests around corrections use `quiet_budget()` (`agentic`): under `balanced` two
  corrections now start an agentic review on their own. The scheduled tests wait up to 60 s: with the
  whole suite running, the first index refresh and skill git commits of a fresh data folder are slow.
  To make an agentic review fail at once, script a broken stream (`"data: {not json\n\ndata: [DONE]\n\n"`):
  a `REFUSE_400` makes it keep retrying across the following turns. An app restart is a second
  `runtime_with_budget(h.data.path(), ..)` dropped mid-review (`an_exit_mid_review_...`,
  `reviews_cut_off_twice_...`).
- Curator v2 tests (after the `// Phase 8, CP8.3` banner): `curator_harness(replies,
  per_cluster_budget(n))` scripts the `curator` replies, `two_clusters` / `deploy_pair` make the library
  (`procedure_skill` builds skills whose shared steps make them near-duplicates), `run_curator_now` runs
  the curator with the mock as its model, and `h.runtime.staging().list()` is where proposals appear.
  Clustering, the contract and `deliver` are unit tests in `runtime/src/curator/tests.rs`
  (`bundled_skills_do_not_cluster` reads `assets/skills`). Tests of the agent-loop curator pin `Balanced`.
- Memory v2 tests (after the `// ---- memory retrieval, dedupe, hygiene` banner):
  `archive_scenario(profile)` is turn 1 writing an archive entry through the tool and turn 2 asking
  about it (3 requests under every profile; only `requests` attaches it, in the user message);
  `memory_budget(profile)` is the profile's knobs with no review of its own. The pieces are unit
  tests: `athena_memory` `retrieval_tests.rs` (dedupe, confirmation, generation, batched hits,
  hygiene candidates, `demote_core`), `athena_tools` `index_memory_tests.rs` (retrieval goldens on a
  fixture, a 240-entry archive that small talk and vague requests leave alone, two repositories'
  isolation incl. the filter-before-limit case, freshness across stores,
  skill boost, schema bump), `runtime/src/memory_hygiene.rs` and `review_once/tests.rs` (supersedes),
  `core/src/learning.rs` (the graph JSON; link edges, dangling links, no project memory). The curator turns test
  backdates `memory.db` rows with `rusqlite` (a dev-dependency of the runtime only for that).
- `run_script` tests: the analysis is unit-tested in `crates/tools/src/script_guard.rs`
  (one list per smuggling construct and language, continuation joins, benign scripts that must pass);
  approval and execution in `crates/tools/src/script.rs` (every mode, taint, Yolo warning, persistence,
  outside paths, remembered approvals ignored; real PowerShell/uv/Git Bash runs that skip themselves
  when the interpreter is missing: output, exit code, stderr, size limit, timeout kill, stopping the
  turn, dropping the call, scratch cleanup, secret variables not inherited). `turns.rs` has a
  `// ---- Phase 10, CP10.1` banner: `script_call(id, language, code)` builds the model's reply,
  `tool_result_texts` reads the results back, and `one_run_script_call_does_the_work_of_three_tool_calls`
  holds the request counts (4 main requests with three terminal calls, 2 with one script).
  The tests use PowerShell (always present on Windows).
- Context pack, multi-path reads and batching guidance: `crates/runtime/src/context_pack_tests.rs`
  builds real git repositories in temp folders (skipped when `git` is missing): sections, cache per HEAD +
  status (a sentinel put into the cache file shows through; a commit or a status change replaces it; corrupt,
  oversized and wrong-key entries are recomputed; hand-edited entries cannot forge tags), a 6,000-file tree
  with a 3,000-file folder (size, lines and time bounded), git missing, a process that sleeps or floods
  (`run_limited`), hostile README / commit subject, links and junctions not followed, empty repository,
  detached HEAD, a linked worktree, a repository's `core.fsmonitor` and `.gitattributes` clean filter not
  run (each with a control: plain `git status` runs it), a process that exits leaving a program holding its
  output pipe, stale temporary cache files swept, the cap under oversized parts.
  `turns.rs` has a `// ---- Phase 10, CP10.2` banner: the pack in the first message only (not in the system
  prompt, stored, replayed byte for byte after a reopen and a rewind, not tainting), none outside a
  repository or under `balanced` / `tokens` / the knob off, in front of the attached skills, cached across
  sessions, a hostile README, S1 in 2 requests (one script) and 3 (multi-path or parallel reads) against the
  baseline's 5, taint per path of a multi-path read, the guidance lines in each profile's frozen prompt.
  Two project-skill tests (`a_repositorys_skill_is_attached...`, `a_hostile_project_skill...`) run with
  `context_pack: false`: their repositories are fixtures and the pack's tree would name the skill folders.
- Short tool schemas: `athena_prompts` `tools.rs` tests (byte budgets per schema and for the
  whole block, the shape snapshot `crates/prompts/tests/fixtures/tool_shapes.json`, the phrases a call depends
  on, the pointer sentence), `athena_tools` `skills.rs` `the_tools_guide_is_bundled_and_documents_every_parameter...`
  (every property name of the four schemas appears in the skill), `turns.rs`
  `the_long_tool_schemas_are_short_in_every_profile` (bytes of the request's `tools` in each profile, one
  request). The whole `turns` suite passes unchanged under each profile: request counts did not move.
- Deferred tools: `athena_prompts` `deferred.rs` (block, strip, size caps, the skill_manage rewrites), `athena_runtime`
  `deferred.rs` (`loaded_in`: order, direct calls, unanswered calls, too many names, truncation), and in `turns.rs` (after the `CP11.2` banner):
  `other_profiles_send_every_tool_unchanged` (18 tools, same list every request, schema text, size pinned), `tokens_sends_the_core_tools_and_tool_search_only`
  (the list, the byte saving against a threshold computed from the schema files, the prompt, no `skill_manage` anywhere), the flow
  `tool_search_loads_a_tool_for_the_next_request_and_costs_one_round_trip` (3 requests vs 2), the direct call, unknown / already loaded / too many
  names / query, restart + rewind, compaction, switched-off tools, MCP tools past N (a `Many` mock server), the review with `skill_manage`, a subagent, a
  profile change mid-session; and (CP11.2 review) `a_compaction_or_a_model_switch_keeps_the_kind_of_tool_list`, `a_copied_deferred_block_in_a_context_file_changes_nothing`,
  `the_core_mcp_tools_are_the_ones_the_session_started_with`, `the_context_breakdown_counts_the_tools_a_deferred_session_sends`. Live:
  Under `ATHENA_TEST_PROFILE=tokens` the suite keeps `tokens`' other knobs but **not** its deferred list
  (`test_budget(None)` sets `tool_schemas: All`: the other tests call deferred tools directly); the deferral is covered by the tests that name `Tokens`.
- Provider fallback: classification and config validation are unit tests (`crates/llm/src/fallback.rs`: real OpenRouter /
  OpenAI / Ollama bodies and Retry-After values; `crates/core/src/fallback.rs`; `crates/runtime/src/fallback.rs`: the gate, the cap, the fit
  limit). `turns.rs` (after the `Phase 12` banner) runs two or three mock providers, `duo(a_handler, b_handler, http_retries)`, each recording
  (purpose, body) per request: the daily 429 -> b with the same messages and tools, the notice and the ledger on both; the next turn skips a known
  used-up primary; 5xx after the retries (counts 2 and 1), the next turn re-probes; a tool call after the switch stays on b and runs once; a
  missing model (404 and 400 wordings); 400 / 401 / 403 / 422 / per-minute 429 / plain 404 never reach b (zero requests); our limit at 0 goes
  to b with no request to a, b's own limit refuses the turn, a used-up b is skipped for c; a chain that runs out shows the first error plus
  `Fallback chain:`; an auth error on b is shown; a stream that breaks half way (bad JSON, or an in-stream server error that would switch had it
  come first) is not re-asked and nothing is duplicated; an in-stream error as the FIRST frame does move to b; a working primary
  makes the same requests as without a chain; a smaller window compresses first (the summary request goes to b) and the real request fits; a
  fallback nothing can make fit is skipped and never sent the request; a session resumes on the primary after a restart.
- Retries (CP11.14): `turns.rs` (after the `CP11.14` banner) over `duo` and `flaky` with a pace of 20 ms
  (`set_turn_wait_for_tests`) and mock servers known to mark the end of a stream (`set_marks_end_for_tests`): 429
  with and without `Retry-After`, 500 twice, 401, 0 tries, a stream cut before any
  text, after text, after a whole tool call (it runs once), Stop and Retry now in the wait, usage and the ledger counted
  once per try; `crates/core/src/turns/tests.rs` (the events, `retrying`, `retry_now`); `crates/llm/tests/request_observer.rs`
  (`stream` sends once, `complete` tries again); `crates/native/src/thread/tests/retry.rs` and the `thread-retry` story (the row).
- Subagents (CP11.21, CP12.1): `crates/agent/src/subagent_log.rs` (batches twice, out of turn, after the end; the bounds),
  `crates/runtime/src/subagent_log.rs` and `turns.rs` (what is recorded and kept, three at once, one that fails, is
  stopped, or whose parent is), `crates/core/src/edit_prompt/tests.rs` (the files go with a cut);
  `crates/native/src/thread/delegations.rs` (which call is which) and
  `crates/native/src/thread/tests/subagents.rs` (the conversation and the right panel side by side: events to lines and the
  panel, three streaming with one open draw only its timeline, the list in each state at both widths and in both themes, a
  thread left and opened again, pages not loaded, a thread from before the logs, Stop); the `thread-subagents`,
  `panel-subagents`, `panel-subagent` and `panel-subagents-narrow` stories.
- Writing to a subagent (CP12.2): `turns.rs`, "last_step" (a message during the last step, joined and in the background)
  and `subagents.rs` (read or refused, never lost); `crates/core/src/questions.rs` (two answers at the same moment, a
  decline of one child's only); `crates/native/src/thread/tests/subagents/writing.rs` (the pane alone: clicks on Send and Stop, drafts, the hint over the text's own place; also at 280 px and
  in the lowest window) and `crates/native/src/thread/composer/wiring_tests/in_pane.rs` (both composers in the app: an
  answer in each, keys and focus).
- A subagent that goes on after its end (CP12.3): `crates/runtime/tests/background/again.rs` (after an answer, a failure, a
  Stop, a restart and a crash between steps; twice in a row; the agent idle and at work, told once and in order; a cut, a
  branch and a delete meanwhile; two processes on one data folder; taint; what refuses it), `child_models` (its own
  provider and key), `crates/core/src/wake/tests/again.rs`, `crates/native/src/thread/tests/subagents/again.rs`; the
  `panel-subagent` story's `sent`, `again`, `refused` and `earlier`.
- What a subagent asks (CP11.22): `turns.rs`, "what a subagent asks the user" (allowed, denied, allowed for the session and
  always, a question, two at once answered last first, the child or the parent stopped while it waits, the mode changed
  meanwhile, Plan, Auto's reviewer, taint); `crates/core/src/questions.rs` (whose time runs, with tokio's paused clock); `crates/acp/src/acp/permissions.rs`;
  `crates/native/src/thread/composer/tests/asking.rs` (names, a double click, an answer whose subagent was stopped, the
  right edit) and `wiring_tests.rs` (the sidebar's mark); the `composer-subagent-asks` and
  `thread-subagents-waiting` stories.
- What a subagent runs on (CP11.23): `crates/runtime/tests/child_models/` (two endpoints at once, each with its own key; the
  order; what is refused; each way the panel is skipped; Don't start; a provider deleted while the panel waits; limits; the
  fixed description; Python elsewhere), `crates/core/src/subagent_models_tests.rs`; the panel in
  `crates/native/src/thread/composer/tests/asking.rs` and the `composer-models` story.
- Background work told to the agent (CP11.25): `crates/runtime/tests/background/` (a job that ends during a step, between
  steps, as the turn ends, while idle, with the app closed; two together; Stop; the limit; a crash between the note and the
  file's end; cuts and branches), `crates/tools/src/background_results.rs` (the files), `crates/core/src/wake/tests.rs`
  (when an idle agent is woken, and when not; a prompt, a retry and a move while a turn is starting, held there by a gate); `crates/native/src/thread/tests/subagents/in_background.rs` (subagents after the
  turn, the line of what runs, the line of the job and its jump) and the `thread-background-told` story. A test that waits for a job's end polls
  the results' folder or the events with a time limit; none sleeps for "long enough".
- Subagents in the background by default (CP12.5): `crates/runtime/tests/background/by_default.rs` (the default, `false`, a
  thread from before; three that end apart, fail or are stopped; a message between two ends; Athena closed),
  `crates/core/src/wake/tests/one_call.rs` (one turn for a call, what the thread says meanwhile, waking off, the turn stopped, the
  refusals), `crates/native/src/notify_tests.rs` (the notification once), the sidebar's and the line's tests; the `sidebar`
  story's `awaits` and the `thread-now` story's `will-wait`, `results-wait` and `narrow-waits`.
- Agents from other folders (CP11.26): `crates/tools/src/agent_files/tests.rs` (both forms, what is left out, the tool
  rules, folders and clashes, links), `crates/core/src/agents/tests.rs` (the page, a new thread, a branch),
  `crates/runtime/tests/agents/` (what reaches the requests of a thread and of a child, a file changed or deleted later, a
  damaged record, the fixed list over a cut and a restart, compaction); the picker in
  `crates/native/src/thread/composer/tests.rs` and the `athena-agents`, `composer-agents` and `thread-details-agent` stories.
  No test may read the real agent folders: a `Core` or `Runtime` has no home folder for them until
  `set_agents_home` or `set_agents_config` gives it a made-up one, and a window run with `ATHENA_HOME` looks in none.
- The store's writer: `crates/store/src/writer/tests.rs` (order, a waiting write after queued ones,
  read-after-write from both connections and another thread, another `Store` on the file after a flush, batches, the
  256 cap, superseded upserts, failures per session and reported once, a refused id, a commit that fails, a write
  that ends the batch's transaction (nothing run twice), a write that panics, drop and `shutdown` draining, a write
  during another thread's shutdown landing after the queue, a delete keeping the writer's own failure, many threads, and a killed process: the test binary runs itself with
  `ATHENA_STORE_CRASH_DB` set, flushes, queues more and exits without destructors). To fill a batch on purpose a
  test holds `store.writer.write.lock()` while it queues. `turns.rs` (after the `CP13b` banner): a finished turn is
  readable from another connection, and a write the database refuses (a test trigger) fails the turn with the reason.
- No blocking work on an async worker: `crates/tools/src/blocking_tests.rs`. One-thread
  (`current_thread`) runtime, a timer task ticking every 20 ms beside the tool call, a test-only hook
  (`slow::set(session_id, delay)`, honoured by `test_pause` inside each blocking closure) making the tool's
  disk/database work take 300 ms; the longest tick gap must stay under 150 ms (generous: a blocked worker shows
  300 ms or more) and the call must have taken at least the delay (the hook really ran in the tool). Covers
  `memory`, a staged `memory` write, `session_search` (discover and browse), `skills_list`, `skill_manage`,
  `skill_view`; `a_blocked_worker_is_seen_by_the_timer` is the control. It measures time: if it fails only on
  a very loaded machine, re-run alone before suspecting the code. The same file checks
  `off_worker_unless_stopped` (the tool follow-ups' hop): raced against Stop as `crates/runtime/src/agent_loop.rs` races a
  check, it keeps the result where a plain `spawn_blocking` hop loses it, and without Stop it leaves the worker free.
- The session actor: `crates/runtime/src/session_actor/tests.rs` (unit tests over a real actor
  thread: order from one and many senders, a barrier, answers from a panicking handler and a stopped actor,
  commands queued when its thread ends, re-entrancy refused, the thread ending with its last handle, the registry,
  a waiting call on a one-thread runtime; the run slot (`RunGuard` claim / drop, stale releases, a panicking turn's
  task), Stop's priority path while the actor is held up, the review pause (`IdleEpoch` / `ConfirmIdle`), the
  review slot's rules and the scheduler pair raced 300 times; the front end's queue order, `only_if_running`, live,
  model pick, effort, revision, images, close vs delete; from the review: a pick after the turn ended drops the
  one it left, a dead actor is replaced and its turn stopped, a losing load gets its copy back).
  `session::testing::open_session` makes an `OpenSession`. The `turns` suite and the ACP tests run
  unchanged on top.
- The agent loop: `crates/runtime/src/agent_loop_tests.rs` asks each check of `ops.rs` at its
  retry / continuation boundary under the `balanced`, `requests` and `tokens` knobs and checks the `Next` it returns
  (truncated tool call with the growing output cap, invented tool names, malformed JSON, cut-off text and its
  stitching, the empty-reply ladder, the iteration budget's summary), plus Stop's "interrupted" answers; its
  `whole_loop` module runs `AgentLoop` itself over `session::testing::open_session` with a counting test provider
  and test tool providers (pass order: unanswered calls before a steer, a spent budget after pending calls; Stop
  during the deferred lookup; an error after Stop is a Stop, one without Stop skips finalize). Whole turns:
  `turns.rs`, unchanged. **Golden trace** for a change to the loop's plumbing: a throw-away patch that appends every
  provider request body (`ApiRequestBuilder::response_post`), every `AgentEvent` (`Emitter::emit`, minus
  `ToolProgress`) and every queued store write (`Store::queue`) to a file named after the current thread (a test's
  name; all `turns` tests are `current_thread`, so their spawned tasks log there too) when an env var names a
  folder; run the suite under each profile before and after, normalise ids, timestamps, temp names, ports and
  durations, and compare per test. Run the "before" twice: the tests whose order differs between two identical runs
  are the noise floor (concurrent tool calls, background reviews). The method is not kept as a script.
- ACP tests must not count on a background job being late: `/retry` and `/undo` are learning signals, so under
  `balanced` a review may follow the turn (the editor agent ignores the test config's `background_review: false`),
  with the turn's tools and system prompt; filter its requests out (its last message is the review prompt). A test
  that stops a turn waits for the turn's request to reach the mock, not a fixed delay.
- Known flaky under heavy load: `an_exhausted_budget_ends_with_a_toolless_summary` (timing).
  Re-run it alone before suspecting your change.

## 3. Live checks against your own instance

These scripts start a window of our own build (`target/claude`, data in a folder under `target/`,
never the user's) and read it as text, not as pictures:

- `scripts/perf/native-thread-check.ps1`: a live turn against `scripts/perf/mock_llm.py`: the
  streamed reply and the stored one must hold the mock's text (section 6, "The thread view").
- `scripts/perf/native-live-output-check.ps1` (CP10.3): a counting command through `terminal` and `run_script` against the
  mock model; the card's lines must grow while the call runs, open by itself, and close at the end.
- `scripts/perf/native-subagents-check.ps1` (CP11.21): three subagents at once against the mock model; their steps must
  arrive while they run, rows made only for the one open in the right panel, a message must reach one, Stop must end one only, the parent must be given the summaries
  only, and the thread left and opened again must show all three as they were.
- `scripts/perf/native-background-check.ps1` (CP11.24): four background commands from one turn; their cards must go on
  live, Stop must leave nothing writing, the one left running must end with the app, and a second start must show it
  as ended with Athena.
- `scripts/perf/native-wake-check.ps1` (CP11.25): two background subagents and two commands; the idle agent must be woken
  twice (the two subagents of the call, which end seconds apart, make one turn), the rows must be the same live and from the store, and after a restart the
  next message must bring the end of what Athena closed. The mock counts each job it is told of: every one once.
- `scripts/perf/native-again-check.ps1` (CP12.3): a subagent goes on after its end, and again after a restart of the app; its
  request must repeat the one before word for word, and the agent must be told of each run once.
- `scripts/perf/native-approval-check.ps1`: a question and a flagged command in a live turn,
  answered once with allow and once with deny (section 6, "Approvals and questions").
- `scripts/native/a11y-check.ps1`: the names Windows UI Automation reads from the window.

Rules for a new live check: build `athena` with `--features dev` first (`cargo test` does not
rebuild the exe), use a fresh data folder under `target/`, wait on events or the element dump with a
timeout (never a fixed sleep alone), stop only processes whose path is under `target\claude`, and
add a sentence to `scripts/perf/README.md`. Most features need none: a test over a real `Core` and a
wiremock provider (`real_tests.rs` beside the view) is the live check.
## 4. The user's checklist

After anything visible, end your report with a numbered list the user can follow in their own
app in two minutes: where to click, what to type, what they should see. Include one negative case
("switch Terminal off, ask for `dir`: the reply says the tool is switched off"). Say which build to
run (they must rebuild/restart their app; your `target/claude` build isn't theirs).

## 5. Temp folders and leaks

Tests make their folders with `athena_testdir::tempdir()` (crate `crates/testdir`), not
`tempfile::tempdir()`, in `athena_tools`, `athena_runtime`, `athena_core` and `athena`; a fixture struct
declares the `TestDir` field last. Why, and the numbers: docs/PITFALLS.md, "Test folders that do not
go away" (a test run used to leave ~1.6 GB in `%TEMP%`; 300 GB over a few hundred runs).

After a round of test runs, sweep what is left (small database files a thread holds until the test
process exits):

```powershell
powershell -NoProfile -File scripts/clean-test-temp.ps1            # dry run: count and size
powershell -NoProfile -File scripts/clean-test-temp.ps1 -Delete    # remove
```

Do not redirect `TEMP` for a test run (the taint test treats paths under it as scratch). A line
`athena_testdir: could not remove ...` in test output is a leak: fix the field order or the owner of
the open file.

## 6. Native UI (`crates/native`)

The native UI ([docs/native-ui/](native-ui/README.md)) has no wire protocol to check. Its
checks are three kinds, cheapest first, all run by one script:

```powershell
powershell -NoProfile -File scripts/native/check.ps1           # build (--features dev), tests, snapshots
powershell -NoProfile -File scripts/native/check.ps1 -Update   # accept the rendered snapshots
```

It builds into `target/claude`, sets `ATHENA_HOME=target/native-test`, opens no window, and
prints only failures, the `*.diff.png` / `*.actual.png` paths to look at, and a summary line.

**Contrast** (with the unit tests, `theme/contrast_tests.rs`): every text colour against each
surface it is used on (4.5:1) and every control and state (3:1), in each theme Athena ships, plus
that hover, open and chosen grow in strength. A new colour use goes into `uses()`; what fails and
stays goes into `ALLOWED` with its reason (a stale entry fails too). Zed themes' faint colours are
corrected when they load (`theme/zed.rs`, `legible`). The bright status colours are fills and tints
only (text and icons take the `_foreground` ones): a test reads the views for that, and a new fill
is listed in `BRIGHT_FILLS`.

**1. Layout checks (text; every change).** Name the elements a check needs with `.probe()` (any
element with an id; Kit's own controls such as `Button` are named by their id already;
`.probe_text(text)` on a one-line label also records the width its text needs). A test opens the
view in a headless window and asserts on the element dump of its last frame
(`crates/native/src/testing.rs`):

```rust
let mut cx = headless_app();                     // real DirectWrite text, Kit's assets
let window = open_window(&mut cx, size(px(800.), px(600.)), |_, cx| cx.new(|_| MyView));
let layout = layout(&mut cx, window.into());
let mut check = layout.check();
check.same_row("save", "cancel").same_height(&["save", "cancel"])
     .inside("save/caption", "save").no_overflow("toolbar")
     .background("save", theme.button_hover).text_color("save/caption", theme.foreground)
     .state("save", Some(true), None, Some(false));          // hovered, focused, disabled
check.assert();                                  // every failure at once, plus the dump
```

Names are an id or the last ids of a path (`"toolbar/save"`) and must match one element.
`Layout::of(window)` works inside `#[gpui_kit::test]` too, but `TestAppContext`'s text system is
GPUI's fixed-width fake: use `headless_app()` whenever a check depends on text width. Gallery
stories get there with `gallery::open_story(cx, story, state, theme)` (it applies the state's
hover, press or focus). The same dump comes from a running instance: build with
`--features dev`, then `--dump <file>` (written half a second after start) or F12 (writes
`layout-dump.txt` in `ATHENA_HOME`). One line per element, indented under its parent:

```
# window 160x60  pointer 65,28
story  0,0 130x56 bg=#ffffffff fg=#0a0a0aff hovered
  button  12,12 106x32 bg=#e5e5e580 hovered label="Save changes"
    label/caption  23,19 84x17.5 fg=#0a0a0aff text_w=83.4 hovered
```

`bg` is the element's own solid background (its computed style, else the topmost painted quad of
exactly its bounds, which is how a Kit button's is read), `fg` the text colour its content gets
(probed elements only), `hovered` the pointer over its hitbox. `cargo test -p athena --lib
the_dump -- --nocapture` prints this one.

**2. Snapshots (images, no tokens unless something changed).** Each story registered in
`crates/native/src/gallery/mod.rs` (`register_stories!`) is rendered off-screen in each of its
states, in two or three themes (`Story::themes`: the CP0.2 and CP2.1 stories keep GPUI Kit's light and dark,
`-light.png` / `-dark.png`; every design-layer and frame story is rendered under t3code's own
themes, `-t3-light.png` / `-t3-dark.png`; the frame, the sidebar, the thread and a running turn
also under Delta, the app's dark default since v0.5.2, `-delta.png`: `Themes::T3AndDelta`),
cropped to the story's element, states side by side, and
compared with `crates/native/snapshots/<story>-<theme>.png` (a pixel counts as changed when a
channel moves by more than 8, or by more than 2 all over a square of 4 by 4 pixels: a quiet fill that
moved or changed, which an edge drawn by another driver never is). On a difference the test writes `<name>.actual.png` and
`<name>.diff.png` (changed pixels red over the faded baseline) to `target/claude/snapshots/` and
fails; a story with no baseline writes only `.actual.png`. Images are at scale 2 (the test
window's). Run alone: `cargo test -p athena --features snapshots --lib gallery::snapshots`. It takes about
six minutes on this machine (138 images, 320 s in Phase 9), and the whole `check.ps1` about ten;
progress is one `snapshot: <name>` line per image in the log, and the harness's "has been running
for over 60 seconds" line is normal. A log that grows slowly is not a hung run: do not stop it
before the `test result:` line.

To accept: look at (or have a subagent look at) the `.actual.png`, then `check.ps1 -Update` (or
`UPDATE_SNAPSHOTS=1` on the cargo command) and commit the changed files in
`crates/native/snapshots/` with the change that caused them; the reviewer sees them in the diff.
The update writes every image, compared or not: restore the baselines it rewrote that were not
reported as different (docs/PITFALLS.md, "`UPDATE_SNAPSHOTS=1` ... saves every story's image").

**3. A subagent reviews the images.** Images never enter the orchestrating session. When
`check.ps1` lists diff or new images, a Haiku subagent opens only those (`.diff.png` first, then the
`.actual.png` beside it) and writes one verdict per image under the checkpoint in the progress note:
"expected: <what changed and why>" or "unexpected: <what is wrong, where>" (e.g. "state 3: focus
ring missing", "dark: label clipped on the right"). The reviewer reads verdicts, and opens an image
only for an "unexpected" one. Full-window captures of our own instance are for the end of a phase.

**4. Renders for a looker** (CP12.14). `powershell -NoProfile -File scripts/native/renders.ps1`
draws every screen as the app draws it, in both themes, at window widths 640, 1280 and 1920, text
sizes 12, 14 and 18 and display scales 100% and 150%, and every gallery story at those sizes and
scales, into `target/claude/renders/` (about twenty minutes, 1 GB; not baselines, nothing is
compared). `base/` has one picture of each screen, `sheets/` one contact sheet of each screen's
widths and text sizes, `stories/` one sheet of each story's states, `all/` the single pictures,
`findings.txt` the cut labels and what is out of line, `index.txt` the list. `-Only <text>` draws
only the screens and stories whose name has it, `-Part screens|stories|findings` one part. The
screens are listed in `crates/native/src/gallery/renders.rs`: a new screen gets a line there, a
new state a story (`gallery/states.rs` holds the states no component's own story shows).

**The alignment check** (`crates/native/src/dev/align.rs`) reads the element dump and lists
neighbours whose left edges, content edges, heights, centres or gaps differ by 1 to 4 px. It is
not a test: much of what it lists is on purpose. It runs with the renders, into `findings.txt`.

**The frame and the design layer.** `workspace_tests.rs` opens the whole `Workspace` in a
headless window at three sizes (640x480, 1100x700, 1920x1080) and presses real shortcuts
(`window.press("ctrl-b", cx)`, `window.input("tog", cx)` after `keymap::bind` and `palette::bind`),
drags the borders (`window.drag(from, to, cx)` on the `*-handle` elements) and reads sizes back from
the dump; the sizing rules (`workspace::frame_layout`), `restore_window`, `ui_state` (`native-ui.json`
round trip, malformed files), the palette matcher, the keymap table and the toast model are plain
unit tests. Each design component's states are asserted in `gallery/design.rs` and `gallery/frame.rs`
through `each_state(story, ...)`. An element a test names needs `.probe()` (a bare `div().id(..)`
is not in the dump). What cannot be tested headlessly: the Windows non-client hit test (snap
layouts flyout, caption drag, double-click to maximise), DPI changes, real window position
restore: they are on the user's checklist.

**The sidebar.** `sidebar/tests.rs` opens a `Sidebar` over a `FixtureBackend` (fake data that
records every `Op` and can be told to fail or to emit `CoreEvent`s) in a headless window: layout (row
and header heights, titles under the folder's name, status icons and times on one right edge, the
tile of a pinned row, nothing overflowing), then real key presses and clicks (arrows, Enter, F2, Delete
and its question, Ctrl+F, drag onto a header) and the `Op` that reaches the backend. `CoreBackend` is
tested against a real `Core` on a `athena_testdir` folder (a tokio runtime of the test's own, calls from
the test thread). Run the app on fake data with `athena.exe --fixture` (no lock, no core). Names in
the dump of a row's parts carry the thread id (`title-t1`, `status-icon-t1`), because a context menu wraps
the row and puts its own id in the path; `no_overflow` ignores the rows inside a scrolling `threads` list.
`edits_through_the_model_survive_a_restart` drives `AppModel` over a real core, then opens a second
core on the same folder and checks the store. To run the app on many threads without the user's
data, seed a synthetic folder (empty, under `target\native-test`):
`$env:ATHENA_NATIVE_SEED = "$PWD\target\native-test\seed"; cargo test -p athena
seed_synthetic -- --ignored --nocapture` (three projects, 50 threads with emoji / newline / long / untitled titles, pins,
archives, no-project ones), then `$env:ATHENA_HOME` to that folder.

**The thread view.** `thread/tests.rs` opens a `ThreadView` over a `FixtureBackend` (histories
from `model/fixture.rs`, any length with `fixture::long_history(n)`) in a headless window and feeds the
model `CoreEvent`s directly (`ThreadModel::on_event`, or `on_event_at` with a time): layout (bubble and
reply against the content lane, the code block's header), the virtual list (painted `row:<key>` elements
of a 2,000-row thread), older pages through real wheel events (`ScrollEvent` on `timeline`), pinning and
the `jump-to-latest` button, the parse counter (`markdown::probe`: paragraphs containing `PARSEPROBE`),
copy buttons, the dev prompt, the workspace wiring, a timing printed as `stream-20: ... stream-2000: ...`
(`cargo test -p athena --lib two_thousand -- --nocapture`). Mouse selection is tested under
`#[gpui_kit::test]` (`TestAppContext`): under `headless_app()` a drag selects nothing (PITFALLS). A real
turn is kept in `crates/native/fixtures/thread-session.json`: `the_recorded_session_is_what_the_real_core_sends`
runs a real `Core` against a `wiremock` provider and fails when the core's events change;
`UPDATE_FIXTURES=1` rewrites the file. The gallery's `thread` and `thread-live` stories replay it. To try a
turn by hand: `athena --fixture --dev` (a sent message, or the strip under the thread, plays the
recording; `model/replay.rs`, `replay_tests.rs`), or the real
core on a synthetic folder with `--dev --dev-provider http://127.0.0.1:47900/v1` and `scripts/perf/mock_llm.py`.

**The header.** `thread/header_tests.rs` renders a `Workspace` over a `FixtureBackend` with a thread open
and checks the header in the title bar at 640, 1100 and 1920 px with the sidebar open and collapsed (one row
with the toggles and caption buttons, the drag zone keeps 24 px, the title and its menu keep 40 px) with a
300-character title, project and branch and a folder 30 levels deep (`no_overflow("thread-header")`; the
title shows an ellipsis); the chips that leave when room is short; renaming (the test helpers always say
"one click": `double_click` dispatches `click_count: 2` events itself); the toggles and keymap-built tooltips;
every menu entry's backend operation (`FixtureBackend::ops` / `thread_ops` / `exports`); the "git is read in the
background, at open and at a turn's end, never per frame" counters (`header_reads`); `git_state` on real repos made
with `git init` in a `athena_testdir` folder (clean, dirty, detached, no repo, missing folder); and
`CoreBackend::header_info` / `export` on a real core (key masked in the file). The pure parts (git mapping, menu
state, rename rule) are unit tests in `thread/header_data.rs`. Hand-only: the save dialog, the dropdown's look, a
right click, the real tooltips.

**The composer.** `thread/composer/tests.rs` renders the card headless over a `FixtureBackend` (which records
every `ComposerOp` and plays the core's queue): Enter, Shift+Enter, white space, an IME composition's Enter (marked
text), undo, a failed send (text kept, toast, no row waited for), the queue from the core's list (also what another
front end queued), remove, send now, edit, Ctrl+Enter steer, Stop, `QueuedFailed` giving the text back, the three
menus, escape and outside clicks, the new-thread screen's picks and its create-then-send, drafts reported; layout at
640/1100/1920 (card = lane width, centred, footer on one row, a 300-character model name cut), the input growing to its
maximum and scrolling, the queue above the card, the menus inside the window. `wiring_tests.rs`: the app model makes the
composer and hands it the core's events, the new thread is created, opened and sent to with its picks, the workspace keeps
drafts per thread in `native-ui.json` (restored, saved, emptied = removed, stale ones of unlisted threads pruned) and lays
the card out with the sidebar open or collapsed and the right panel open. `real_tests.rs`: a real `Core` on a
`athena_testdir` folder with a wiremock provider whose first reply is held: send, queue two, remove one, the queued
one runs and shows its row when its turn starts, Stop, a model/effort/mode picked mid-turn (the model applies after the
turn), a new thread started from the new-thread screen. A long queued prompt (v0.5.3) folds like a sent one: "Show more"
at ten lines, whole after it, "Show less" back, the controls on its row, the fold forgotten once the prompt leaves the queue.
Snapshots `composer`, `composer-menus`, `composer-new`, `composer-queue` (a long queued prompt folded and opened). Hand-only:
IME with a real IME, Win+. emoji, paste, the feel of the menus.

**Skills in a message (CP11.11).** The trigger's table (start, middle, new line, path, address, after punctuation) and the chips' text:
`mention.rs`; in the window: `composer/tests/skills.rs` (the menu mid-message, one Backspace, a name typed by hand, a pasted one, copy and
cut, two skills in a send, draft, queue and edit) and `thread/tests/skills.rs` (the sent chips); the preview: `panel/files_tests.rs`; the
stored message and Retry: `athena_core` `turns/retry_tests.rs` (its table) and `composer/real_tests.rs`
(`a_message_with_two_skills_shows_the_same_when_sent_retried_and_reopened_on_a_real_core`). Stories: `composer-skills`, `thread-skills`,
`panel-skill`.

**Mentions, commands, attachments.** `thread/composer/tests/input.rs` (same rig, a child of `tests.rs`): the `@` drawer
(opens on `@`, filters with the word, arrows wrap, Enter/Tab/Escape/click, chips deleted as a unit, copy/paste and drafts bring the
chips back, an old plain draft loads as it was), the `/` drawer (catalog + reports + app commands, argument hint, a local answer is a
`RowKind::Command` row and sends nothing, a skill is sent shown as what was typed, `/new` `/settings` reach the frame,
`/model` opens the picker, `/compact [focus]` goes to `Backend::compact` and its status lines show as notices, refused while a turn
runs, nothing to compact on the new-thread screen), attachments (picked/pasted/dropped through the real `FileDrop` events and the clipboard, the paperclip
through a fake `FilePicker`, duplicates, the count limit, the core's size and type sentences as toasts, sent with the prompt, kept when
the send is refused, handed back when the first send of a new thread fails) and the layout of the drawer (on the card, inside the
window, at most 288 px, scrolling the highlighted row into view), the chip (one line high, on the text's row) and the strip
(wraps, capped at 166 px, scrolls) at 640/1100/1920 px. `thread/tests.rs`: the command-answer card in the lane, live thumbnails.
`composer/real_tests.rs`: a real core and wiremock provider receive a prompt with an `@file:` mention, an attached image and an
attached file (what the provider got, the stored row and its image, the copy in `.athena/attachments`). Snapshots
`composer-mentions`, `composer-commands`, `composer-attachments` (strip pictures are synthetic: `ComposerModel::seed_attachments`).
Hand-only: a real clipboard image, a drag from Explorer, the Windows file dialog.

**Approvals and questions.** `thread/composer/ask.rs` has the pure parts (the request queue built from the core's
events, `Nav`: what each key does on an approval or a question) with unit tests; `thread/composer/tests/asking.rs` (same rig,
a child of `tests.rs`) drives the panel over a `FixtureBackend` (`ask` opens a question the way the core does, a second
answer finds it closed): each of the four buttons reaches `Backend::answer`, Enter/Escape/digits/arrows, Escape in the
empty input denies but Enter there allows nothing, a composer with text keeps the keyboard, Settled and a finished turn
close the panel at once, two requests queue ("1 of 2"), a second answer is nothing, a refused answer keeps the request,
an edit shows its path and the diff of the running call, free text, a multi-select, and the layout of both panels at 640,
1100 and 1920 px with a very long command, path and reason, twelve choices, hints inside their buttons, the card under
the panel. `wiring_tests.rs::asking`: a request for a thread that is not open is kept and shown on open, the sidebar mark
(Approval / Input) clears on Settled and on a finished turn. `notify_tests.rs`: the frame's notices with a recording
`Notifier` and a forced window state (focus rules, one notice per wait, hold and settled-before, the setting off, a click
opens the thread), and the count on the taskbar icon with a recording `Taskbar` (CP11.16: counted until opened or answered,
equal to the sidebar's marks, the thread on screen, no blink between queued prompts, the setting). `taskbar/`: the picture, the worker's order and the icon
handles, with no taskbar; story `taskbar-count`. `real_tests.rs`: a real `Core` + a scripted wiremock provider asks a question and then a flagged
`chmod 777` (a file that does not exist in the test's own temp folder); the composer's model answers both, for allow and
for deny, and the turn's reply shows the outcome; stopping a waiting turn closes the panel. Snapshots `composer-asks`
(approval of a command and of an edit, question with choices and with free text, a second request queued, a narrow card; since the review also "Always allow" asking for its confirmation, an edit whose diff is not in the timeline, a command with hidden characters shown escaped; review tests: an early key, a held Enter on the next request, focus not taken from outside the composer, escaped characters, the narrow two-pair wrap)
`composer-reason` (CP10.5: a long reason as the agent's note and a flag line with "Details" closed and open, and a short one with a note), and `sidebar-waiting`. **Live check** `scripts/perf/native-approval-check.ps1`: seeds
`target\native-live`, starts `mock_llm.py` on :47902 and our build (`--features dev`) with `--dev --dev-send "please ask ..."
--dev-answer once|deny --dump <file>`; the app answers through the open thread's composer model, writes the element dump of
each panel while it is on screen (`<file>.question`, `<file>.approval`) and the script checks the panels' names in the dumps,
the mock's `ANSWERS colour=blue command=ran|denied` in the streamed and the stored reply. No notification is made in that
mode. Hand-only: the Windows toast and the taskbar flash (`OsNotifier`), the count on the real taskbar (`OsTaskbar`), clicking the toast, the feel of the keys.

**What covers a live turn in the thread view.** *A recorded fixture session of every event kind replays in the
gallery:* `thread::recording` (the recorder test and the replay round trip) and the stories `thread`, `thread-live`
and `thread-tools-*`. *Timeline layout tests:* `thread/tests.rs`, `thread/tests/tools.rs`. *Snapshots of every
card kind:* `thread-tools-{command,edit,lookup,agent,group,footer}`, `thread-*`, `thread-header`. *A live turn
against the mock provider streams correctly:* the test `the_recorded_session_is_what_the_real_core_sends` (a real
`Core` + a wiremock provider) and the live check `scripts/perf/native-thread-check.ps1`: it seeds a synthetic
folder (`target
ative-live`, the sidebar's seed test), starts `mock_llm.py` on :47901 and our build with
`--dev --dev-provider <mock> --dev-send <prompt>`, with which the app opens the first thread, sends the prompt
through `ThreadModel::submit` (no pointer or keys), waits for the turn and prints `dev-send: reply ...` and, after
reading the thread back from the store, `dev-send: stored ...`; the check wants the mock's text in both and the
two equal. A window shows for a few seconds; the folder is deleted afterwards (`-Keep` keeps it). With
`--features dev`, `--dump <file>` is written when the turn has ended.

**The work log.** `thread/tests/tools.rs` drives the same thread view with tool events: runs of
calls fold into one group row (a reply, a reasoning row or a notice ends a run; the header counts while
a call runs), history pages join a run they cut, every card kind's layout (24 px lines aligned, a card
opens under its line and gives its height back), a 10,000-line command stays a 16-line virtual list
and is parsed once, live output touches only its own card and costs the same in a 2,000-row thread,
the footer's tree, Retry and Branch reaching `FixtureBackend::thread_ops` (and failing into a notice;
Retry on the newest turn only), `CoreBackend::retry` on a real core (a refused retry cuts nothing, a
retry cuts and resends in one submit: `the_core_backend_reads_a_stored_thread_a_page_at_a_time`),
and the actions a card sends (`OpenDiffTab`, `OpenSubagent`, `OpenScreen`). The pure rules have their own unit tests:
`thread/ansi.rs`, `diff.rs`, `tools.rs` (every card from its real result shape; the changed-files
tree), `work.rs` (group labels). **The live check for tool events is a core-level test, not a
script:** `thread::recording::tests::the_recorded_session_is_what_the_real_core_sends` runs a real
`Core` against a `wiremock` provider that makes a call of every tool kind (a command with coloured
output and one that exits 1, read, search, patch, write, memory, skill, a blocked web fetch, a
delegated task with a subagent, a failing read) and checks the events against
`crates/native/fixtures/thread-session.json` (`UPDATE_FIXTURES=1` rewrites it; times, ids and the
temporary folders are scrubbed so it is deterministic) and that the cards the live events build equal
the ones the stored transcript builds. The gallery's `thread-tools-*` stories replay slices of that
recording through the model.

**The settings screen.** `settings/tests.rs` drives the workspace over the fixture backend's `FixtureSettings` (fake data that validates with the same `schema::check` as the core and records every `Op`): the screen at 640 / 1100 / 1920 (rail or list, rows with label and control on one line or stacked, long paths and refusals inside their rows), the search, every control kind reaching the right operation, a refusal shown under the row with nothing changed, the masked key, the confirmations, the curator's run followed through `CuratorStarted` / `CuratorFinished`, the import's dry run, `Ctrl+,` / Escape / the palette / the footer, the arrow keys, and the editor reaching the backend. **`settings/real_tests.rs` is the live check:** a real `Core` on a `athena_testdir` folder (each setting round-trips through the core and survives a restart, refusals carry the core's text, endpoints, fallbacks, archived threads, the allowlist, the curator, export, testing an endpoint against wiremock). It does not store an API key (Credential Manager is the user's); `panel/real_tests.rs` checks the panel's open-in-editor obeys the chosen editor. Story: `settings` (fifteen states, the last one Tools).

**The interface's words.** `wording_tests.rs` (in `crates/native`) reads every string literal of the app's and `athena_core`'s sources and fails on a bracketed plural ("thread(s)") or a curly quote; counts are said with `athena_core::words`.

**The Memory, Skills, Staging and Review results pages.** `settings/athena/tests.rs` drives the workspace over
the fixture (`settings/athena/fixture.rs`, which applies each change with the core's threat scan and limits): every page at
640 / 1100 / 1920 with long unbroken text and names (nothing sticks out sideways), edit / delete / confirm, refusals under
their rows with the typed text kept, the skill detail with files, staged diffs applied only while shown, the toasts' and
tool cards' links. **`settings/athena/real_tests.rs` is the live check:** a real `Core` on a `athena_testdir` folder
(memory edits reaching the files in their tiers with the limits and the scan, skills surviving a restart, the security
scan, staged writes applied / discarded / refused when stale, the `write_approval` queues). The rules themselves are unit
tested in `athena_core` (`memory.rs`, `skills.rs`). Stories: `athena-memory`, `athena-skills`, `athena-staging`,
`athena-learned`.

**Staged changes that survive each other (CP11.18).** `athena_tools` `staging/rebase_tests.rs` (two patches of one file in both orders,
overlapping ones, a rewrite then a patch, a file deleted since, the diff that was seen, memory entries reworded), `staging/together_tests.rs` (**Apply all**: the same change at the same lines, or not) and
`staging/adapt_tests.rs` (what an answer may touch, taint kept, an older item file opens); `athena_runtime` `tests/turns.rs`, "CP11.18:
Adapt" (a good answer, an unusable one with its repair, a failed request); `athena_core` `staging_tests.rs` (the list, **Apply all** with
a conflict in the middle, Adapt with either model); `settings/athena/tests.rs` (the group, no Apply for a conflict, the adapted
change's diff opens).

**The Files tab.** `panel/files_tests.rs` drives the workspace over the fixture backend's *virtual* project
(`panel/fixture_files.rs`: a Rust-ish project with an ignored `target/`, a credentials file, a link that leaves the
project, a binary, a picture, an SVG, a non-UTF-8 file, a file claimed to be 34 MB) and, where `.gitignore` files or the
disk matter, over a real temporary folder (`Source::Disk`): lazy listing, ignored rows, keys, the layout at 640 / 1100 /
1920, every kind of file, jump to a line (selected and scrolled into view: `visible_row_range`), every refusal, open in
editor, "Diff". `panel/finder_tests.rs` has the dialog (placement as the palette's, keys, Enter and Escape, a real folder of
20,000 files indexed while typing); `finder.rs` the ranking and a 100,000-path timing; `fs.rs` the disk rules with real
folders (nested `.gitignore` with negation, `.git/info/exclude`, a project inside a repository, links and junctions
(skipped with a message when none can be made), the size limits, and a **100,000-file tree** made in 1,000 folders:
`cargo test -p athena --lib panel::fs -- --nocapture` prints the timings). The headless platform runs
background tasks on the test's own thread: a test cannot tell a background decode from a foreground one by thread id.

**The right panel's diff.** `panel/tests.rs` drives the workspace over the fixture repository
(`panel/fixture.rs`: a Rust file with two hunks, a new file, a deleted one, a rename, a binary file, very long
lines, no newline at the end): the panel reads once when it is on screen and never while hidden, letters and
counts of every kind of change, the layout at 640 / 1100 / 1920 (tab strip 40 px, toolbar, scope buttons, 26 px
list rows with one letter column and one right-aligned counts column, `no_overflow` with paths and lines far too
long, wrapped and not), the folder tree, each scope's file set through the scope buttons (this turn from the
commit the turn began at, else narrowed to the files its footer names; this thread; the working tree), the
revert flow (nothing happens until the confirmation, cancel, a failure toast, which scopes and kinds allow it),
open-in-editor reaching the backend, `OpenDiffTab` / `OpenFileInPanel` opening the panel (a changed file in the
diff, any other in the Files placeholder), a failed read with its retry, a stale answer dropped, and a
6,000-line diff (what the UI thread pays to install it, the frames after; `--nocapture` prints the numbers).
`panel/data.rs` has the pure parts (patch parsing with no newline at the end, CRLF, an empty file, a 5,000-line
hunk, a patch cut at a size limit, a file the parser refuses; the editor command built without starting
anything; which changed file a card's path names). **`panel/real_tests.rs` is the live check:** a real `Core`
on a temporary data folder and temporary git repositories (`git init` with a local identity: nothing of the
user's) read the three scopes (modified, renamed, deleted, binary, untracked, committed since the turn began),
a revert restores or removes the file on disk (a thread in a subfolder included), and a wiremock agent patches
a file, writes a new one and changes a third with a terminal command: the footer lists all three from git (and
not the untracked file that was already there), the diff tab shows them, and a revert from the panel changes the
disk only after its confirmation. `athena_core::git` has the timeout tests (a hung child is killed; a fake
`git` script whose helper keeps the pipes open still returns).

**The diff tab's two-step read.** `panel/diff_tests.rs` (the panel's rig; `rig_in_root` puts the workspace
under Kit's `Root`, which owns Tab, for the keyboard): the list alone reads no hunks (the fixture records each
`diff_files` call: `FixtureDiffs::file_reads`), a row opens its file in the list's place and reads that one file, Back
returns and Kit lets go of it, the file page's buttons and the switch between inline and side by side, the same by Tab
and Enter, the chosen scope lit in the switcher, an open file staying open (and Kit left alone, the scroll kept) across
refreshes until it is no longer changed, an answer for another file or scope dropped, a failed load and its retry,
opening from a card during a working-tree read. `folder_tests.rs` has the tab's folder menu over real repositories:
another repository, a folder of the same one, a turn in each, the revert, and the remembered choice. `real_tests.rs`
`the_list_and_the_opened_files_read_every_kind_of_file`: renamed, deleted, binary, untracked, non-UTF-8, CRLF and a
1 GiB attachment copy (`set_len`, never read) through the real core, the counts equal to the details card's, and the
Branch scope. `athena_core` `git_review::tests::stats_*` and `a_files_patch_is_capped_at_a_whole_line`. The open
timings: `panel/perf_tests.rs`, ignored, `cargo test -p athena --lib panel::perf_tests -- --ignored --nocapture
--test-threads 1` (a README with +100 lines, the same with 31 untracked attachment copies, 200 changed files, this
repository; medians of 5).

**Motion, the card's room and the model list.** `design/motion.rs` tests: one clock, each view at its own
pace, the layer painting the rings and dots of a pane that is reused from the last frame (`allow_reuse(true)`; the
crate's tests draw every view afresh otherwise, so the element dump has every element) and drawn afresh only every
`STALE`, the dots' eased pulse. `thread/tests/activity.rs` `the_rings_and_dots_of_a_running_turn_are_left_to_the_layer`.
`thread/header_tests.rs` `with_the_sidebar_hidden_the_text_moves_left_to_make_room_for_the_card` (the 1088 px rule,
the card clear of the text and the composer at 1100 px; `lane_right` now finds the lanes by the last part of their
path: before, it found none and its check passed whatever the layout). `sidebar/tests.rs`
`lines_part_the_search_the_pinned_threads_and_the_projects` (both themes). `model/models.rs` with the fixture's
read counter (`FixtureBackend::choice_reads`, `fail_choices`): N pickers = one read, a read after ten minutes, a failed
read keeping the list, an endpoint change reading again. The CPU of a turn with a ring and the dots on screen was
measured on a release build against a mock whose command sleeps.

**The Usage page.** `settings/usage/tests.rs` (what the figures and tables say with partial, unknown and no
prices; columns lining up and one-line figures at 640 / 1100 / 1920 with huge numbers and a 200-character model name;
loading, empty, failed and refresh; the section list scrolling to the chosen row) and `real_tests.rs` (a real `Core` on
a temp folder). The counting itself (days across midnight and daylight saving, purposes in each provider's zone, unknown
prices) is `athena_core`'s `usage` tests, the query `athena_store`'s `usage_rows_since` test.

**The gallery** (`athena-gallery.exe`, `cargo run -p athena --bin
athena-gallery`): every story in every state, with t3code's default / GPUI Kit / Zed One and
light / dark switches, for a person to judge hover, press and focus by hand (the user's checklist).

### The thread details card, the keys and the frame

- `thread/header_tests.rs`, `mod details` (the header's rig with the card on or off: `rig_full(.., details, ..)`; the header's own tests
  run with it off, so the branch is a chip): the card at the top right of the thread area (280 px, 12 px from the corner) at 1920 and
  not at 1100 (CP8.2.5: shown only where it fits beside the text column); rows 32 px in the order open, branch, push, changes, context; the toggle in the title bar and
  `native-ui.json`'s `details`; the git chip leaving while the card is up; Open in (`FixtureBackend::folder_ops`: `open t1 auto`,
  `open t1 vscode`), Push (one click only arms it, the second pushes; unconfirmed it disarms after `CONFIRM_WINDOW`; a success and a
  refused one as toasts, git read again; disabled with a reason without a branch, without an upstream, with nothing ahead), Changes
  opening the diff tab, sections leaving with nothing to say, long names; and `git_state` (the working tree's lines by kind of file, the upstream) and
  `push_upstream` against real repositories made with `git init` in a `athena_testdir` folder (a trunk, a feature branch, a bare
  `origin`). `athena_core` `git_review::tests::push_upstream_pushes_the_current_branch_to_its_upstream_and_nothing_else` (no
  upstream refused, `push.default=matching` and `push.followTags` in the repository's config ignored, a differently named upstream
  refused, a detached head refused; the remote is a local bare repository) and `credentials_in_urls_are_masked`. No test pushes
  to a real remote.
- `keymap.rs`: the JetBrains defaults, and **`no_two_actions_share_a_key_in_the_same_context`**, which registers every binding of the
  app (`keymap::bind_all`, Kit's included) in a headless app and fails on two actions with one key sequence in one key context;
  **`no_text_field_or_list_takes_a_commands_key`** fails when a narrower context (a text field, a list) binds a command's key, apart
  from the palette's and finder's `Ctrl+N` / `Ctrl+P`.
  `workspace_tests.rs`: the JetBrains keys at work (`Alt+1`, `Alt+0`, `Ctrl+Shift+A`, `Ctrl+Alt+S`) and the pane
  borders having no hover fill.
- `athena_core` `settings_tests::the_context_is_the_last_prompt_not_the_sum_of_a_turns_requests`: the context is the turn loop's last
  request, not the sum and not the review's row (finding 17).

### The details card, as t3code has it (CP8.2.5)

- `thread/header_tests.rs`, `mod details`: **the resize rule**: `fits_beside_lane` / `room_beside_lane` at the threshold (1344 px with the
  736 px column), the real column's right edge (`lane*` elements of the timeline) never to the right of the card's left edge, and
  `the_card_goes_and_comes_back_by_itself_as_the_panes_are_resized`, which opens and closes the right panel and the sidebar and resizes
  the window (`Window::resize` **and** `window.bounds_changed(cx)`: the test platform changes the bounds without telling the window)
  across the threshold both ways, then hides the card by hand and checks it stays hidden through all of it. **Hover shapes**: the
  split row's rectangle spans the button and the chevron, and `alpha(..)` of each part's painted background at rest, with the pointer
  on the label, on the chevron, on the one-part rows, and after it leaves (white at 8% in the dark theme). **Open in**: the label and
  accessible names ("Open in Zed", "Choose editor"), `menu_entries`, the open menu (`editor-menu-*` rows, the chevron kept lit, Escape,
  a choice opening the folder once, `Ctrl+O`).
- `gallery/details.rs` tests: the fills in **both** themes (black at 3.5% on light), the open menu under the row, the Changes tooltip's
  table (kinds in order, numbers aligned on their right edge, green and red). The story's states are `hover-label`, `hover-chevron`,
  `hover-branch`, `hover-changes`, `menu` (an `Interaction::Click`) and the two tooltips, in both t3code themes.
- `thread/change_kinds.rs`: every naming rule of the Code / Tests / Mocks / Generated / Docs sort, and its order. `settings/editor.rs`:
  which editor is the default and what it is called; `panel/data.rs`: where editors are looked for besides the `PATH`.

### Timeline: scrolling, folding, navigator, retry

- `thread/tests/timeline.rs` (a `ThreadView` in a real GPUI test window over the fixture backend): **scroll regressions**, each
  failing without its fix: a wheel step over long (over 4 KB) messages moves by about the step and never skips a turn (held text
  states and measurement readiness); a resize keeps the top row and the next wheel step is exact (`KeepAnchor`, the 2048 px
  overdraw); opening a block while following the end leaves it where it is (`pause_following`); a turn read back from the store
  keeps the reader's place (the in-place splice); rows above and below a toggled block do not move. **Fold**: the rule (10 lines,
  or the 80-column estimate), "Show more" / "Show less" by mouse and keyboard, the choice surviving scrolling away and a restart
  of the view, copy giving the full text. **Navigator**: one mark per prompt left of the lane, gone below two prompts or without
  the 48 px gutter, the hover card and a click, the keyboard (Up, Home, Down, Enter). **Retry**: on the newest prompt at once, on an
  earlier one only after "Retry anyway", a refused retry puts the rows back with a notice, reachable with Tab; "Retry anyway" at
  4.5:1 or more in both themes (`DestructiveOutline`). **Scrollbar**: the thumb at the bottom at the end and a fifth of the way
  down at row 40 of 200, small for a long thread (failing without `ROW_ESTIMATE`). **Scroll to end**:
  opaque ground from the theme's `card` token, an `input` edge that shows on it, role Button. (The pointer cursor cannot be read in a test: GPUI
  keeps the cursor request private; it is on the user checklist.)
- `thread/navigator.rs` unit tests: strip height, mark positions, the index under the pointer, the current mark, the fisheye,
  the card's width from the gutter (never over the text column; no card in a narrow gutter, also checked on the view).
- `thread/tests/tools.rs` `retry_of_a_prompt_whose_turn_changed_files_asks_first`: a retry that would forget a turn's file
  changes asks first even with no later turn.
- `athena_core` `turns::tests::a_retry_drops_everything_after_the_prompt_and_sends_it_again_with_its_image`: `Core::retry_prompt`
  against a real store and a mock provider: the rows after the prompt are gone from the store, the prompt is sent again with its
  typed text (not the expanded references) and its image. `a_retry_refused_after_its_cut_puts_the_conversation_back`: the
  turn cannot start after the cut (the provider gone): every row is back in the store and the runtime.
  `a_retry_of_a_row_that_holds_another_prompt_deletes_nothing`: a row whose prompt is not the text the view shows is refused.
- `panel/real_tests.rs` `a_turn_in_a_folder_with_uncommitted_changes_counts_only_its_own`: a real repository with staged, unstaged
  and untracked changes before the turn; the turn base (a tree made in a private copy of the index) leaves the folder, the index
  file (byte for byte) and the stash list untouched, and the "this turn" diff names only what changed after it.
  `a_turn_base_is_taken_with_no_commit_yet_and_in_a_conflicted_merge`: the two cases `git stash create` had no base for.
- Stories `thread-timeline` (folded, expanded, Retry on hover, the confirmation) and `thread-navigator` (rest, hover), both themes.
- **A sent message edited (CP11.17).** What can be lost is tested where it is done: `athena_tools` `checkpoints/edits.rs` (the log, all or
  nothing, a file changed since, undoing), `athena_core` `edit_prompt/tests.rs` (a real runtime and a mock provider that writes files:
  what the provider sees after the cut, the files back, checkpoints off, a file changed by hand, a subagent's writes, a turn that cannot
  start or ends before its prompt is stored puts everything back, what the question names, the app closed at each point of the cut
  (`next_start` opens the same data again)), `turns/retry_tests.rs` (every message shape
  is edited too), `athena_runtime` `a_turns_file_writes_are_logged_under_their_messages_and_can_be_undone`. The interface:
  `thread/tests/edit.rs` (the pencil and its reasons, the keys, the dimmed rows, the question, the rows at the turn's start, a refusal, an
  edit given back, a send that waits for its attachments, a cut made by another view), `composer/wiring_tests.rs` (files dropped on an
  open edit, an unsent edit across threads), `composer/real_tests/edit.rs` (on a real core: image and file go again, a refused edit removes nothing, a file goes
  back or stays). Story `thread-edit` (focused, unfocused, attachments, chips, question, menu), both themes.

### Selection, copy and menus

- `menu_tests.rs`: what each right-click target offers; drags in a card's output (past the visible
  lines, under live output), the menu with pointer and keys, Copy message, a field's menu, a rename
  under the menu, the approval command, the file view and "Copy contents". These need
  Kit's `TestAppContext` under a real `Root` (`gpui_kit::open_window` after `menu::init`): the menu
  layer is a root plugin and also follows the drag. The headless app (`testing::open_window`) has no
  `Root`, so no menu opens there.
- Aim a drag with `select::point_of(<the row's whole text>, byte)`.
- The clipboard in tests is the test platform's. Never write the real one from a test or script.
- `panel/fs.rs` `copy_contents_takes_the_whole_text_or_says_why_not`; `thread/tests.rs`
  `a_copy_button_changes_colour_while_it_is_held_down`. Stories `context-menus`, `tool-selection`.
- **Every body of the conversation** (CP11.10): `every_body_of_the_thread_selects_and_has_copy_and_copy_all` drags in each kind
  of body, then takes Copy, Copy all and Copy with nothing selected, and counts the open cards after it (selecting toggles
  none). A new kind of row or card body gets a line there.

### The left edge

- `thread/tests/left_edge.rs` (CP11.10): `every_kind_of_row_starts_on_one_left_edge` holds one of each row and measures its first
  glyph, icon or box against its lane (a new `RowKind` does not compile without a name there; give it an assertion too);
  `a_hover_fill_reaches_past_the_edge_and_is_not_cut` at three widths; the collapse of the notice about untrusted content.
- Story `thread-edge` (`rows`, `open`, `hover`), both t3code themes.

### Tool cards and activity indicators

- `thread/tests/activity.rs`: every card kind with a very long command, token and path at 420 and 900 px: the head and its icon
  column stay put, the opened card shows the call wrapped inside the lane; a finished command without output still opens; a
  running command's card open on its output by itself (twelve rows, then a scroll; closed again when done; closed by a
  click while it runs; open at the end when the user opened it; following the end until a wheel up in it, again after the wheel
  back down) and under a folded run; a script card (`run_script`); a progress event measures its row only when the height
  changed; the activity dots and how many animations ask for frames in each state (none when idle, over, or with
  animations off); the once-a-second redraw only while a clock counts; the work clock standing while an approval or a question
  waits; room beside a code block's language tag; a thread opened during its turn.
- `design/motion.rs`: a hidden window, "Show animations" off and a frozen phase draw still; the Windows setting is readable;
  every moving thing shares one clock (`probe::take_ticks`: ticks a second at the fastest pace drawn, none once still). The
  review added `a_running_turn_redraws_at_the_pace_of_what_moves`, `a_long_diff_line_wraps_inside_the_card` and
  `a_stopped_call_of_an_older_turn_does_not_run_again_when_a_new_turn_starts` to `thread/tests/activity.rs`.
- `athena_tools` `shell::tests`: the live relay's trailing event (output printed just before a command goes quiet arrives
  while it runs) and its bounded, whole-line tail. `live_tests.rs` (CP10.3) runs real children that print a line a second
  through `terminal` (Git Bash and PowerShell, a Python child that is not `-u`) and `run_script` (PowerShell, Python, bash) and
  asserts the first line is relayed well before the call ends; secrets masked in the relay; the throttle with output as fast as
  a script can print it; an unfinished line shown after 300 ms without cutting a character. `the_reproduction_table` prints
  the table (`-- --nocapture`).
- Stories `thread-activity` (thinking, producing, running, folded), `thread-live-output` (a command's live output: twelve
  rows with colours, waiting, a script) and `thread-tools-long`. The snapshot harness holds every
  animation at phase 0.4 (`motion::freeze`).
- One story alone while working on it: `SNAPSHOT_ONLY=<part of its name>` with the snapshot test (a Bash environment
  variable); the full run (`check.ps1`) must not have it set.

### Accessibility, keyboard, scaling and first run

All headless, in `cargo test -p athena` unless said:

- `a11y_tests.rs`: every observed element of every gallery story that is a control (by its role)
  has a name; every `.on_click` / `.on_mouse_down` in a view is on a design or Kit control, says
  `.control(` / `.named(`, or has `// a11y: <why>` above it. A new clickable `div` takes
  `design::a11y::AccessibleExt`.
- `keyboard_tests.rs` (the frame under Kit's `Root`, as in the app): Tab and Shift+Tab go round
  every control and back, each stop named; Enter presses the focused one; a question and the palette hold the focus and give it back.
- `scale_tests.rs`: no story gets a cut label at 100% or 150% that it does not have at 200%; the
  frame and every settings page fit a maximised 1920 x 1080 screen at 100/150/200%. Pictures to
  look at (not baselines): `cargo test -p athena --features snapshots -- --ignored
  other_scales` writes `<target>/snapshots/scale-100/` and `scale-150/`.
- `onboarding/tests.rs`: the first run on an empty temp data folder with a real core.
- Text sizes (v0.5.1, pixels per kind): `design/tokens.rs` (`text_sizes_are_pixels_per_kind_within_bounds`),
  `ui_state.rs` (the old percentages read as the pixels they drew with, the round trip, the bounds,
  `Ctrl+=` / `Ctrl+-` stepping), `workspace_tests.rs` (`the_text_size_keys_change_every_size_and_are_kept`:
  the keys, the open settings following, the debounced write; the frame at the smallest and largest
  sizes), `settings/tests.rs` (the steppers, Reset, the bounds, every page at both ends).
- `scripts/native/a11y-check.ps1` (not in `check.ps1`: it opens a window of our own instance):
  starts `athena --fixture` from `target\claude` with its data in `target\native-test` and
  reads the tree Windows UI Automation gets from that process; fails on a nameless control.

The headless window builds no AccessKit tree (GPUI asks the platform to switch it on); what the
tests read is each element's own role and name (Kit's test support). Narrator is checked by hand.

## Before you commit

```powershell
cargo build --workspace                       # the whole workspace builds
cargo test -p athena
cargo test -p athena_core -p athena_tools -p athena_memory -p athena_store -p athena_prompts
cargo test -p athena-acp                      # if the editor agent or the runtime changed
powershell -NoProfile -File scripts/native/check.ps1   # layout tests, snapshots, names and docs checks
cargo test -p <every crate you touched>
cargo test -p athena_runtime --test turns     # if the runtime changed
# live: the feature's check script, plus any check whose area you touched (all print "all ok")
```

Report results honestly in the commit body's **Checks:** paragraph: which tests and scripts ran
and passed, and anything you could not run.
