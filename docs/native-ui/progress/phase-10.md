# Phase 10 progress (Athena)

Worktree: `C:\Users\alexandros\repos\athena-n10`   Branch: native/p10-backlog   Base: aa3977d (`main`)

The plan is Phase 10 in [../PHASES.md](../PHASES.md). One section per checkpoint, newest last.

## CP10.1 — Context window, token numbers, requests row, tokens per second
Model: Sonnet 5.5 (subagent)

### The 750k, reproduced and explained

Reproduced first in `crates/core/src/context_tests.rs` (a mock provider whose reported prompt size
the test sets, the listed 1M window, then the app's own step: a daily limit saved and the model
facts forgotten). On the old code the meter read **before** the change `750000 / 1000000`, **after**
it `256000 / 256000` (full), and `usage_snapshot(id, Some(750_000))` also `256000 / 256000`.

What the 750k was: **one request's real prompt of the thread's own loop, not a stray number.**
Nothing else reaches `note_context`: subagents' usage is summed inside `delegate.rs`'s relay and
never emitted as the parent's `AgentEvent::Usage`; the background review and the compaction's
summary run on their own emitters; `Compacted` only feeds the meter for a user-asked `/compact`.
The running turn kept the 1M window in its options (fixed at turn start, rule 6), so compression
was not due: a third turn at 750k with a 1M window does not compact (checked in the reproduction).
"No visible compaction" was therefore correct. What was wrong was only the display: Settings
emptied the whole model cache after the limit change, `known_context` became `None`, the meter fell
back to `FALLBACK_CONTEXT` (256k) and `used.min(window)` clamped 750k to 256k, which looked like
"full". Setting the window by hand returned the 1M and with it the unclamped real number.
The footer's "6.3m in" and the card's "231.1k" are different things by design (sum vs last request).

What I could not prove: that the user's real session was exactly this (their data is not touched);
the arithmetic of the report (37 requests, 6.3M) does not fit one steady climb to 750k, so part of
the turn was probably smaller prompts. The mechanism above is what the code does.

### What changed

1. **Settings forgets less.** `crates/native/src/settings/backend.rs` (`apply`) no longer calls
   `forget_model_facts`. It reads the settings before the op and calls the new
   `Core::endpoints_changed(&before)` (`crates/core/src/settings.rs`): a removed endpoint's facts
   are dropped; an endpoint whose address or window changed is asked again in the background
   (`Core::refresh_model_facts`) and keeps its last known facts until the answer comes; a daily
   limit or activating an endpoint forgets nothing. `forget_model_facts` stays (a test uses it).
2. **The meter** (`crates/core/src/usage.rs`): `used` is no longer clamped to the window;
   `ContextUse::over()` says it is above it. The details card draws a full warning bar and names it
   "Context 750k / 256k (over the window)" (`context_label`, tooltip). The store's last row is still
   the fallback for a thread no turn has run in since the app started (see the reviewer list).
3. **Footer words** (`thread/work.rs`, `Usage::label`): "6.3M sent in total over 37 requests, 76k
   out" for several requests; a one-request turn keeps "12k in, 480 out". Tooltips as before.
4. **Requests row** in the details card under Context ("Requests", number; accessible name
   "100 requests"), from `Controls.requests` = `usage_snapshot(..).totals.calls`, read with the meter
   on every `CoreEvent::Usage`. Tooltip says subagents and the background review are counted and a
   compaction's summary and titles are not (they are not recorded in the `usage` table).
5. **Tokens per second** in the footer ("... · 100 tok/s"): `CoreEvent::Usage` has a new
   `seconds: Option<f64>` (the provider's timing, else the call's wall time, `None` if zero);
   `work::Usage::add` keeps timed output tokens and generation ms; only timed requests with output
   count in the ratio; no timing, no speed. `Recorded::Usage` carries `seconds`
   (`#[serde(default)]`, scrubbed to 1.0 in the recording test), and
   `crates/native/fixtures/thread-session.json` was regenerated with `UPDATE_FIXTURES=1` (a data
   fixture, not an image baseline).

No `sessions.db` schema change.

### Tests

- `cargo test -p athena_core`: 227 passed (new in `context_tests.rs`: the 750k case with a limit
  change, over-the-window, a changed address asked again and a removed endpoint forgotten, the
  usage event's seconds and the call count; `usage.rs`: `over()`).
- `cargo test -p athena_runtime --test turns`: 260 passed, 7 ignored.
- `cargo build --workspace --locked`: ok.
- `cargo test -p athena --lib`: 963 passed, 3 ignored (new: `work.rs` label and tok/s tests,
  `data.rs` `context_label` over the window, `gallery/details.rs` layout test of the Requests row
  and the over-the-window card, both themes; updated: header and composer tests for the new field).
- `scripts/native/check.ps1`: see below.

### Snapshot differences (`scripts/native/check.ps1`)

Result: `check.ps1` failed at the snapshots step only (names check ok, docs check ok). 6 images differ (3 stories x t3-light, t3-dark), not accepted (no UPDATE_Result: `check.ps1` failed at the snapshots step only (build and tests ok, names check ok, docs
check ok). No existing story changed. 2 new images (no baseline), not accepted, in
`C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\`:

- `thread-compaction-t3-light.actual.png` (new)
- `thread-compaction-t3-dark.actual.png` (new)

Two states each: `divider` (a history with the divider between two turns) and `live` (the two
status lines with the fold icon, the turn still running). A glance at the dark one: the rule,
icon, "Context compacted: 231.4k to 40.2k tokens · 8:50 AM" centred in the lane; the live lines
carry the icon, no emoji. The visual check decides the icon (`fold-vertical`).); the visual check and the reviewer decide. Directory `C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\`:

- `thread-live-t3-light.diff.png` and `thread-live-t3-light.actual.png`
- `thread-live-t3-dark.diff.png` and `thread-live-t3-dark.actual.png`
  Expected cause: 3891 / 3895 px, footer words (several requests) now "sent in total ... out".
- `thread-tools-footer-t3-light.diff.png` and `thread-tools-footer-t3-light.actual.png`
- `thread-tools-footer-t3-dark.diff.png` and `thread-tools-footer-t3-dark.actual.png`
  Expected cause: 15318 / 15334 px, same footer words.
- `thread-details-t3-light.diff.png` and `thread-details-t3-light.actual.png`
- `thread-details-t3-dark.diff.png` and `thread-details-t3-dark.actual.png`
  Expected cause: new `usage` state added to the story (image grew 5602x1102 -> 6214x1206), so the whole image differs; the existing states are unchanged by design (requests None).

### Docs

`docs/user/projects-and-threads.md` (thread details rows, what a turn used, tok/s),
`docs/user/data-and-troubleshooting.md` (over the window, the two numbers), `docs/user/settings.md`
(Requests row beside the Usage page), `docs/user/providers-and-models.md` (a daily limit leaves the
window alone), `FEATURES.md`. GAPS.md had no item for this.

### Deviations

- The plan says the footer for several requests reads "6.3M sent in total over 37 requests, 76k
  out"; a one-request turn keeps the old short words (no "sent in total" for one request).
- `Controls` gained `requests`; `thread/details.rs`'s `ROW` became `pub(crate)` for the test.
- A new gallery state `usage` was added to the `thread-details` story rather than changing the
  existing ones (so none of their baselines change).

### For the reviewer

1. The 750k explanation is derived from the code and a reproduction, not from the user's session.
   Check you agree that "a real prompt hidden by the clamp" is the answer.
2. `usage_snapshot`'s fallback for a thread no turn has run in since start is still the store's
   last `usage` row, which can be a subagent's or the review's prompt (the table has no purpose
   column; a schema change was out of bounds). The plan's "never a number that was not the loop's
   own request" holds for every thread with a turn since start only.
3. A running turn's window is fixed at its start; after a window change mid-turn the meter shows the
   new window while compression still uses the old one until the next turn (rule 6). Fine?
4. `endpoints_changed` refreshes only on a changed address or window; a new API key alone does not
   re-ask (the 60 s "silent" mark is cleared only in `refresh_model_facts`). Also: the refresh does not
   publish an event, so the meter shows the new window at its next normal refresh.
5. ACP: `context_used` can now exceed `context_max` in the editor's status (percent is still capped).
6. `Usage::add` counts a request's seconds only when it also had output tokens.
7. Rule 5: `usage_snapshot` runs in the Backend's `controls` (a background call, as before);
   `refresh_model_facts` spawns on the core's runtime and blocks nothing.
8. A user guide wording check: "under the last reply of a turn" for the footer line.

### Visual check (Haiku 5.5)

- thread-live-t3-light: expected: footer words changed to "1.2k sent in total over 12 requests, 120 out · 10 tok/s · 6.4s", bottom-left of the footer row (about y 452 of 504); nothing else moved.
- thread-live-t3-dark: expected: same footer words change, same position.
- thread-tools-footer-t3-light: expected: footer line under the "2 changed files" card changed to the new words with tok/s; diff is red only on that line.
- thread-tools-footer-t3-dark: expected: same footer change as light.
- thread-details-t3-light: expected: Requests row added under Context in the cards (100, 37, 1); the 750k / 256k bar is orange; the image grew, so the whole diff is wide. Existing cards unchanged.
- thread-details-t3-dark: expected: same as light, judged from the diff only (the actual was not opened).

### Review (Opus 5.5)

Verdict: sound; four fixes, no scope added. `main` had not moved (`aa3977d`), nothing to merge.

The 750k explanation holds. A turn's window is fixed in its `TurnOptions` at start (rule 6), so the
turn the user watched kept its 1M and had no reason to compact; and a *new* turn would not have run
at the 128k default either, because `ensure_model_facts` asks the endpoint again before every turn
(`turns.rs`), refilling the emptied cache. So the only wrong thing was the meter: no window (256k
fallback) plus the clamp. Nothing else reaches `note_context` (checked: subagents relay usage inside
`delegate.rs`, review and compaction have their own emitters). The reproduction test exercises the
real path (mock provider, limit saved, `endpoints_changed`, next turn's options).

Review focus, point by point:
- Rule 6: no change touches a running turn; `endpoints_changed` and `refresh_model_facts` change
  only the facts cache, read by the next turn's options and the meter.
- Rule 5: `usage_snapshot` runs in the Backend's `controls` (background, as before); Settings'
  `apply` runs on GPUI's background executor. `refresh_model_facts` read `config.json` and the
  keyring inside its tokio task; moved before the spawn (fix 3), only the HTTP call is async.
- Footer and meter on a one-request turn: they did **not** agree. The footer spelled tokens with
  the diff's `compact_count` ("25k"), the meter with `format_tokens` ("25.1k"); the same 231.1k
  read "231k" below a reply. Fixed (fix 1).
- Steps 1-5 done; layout test, gallery state `usage` and its snapshot for the Requests row; ACP
  tests green.

Fixes:
1. `work::Usage::label` spells tokens with `format_tokens`, the meter's spelling ("12.3k in, 480
   out"; "6.3M" with no suffix trick). A test asserts the footer and `context_label` say the same
   number. User guide and FEATURES.md examples updated.
2. A new API key alone: keys live in the keyring, so `endpoints_changed` cannot see one; an
   endpoint that had no key was marked "silent" by the turn before and would not be asked for 60 s.
   `endpoints_changed` now clears the silent mark of every endpoint that stays (as the old
   forget-all did) without forgetting any facts. Unit test for the cache's per-provider forgetting
   and clearing (`a\n` vs `ab\n`).
3. `refresh_model_facts`: blocking reads before the spawn (above).
4. Settings' `apply` read `config.json` before every op; now only before an endpoint op.

Left, and why:
- The meter's fallback for a thread with no turn since the app started is still the store's last
  `usage` row, which may be a subagent's or the review's prompt: the table has no purpose column and
  a schema change is out of bounds (rule 4). A turn corrects it on its first request.
- ACP: `context_used` may now exceed `context_max` in `usage_update`. Checked: the editor agent
  only passes the two numbers through (`translate.rs`, no arithmetic, `context_percent` capped), so
  nothing breaks; the editor shows the honest number. Not clamped on purpose.
- A refresh publishes no event; the meter shows a new window at its next read (a turn's usage, a
  thread switch). Acceptable for a background answer.
- After a window change mid-turn the meter shows the new window while the turn compresses against
  its old one until it ends: that is rule 6, as intended.

Snapshots: the six differences accepted (`check.ps1 -Update`) after reading the actual images; the
footer values in the stories (1.2k, 120) spell the same either way, so fix 1 changes no image.

## CP10.2 — A thread stays in the project it was started in
Model: Sonnet 5.5 (subagent)

### Root cause, as planned (confirmed in the code)

A thread of a project with a folder was placed by folder alone (`project_for_path`: longest
matching folder, ties to whichever `max_by_key` keeps), and membership in `projects.json` was
written only for scratch threads and branches. The runtime's prompt did the same.

### What changed

- `Core::create_session_in(new, project)` (`crates/core/src/sessions.rs`): creates the thread and
  records `ProjectData::set_member` for it. `create_session` is `create_session_in(.., None)`.
  The native Backend's `create_thread` uses it for every project with a folder
  (`model/backend.rs`). No `sessions.db` change.
- `Runtime::create_session_in(.., project)` builds the frozen prompt with that project's
  folders. For rebuilds (model switch, compaction, subagent base prompt) the runtime asks a lookup
  the core installs once (`Runtime::set_project_lookup`, session id to project id, reading
  `projects.json`), so a rebuilt prompt keeps naming the same project's folders.
  `PromptSource::build` uses the recorded project, else `project_for_path`.
- A branch working in its parent's folder takes the parent's project, now also for its prompt.
- Move to a project with a folder: `move_session` still clears the membership (its own
  contract), and the Backend records the chosen project again afterwards, so a project sharing
  the folder does not take the thread.
- Threads made before this (no entry) keep today's placement; nothing is migrated.
- Docs: user guide `projects-and-threads.md`, FEATURES.md line. GAPS.md has no item for this.

### Tests

- `sessions/tests.rs::a_thread_stays_in_the_project_it_was_started_in`: two projects, one folder;
  threads made in each plus one made the old way; the prompts name the right folders; membership
  survives a restart (new `Core`), the old-style thread has none; a model switch keeps the
  second's folders in the rebuilt prompt.
- `projects.rs::two_projects_with_one_folder_place_a_thread_by_its_record`: the sidebar tree
  places each thread in its recorded project.
- `cargo test -p athena_core`: 230 passed (once `settings_tests::usage_counts_generation_speed_and_the_quota`
  failed at `quota.unwrap()` in the first full run and passed on the rerun and on the next full
  run; not touched by this change, looks like a flake on the ledger's day or timing).
- `cargo test -p athena_runtime --test turns`: 260 passed. `cargo test -p athena --lib`: 963
  passed. `cargo build --workspace --locked`: ok.

### For the reviewer

1. Moving a thread to a project with a folder: I record membership after `move_session`, but the
   thread's frozen prompt still names the folders of the project it came from (as before this
   change; moving does not rebuild the prompt). Plan said "moving updates it" only for membership.
2. Two writes of `projects.json` per move (clear, then set). Harmless, not atomic as a pair.
3. The runtime reads `projects.json` on every prompt build through the lookup (a small file; builds
   are rare: session creation, model switch, compaction, subagent).
4. A thread whose project is later edited to drop the shared folder stays a member (by choice),
   which is the intent; delete of a project prunes it (existing).
5. The create path for "No project" and for projects without folders is unchanged.
6. The settings_tests flake above: please rerun once.

### Snapshots and checks

`scripts/native/check.ps1`: all ok (build, layout tests, snapshots, check-names, check-docs).
Snapshot differences: **0** (no `.diff.png` / `.actual.png`); no UI is drawn differently. No baselines accepted.

### Review (Opus 5.5)

Verdict: the change does what CP10.2 asks; three things fixed, nothing left open in scope.

Steps, checked in the code:

1. Membership: `create_thread` records it for every project of the user's (with a folder through
   `create_session_in`, without one through `create_scratch_session`, as before); a move records
   it; `delete_project` prunes it (`forget_project`, unchanged); a branch in its parent's folder
   takes the parent's.
2. Prompt: `PromptSource::build` takes the recorded project, else `project_for_path`. The frozen
   prompt is built once at creation with the chosen project; rebuilds happen only where they
   already did (model switch, compaction, a subagent's base prompt) and name the same project, so
   nothing changes mid-session beyond what those points already rewrite (rule 6). A folderless
   project yields no project block (the builder drops one with no folders), so scratch threads'
   prompts are unchanged.
3. No migration: a thread with no entry is placed and prompted by folder (the test's
   `old_style`). No `sessions.db` change. The lookup reads `projects.json` only from blocking code
   (`start_turn`, `compress`, `set_session_route`, `create_session_in`, all sync and reached from
   blocking contexts already doing store work), so rule 5 holds.

Findings and fixes:

- **Junk membership for automatic groups.** `create_thread` and Move passed any sidebar id as the
  project, and an automatic repository group's id is its folder path: every thread started in or
  moved to one got a `sessions` entry naming a path. Harmless to placement (an unknown id is
  ignored) but it grows `projects.json` and is not what the plan meant. Now only an id among
  `core.projects()` is recorded (`model/backend.rs`).
- **Two writes and a window on move.** `move_session` cleared the membership, then the Backend
  set it again: between them a snapshot could place the thread by folder (in the other project),
  and a failure left it there silently. Now `Core::move_session_in(id, folder, project)` writes
  once (the old `move_session` is it with `None`), and a failed write is logged. Test added to
  `a_thread_stays_in_the_project_it_was_started_in` (move into the second, then a plain move
  clears it).
- **File read under the session record's lock.** `prompt_rebuild` and `child_base_prompt`
  called the lookup (a `projects.json` read) while holding `open.record`; now the id is copied
  out and the lookup runs after the lock is dropped.
- Docs: `project_data.rs`'s header and `members()` said membership was for folderless projects
  only; corrected.

Left, by choice:

- A moved thread's frozen prompt still names the project it came from until its next rebuild (as
  before this change: a move never rebuilt the prompt; rule 6).
- A thread put in a folderless project while working in another project's folder gets no
  project block on a rebuild (it used to name the folder's project). It follows the sidebar; the
  agent still has its working folder.
- `settings_tests::usage_counts_generation_speed_and_the_quota`: passed 8 of 8 reruns here. It is
  pre-existing and not from this change: `Ledger::configure` hands the limits to the ledger thread
  over a channel and the test reads `ledger().usage()` at once, so a slow thread loses the race.
  Cheap to make deterministic (await `ledger().snapshot()`, a round trip through the same channel,
  before reading); not done here (outside CP10.2).
- `/code-review high` ran against the main checkout's last commits (the Phase 10 plan), not this
  diff; its findings are about later checkpoints' plans (CP10.1, 10.4, 10.6, 10.9 to 10.11) and
  were not acted on here.

After the fixes: `cargo test -p athena_core` 230 passed; `-p athena_runtime --test turns` 260
passed (7 ignored); `-p athena-acp` all passed; `-p athena --lib` 963 passed; `scripts/native/check.ps1`
all ok (snapshots unchanged, none accepted; check-names and check-docs ok).

## CP10.3 — Live output of running commands
Model: Sonnet 5.5 (subagent)

### Reproduction (step 1)

Done at the tools level with real children and an `Emitter` (`crates/tools/src/live_tests.rs`,
`the_reproduction_table`, run with `-- --ignored --nocapture`), before any change: each call prints
a line a second for about four seconds; "live" = the first line is relayed at least 1.5 s before the
call ends. Third column after the change in brackets.

| Call | Live before | Events before | First line shown before (of 4.1 s) | After |
|---|---|---|---|---|
| `terminal`, Git Bash, a counting loop | yes | 5 | 0.1 s | yes |
| `terminal`, Git Bash, a Python child (no `-u`) | **no** | 1 | 4.1 s (buffered by the child) | yes (0.1 s) |
| `terminal`, PowerShell host, a counting pipeline | yes | 4 | 0.4 s | yes |
| `run_script` bash | **no** | 0 | never | yes (0.1 s) |
| `run_script` powershell | **no** | 0 | never | yes (0.2 s) |
| `run_script` python | **no** | 0 | never | yes (0.1 s) |
| `terminal` background=true (the start call) | n/a | 0 | returns at once | unchanged |
| `process_manage wait` on a background process | **no** | 0 | never | unchanged (see reviewer 3) |

So the plan's two suspicions were right: `run_script` had no relay at all, and a Python child
buffers into a pipe. The PowerShell host needed no per-line flush: it already flushes per line in
both paths (measured), so no driver change was made there.

### What changed

1. **Tools.** `shell::LiveRelay` (new, wraps the existing `Relay` throttle and the emitter) is used
   by `terminal` and `run_script`. `run_script` reads its pipes through `read_capped(.., relay)`:
   whole lines, masked with the script's own rule (`redact_output`), a line left unfinished 300 ms
   is relayed as it is (never cutting a character), a timer flushes the throttled tail while the
   script is quiet. PowerShell's stderr is not relayed (CLIXML); python/bash stderr is.
   `PYTHONUNBUFFERED=1` is in `shell_env`, so every process the agent starts has it.
2. **Native.** `run_script` is a `ToolKind::Command` card (title the first line of the code,
   language as subtitle, stderr shown after the output). A running command's card is open by itself
   (`ToolEntry::shown_open`: user-opened, or running and not `closed_live`): 12 rows
   (`LIVE_LINES`), ANSI colours as before, the list follows the end until a wheel up inside it
   clears `ToolEntry::pinned` (set again when the wheel comes back to the bottom), "Waiting for
   output..." before the first line. A click while it runs closes it (stays closed while it
   runs); at the end it closes unless the user had opened it. The old closed-card 5-line preview
   (`live_preview`, `PREVIEW_LINES`) is gone. A progress event measures its row again only when
   the number of rows shown changed (`ToolCard::progress` returns that), so with 12+ lines a
   progress event costs one repaint and no measuring.
3. **Live check** `scripts/perf/native-live-output-check.ps1` (listed in `scripts/perf/README.md`),
   with `mock_llm.py` "please count terminal|script" and `dev_send.rs` printing what the command
   cards show. Ran: **ok** (lines grew 1..6 while running, open=true, finished card Done, 6 lines,
   closed, for both tools).
4. Docs: `docs/user/getting-started.md`, FEATURES.md, GAPS.md (3.14), PITFALLS.md, TESTING.md,
   `scripts/perf/README.md`. No `sessions.db` change.

### Tests

- `cargo test -p athena_tools`: 393 passed, 2 ignored (new `live_tests.rs`: 10 tests: every row of
  the table asserted, a secret masked in the relay for `run_script` and `terminal`, the throttle
  with output as fast as Python prints it, an unfinished line and whole characters).
- `cargo test -p athena_core`: 230 passed. `-p athena_runtime --test turns`: 260 passed (7 ignored).
  `-p athena-acp`: all passed. `cargo build --workspace --locked`: ok.
- `cargo test -p athena --lib`: all passed after fixing `menu_tests`'s selection test (the card is
  open by itself now: it asserts the body is there and holds the lines in `output-held`); thread
  tests: 399 passed. New in `thread/tests/activity.rs`: open by itself, 12 rows then scroll, closed
  at the end; follow the end / wheel up / wheel back; user closes and reopens; progress measures
  only on a height change; script card. Old preview tests replaced; `tools.rs` live tests no longer
  click to open.
- `scripts/native/check.ps1`: build, tests, names, docs ok; snapshots failed as expected (below).

### Snapshot differences (none accepted), in `C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\`

Changed (expected: the running command's card is open on its output now, and its old 5-line
preview is gone):
- `thread-tools-group-t3-light.diff.png` / `.actual.png`, `thread-tools-group-t3-dark.diff.png` / `.actual.png` (the "group-running" state)
- `thread-activity-t3-light`, `thread-activity-t3-dark`, `thread-activity-delta` (each `.diff.png` and `.actual.png`): the "running" and "folded" states

New story `thread-live-output` (no baseline; states long, waiting, script):
- `thread-live-output-t3-light.actual.png`, `thread-live-output-t3-dark.actual.png`, `thread-live-output-delta.actual.png`

Total: 5 changed, 3 new. (`thread-tools-command` did not change: its running state was already open.)

### Deviations

- No PowerShell flush code (measured not needed).
- `process_manage wait` is not streamed (GAPS 3.14).
- The closed 5-line preview was removed instead of kept for a user-closed card.
- The reproduction is at the tools level (real children); the full-app confirmation is the live check run after the change.

### For the reviewer

1. Confirm removing the closed preview: a card the user closed while running shows only its head.
2. A click on the auto-open card closes it; to keep it open at the end the user closes and opens it again. Alternative: treat a click as "pin open". Your call.
3. `process_manage wait` (and a card for it) is the same shape of gap, left in GAPS 3.14; the user's "after a minute the whole output" could also have been that.
4. `PYTHONUNBUFFERED=1` applies to every child, also user commands in the agent's shell (harmless; Python only).
5. Secrets: the relay masks per line/chunk; a secret split over two lines can flash (as before, the result is masked whole). Tests cover `sk-proj-` keys for both tools.
6. Follow/pin is decided in the list's wheel listener only (scrollbar drags and keys do not clear it).
7. A folded group shows up to 3 running cards, each now 12 rows tall.
8. rustfmt: the tools crate is not rustfmt-clean at baseline (309 hunks); only `live_tests.rs` was formatted.
9. The Windows `ping`-based waits and the 30 s of the live tests: `live_tests.rs` takes about 60 s serially (the table test is ignored).

### Visual check (Sonnet 5.5)
- thread-tools-group-t3-light: expected | the group-running state (3rd panel) shows the printf card open: spinner row, bordered body with copy icon top right, command line, 12-row window ending "running 1 more...", green "pass"; the card sits above Read/Searched/Edited rows with no overlap; the other panels are unchanged.
- thread-tools-group-t3-dark: expected | same as light; ANSI green and the dark code surface are legible.
- thread-activity-t3-light: expected | the running panels (3rd, 4th) show "$ cargo build/test --workspace" open: head row with spinner and chevron, bordered body, command echo, 6 lines, green "Finished", brown "warning", dots below; the old 5-line preview is gone; the first two panels are unchanged.
- thread-activity-t3-dark: expected | same as light; yellow warning and green Finished are legible on the dark surface.
- thread-activity-delta: expected | same as the others on the delta palette (blue-grey surface); colours legible, spacing identical.
- thread-live-output-t3-light: expected | long: tick 40 to 51 (12 rows, brown "slow" ticks, scrollbar at the end); waiting: "Waiting for output..." in the open card; script: python card with code lines, subtitle "python", steps 49 to 59 plus a red "warning:" line (12 rows).
- thread-live-output-t3-dark: expected | same states; yellow and red ANSI colours are legible; the card border and surface are consistent with the tool cards.
- thread-live-output-delta: expected | same states on the delta palette, legible.
- thread-details-t3-light (baseline): expected | the Requests row under Context ("Requests" left, number right-aligned, same size and rhythm as Context); 750k / 256k shows a full orange bar.
- thread-details-t3-dark (baseline): expected | same; the orange bar and the right-aligned numbers are legible.
- thread-live-t3-light (baseline): expected | the footer reads "1.2k sent in total over 12 requests, 120 out · 10 tok/s · 6.4s" on one line, aligned with Retry and Branch from here.
- thread-live-t3-dark (baseline): expected | same as light.
(The module header names t3code's TimelineWorkEntryRow only for what a row says, not for the live card layout.)

### Review (Opus 5.5)

Verdict: sound; the card and both relays do what CP10.3 asks. Two fixes in `run_script`'s relay,
nothing added beyond the checkpoint. `main` had not moved, nothing to merge.

Review focus, with evidence:
- **Secrets in the relay.** `terminal` masks each chunk with the command's rule, and its chunks are
  whole lines (`run_bash`/`run_powershell` call `on_chunk` per line); `run_script` masks whole lines
  with the script's own rule. A secret is one token, never split by a newline, so a line-wise relay
  masks it; it can only be split where an unfinished line is relayed (a 300 ms pause, or the new
  16 KB cap below, in the middle of a key), and then only the relay can show it: the result is masked
  whole. Tests: `a_secret_a_script_prints_...` and `a_secret_the_terminal_prints_...` (both tools).
- **Throttle.** One `Relay` per call behind a mutex; `due()` sets `last` under the lock, so the
  two pipe tasks and the timer cannot send two events inside 500 ms or out of order.
  `a_script_printing_as_fast_as_it_can_is_throttled` asserts at most one event per 500 ms (+3).
- **Re-measuring.** A progress event re-measures its one row only when the rows shown changed
  (`ToolCard::progress`'s return), so past twelve lines it is a repaint. GPUI's list lays out the
  visible rows every frame anyway (`gpui-pre` `list.rs`, `layout_items`); the re-measure is for the
  scroll anchor (PITFALLS). It never re-measured every row, before or after.
- **Process exit while a flush is pending:** the read tasks are awaited (5 s, then aborted) before
  the result; what the throttle still holds is not sent, the result replaces it. No event can
  follow the result except from an aborted task, which sends nothing more.
- **Panics on user data:** none found (`whole_chars` indexes inside `len`, lossy decoding).
- The card: open by itself, twelve rows, ANSI, follows until a wheel up, closes at the end unless
  opened by the user; tests in `thread/tests/activity.rs` and the live check. A folded group shows up
  to three running cards of twelve rows: tall but bounded; kept.
- Rules: no blocking work on a worker (the relays are pipe reads and a regex per line); no
  `sessions.db` change; nothing copied in; views read the model only.

Fixes:
1. **An unfinished line was held forever under steady output.** `read_capped` relays a partial line
   only after 300 ms of quiet; a progress bar redrawn with `\r` and no newline, printing without a
   pause, was never relayed and grew `pending` without bound until it ended. Now a partial line over
   16 KB (`PARTIAL_LINE_MAX`) goes out at once. Test `a_long_line_without_a_pause_is_relayed_before_its_end`.
2. **A byte that is not UTF-8 held everything after it.** The partial cut used `valid_up_to()`: a
   code-page byte (`é` as 0xE9) in an unfinished line stopped the relay at it until a newline came.
   `whole_chars` now holds back only an unfinished character at the very end; other bytes go out
   (replaced when shown). Test `an_unfinished_character_is_held_and_bytes_that_are_not_utf8_go_out`.
3. Small: the relay decided its masking rule (lower-casing the whole script) on every piece; it is
   decided once now (`output_source`).

Accepted as built (the implementer's questions):
1. The closed 5-line preview is gone: a card the user closed shows its head only. That is what
   closing means; the running group header still says it runs.
2. A click on the auto-open card closes it, a second click opens it for good (open at the end).
   Kept: a click that did nothing visible ("pin") would read as broken.
3. `process_manage wait` not streamed: acceptable, it is a different tool shape (a wait over a
   process started earlier) and it is in GAPS 3.14 and the changelog.
4. `PYTHONUNBUFFERED=1` for every child: harmless, documented in PITFALLS.

Left, and why:
- A selection held in a live card adds the "New output is waiting" note without a re-measure when
  the row count is already twelve; the row is laid out again on the next frame (GPUI's list does),
  so at worst the scroll anchor moves by one line once. Not worth model access to the selection.
- `sandbox::tests::msys_programs_do_not_start_at_low` fails here **and on `main`**: MSYS `echo.exe`
  now runs at Low integrity on this machine (a Git for Windows or Windows change). It pins outside
  behaviour, not this checkpoint's; left for the user (update the pin or the sandbox note).

After the fixes: `cargo test -p athena_tools` 393 passed, 1 failed (the MSYS pin above), 3 ignored;
`-p athena_core` 230; `-p athena_runtime --test turns` 260 (7 ignored); `-p athena-acp` all;
`-p athena --lib` 967 (3 ignored). `scripts/native/check.ps1 -Update` accepted the 5 changed and 3
new images the visual check called expected; it also rewrote `thread-navigator-t3-dark` and
`thread-t3-dark`, which were restored (a plain `check.ps1` then passed with them: all ok, names and
docs ok). `scripts/perf/native-live-output-check.ps1`: ok (both tools, lines 1 to 6 while running,
open; closed with six lines at the end). Docs for the window: CHANGELOG 0.5.4 (unreleased), the
checklist below, PHASES status; FEATURES, GAPS (3.14) and the user guide were already true; the
`athena` skill names no path or command this window changed.

## Windows 1 and 2 (v0.5.4): the user's checklist

In the app built from this branch (after the merge, your usual build). Items 1 to 10 are window 1
(CP10.1 to CP10.3); 11 to 20 are window 2 (CP10.4 to CP10.6), which ships in the same v0.5.4.

1. **Context meter after a limit change.** In a thread whose model has a large window (e.g. 1M),
   send a message, open the thread details (the context meter), then **Settings ▸ Budget and limits
   ▸ Daily request limits** (or **Settings ▸ Providers ▸ Edit**), change the endpoint's daily request
   limit, close Settings. The meter keeps the same window (not 256k)
   and the same used number.
2. **Over the window.** If a thread's last request is larger than the window, the details read
   "Context ... / ... (over the window)" with a full orange bar, not a clamped full bar.
3. **Footer words.** After a turn with several model requests, the line under the last reply reads
   "X sent in total over N requests, Y out · Z tok/s · time"; a one-request turn reads "X in, Y out".
   The meter's number and the footer of a one-request turn spell the same figure.
4. **Requests row.** The thread details show **Requests** under **Context** with a number; its
   tooltip says what is counted.
5. **Two projects, one folder.** Make a second project on the same folder as an existing one, start
   a thread in the second and send a message: it stays under the second project (also after a
   restart). Move it to the first (right-click ▸ **Move to project**): it shows there.
6. **Live output, terminal.** Ask the agent: "run a PowerShell command that counts to 20 with a
   one-second sleep". The card opens by itself, shows "Waiting for output..." then the lines as they
   come, at most twelve with a scroll; when it ends the card closes to its usual one-line head.
7. **Scroll up while it runs.** In a long run, wheel up inside the output: it stops following; wheel
   back to the bottom: it follows again.
8. **Close / keep open.** Click the running card's head: it closes and stays closed while it runs.
   Click it again: it opens and stays open when the command ends.
9. **A script.** Ask for "a Python script (run_script) that prints a line a second for ten seconds":
   its card is a command card (first code line as title, "python" beside it) with live output; a
   script that writes to stderr shows it after the output when done.
10. **A Python program from the terminal** (`python -c "..."` printing with sleeps) shows its lines
    live too, not only at the end.
11. **Navigator over a long thread.** Open your longest thread (more than a page of messages). The
    marks at the right edge of the conversation start at the very first message you typed, not at
    the first one loaded. Hover the topmost mark: a card shows that message's first words. Click
    it: older messages load (a moment) and the view lands on that message.
12. **Compaction divider.** In a thread with some history, type `/compact` and send. When it is
    done, the conversation shows a thin line "Context compacted: X to Y tokens · <time>" where it
    happened; reopen the thread later (or after a restart): the line is still there. While it
    compacts, the status lines carry a fold icon and no emoji.
13. **Approval in Auto mode, short.** Set the mode to **Auto** and ask: "delete the build folder
    with rm -rf build" (in a scratch project). The question drawer shows the command, then
    **Agent says:** (what the agent says it does, when it gave one) and **Flagged:** recursive delete,
    each on one line. Deny it.
14. **Details.** In a thread that read a web page first (ask it to fetch any page, then to run
    `rm -rf build`), the Flagged line ends "(untrusted content read)" and a **Details** toggle
    opens the whole reason with the pages read. **Always allow** names only "recursive delete".
15. **Check for updates, nothing on its own.** Start Athena and open **Settings > About**: the
    **Updates** card says "Check for updates" and nothing has been asked yet (no network until you
    press). Press **Check for updates**: "Asking GitHub...", then, with v0.5.4 itself the newest
    release or not yet published, "Athena is up to date" ("You have the latest release" or "This
    build (0.5.4) is newer than the latest release"). Offline, it reads "Could not update" with a
    reason and **Try again**.
16. **Download and install: honestly, not before a newer release exists.** The Download and
    **Install and restart** steps need a published release newer than the running build, so they
    cannot be tried against GitHub until v0.5.4 is published (and then only from a build that is
    older than it). What you can do now: the tests (wiremock GitHub: newer, same, older, missing
    file, bad hash, failed download) and `scripts/perf/installer-update-check.ps1` (a scratch
    install that the installer updates while Athena runs; it refuses to run if Athena is installed
    on this machine). After publishing v0.5.4, optionally: build this branch with the version in
    `crates/native/Cargo.toml` set to 0.5.3 (do not commit it), run it with
    `ATHENA_HOME=<a scratch folder>`, press **Check for updates**: "0.5.4 is available" with the
    release notes (headings in bold, not larger than the title) and **Download**.
17. **Download.** Press **Download**: a bar and "Downloading 0.5.4: X MB of Y MB (N%)"; close
    Settings and reopen it: still going. Then "0.5.4 is ready to install", and the scratch data
    folder's `updates` holds `Athena_0.5.4_x64-setup.exe` and its `.sha256`, nothing else.
18. **Install and restart.** Press it: a question "Install 0.5.4 and restart?"; **Cancel** changes
    nothing. Press again and accept: Athena closes, the installer opens on its progress page (no
    welcome, components or folder pages), waits for Athena to be gone, installs over your installed
    folder and ends on a page with **Start Athena** ticked; finish, and Athena 0.5.4 starts with your
    threads.
19. **The installer waits.** With Athena open, run any Athena installer by hand: its progress page
    says "Waiting for Athena to close..." for up to 20 seconds; close Athena within that time and it
    goes on by itself; leave it open and it asks Retry/Cancel as before.
20. **The real first update** is the next release after v0.5.4: from 0.5.4, **Check for updates**
    should offer it, download it, and install it as in 17 and 18 (RELEASING.md lists the asset
    names the button relies on).

## CP10.4 — The message navigator over the whole thread; compaction shown in the timeline
Model: Opus 5.5 (subagent)

### What changed

1. **The index (step 1).** `athena_core::transcript::user_messages(messages, cwd)` and
   `Core::user_messages(id)` (`crates/core/src/sessions.rs`): every typed message as
   `UserMessage { row, text, at_ms }`, oldest first, the text as the thread shows it (pre-injected
   context left out, `@` attachments as their file names when there are no words, a skill as its
   command), cut to 200 characters. A store read, not the runtime (the session is not woken).
   The app reaches it through `Backend::user_messages` (Core and fixture backends); the model
   reads it on the background executor when the thread opens, after a turn ends and after a
   reload (`ThreadModel::read_index`, a generation drops a late answer).
2. **The marks.** `ThreadModel::marks()` returns `Mark::Unloaded { row }` for every index entry
   older than the first loaded user row that has a stored row (only when `start > 0`), then
   `Mark::Loaded { key, ix }` for the loaded user rows (live prompts included). The navigator
   (`view.rs`) draws from it; `navigator::current_index` and `turn_visible` take
   `&[Option<usize>]` (an unloaded mark is above everything; the last unloaded one owns the loaded
   rows before the first loaded prompt). An unloaded mark's card shows its first words only
   (`mark_card`, no reply: it is not read).
3. **The jump (step 2).** `ThreadModel::jump_to(&Mark)` / `jump_to_message(row)`: a loaded row
   scrolls as before (`scroll_to_row`); otherwise older pages are read until the row is in, each
   page twice the last (`page_size << pages`, at most `<< 4`, `JUMP_PAGES_MAX`), then it scrolls
   there. A jump waits for an older page already being read; a failed read or the start of the
   history ends it; a row that is not in the history reads nothing. CP10.7 can call
   `jump_to_message`.
4. **The divider (step 3).** `MessageEntry` gained `compaction: Option<Compaction>` (sizes from the
   marker compression already stores, `athena_runtime::compress::notice`); no table, no schema
   change. `items_from_entries` turns that entry into `HistoryItem::Compaction` (closing the turn
   before it, so its footer stays above) instead of an assistant reply holding the summary;
   `RowKind::Compaction` draws a rule, the fold icon, "Context compacted: 231.4k to 40.2k tokens"
   and `· 6:25 PM` (`view::compaction_row`, `data::compaction_label`). After a turn that compacted,
   the reload (`turn_in_place`) brings the divider in above the turn's prompt, unless the row above
   is already one (a `/compact` followed by a turn).
5. **The live notice.** The core's four compaction lines lose the emoji and the check mark
   (`crates/core/src/stream.rs`: "Compacting context — ...", "Context compaction complete — ...",
   "Context compacted — the conversation is now about N tokens."): the ACP agent shows those words
   as they are. `RowKind::Notice` has `compaction: bool` (status kinds `compacting` / `compacted`)
   and draws Lucide `fold-vertical` (`view::COMPACTION_ICON`, added to `design/icons.rs`).

No `sessions.db` schema change.

### Tests

- `cargo test -p athena_core`: 231 passed. New: `transcript::tests::the_user_index_lists_typed_messages_with_their_rows_and_first_words`;
  the `/compact` test now checks the history's compaction entry (sizes, at the end) and the index
  (rows equal the history's user rows); `stream.rs` checks the lines carry no emoji.
- `cargo test -p athena_runtime --test turns`: 260 passed, 7 ignored.
- `cargo test -p athena-acp`: 89 + 68 passed.
- `cargo build --workspace --locked`: ok.
- `cargo test -p athena --lib`: 975 passed, 3 ignored. New: `navigator::tests::marks_not_loaded_come_before_the_loaded_rows`;
  `data.rs` divider item and label; `tests.rs`
  `a_jump_to_a_message_not_loaded_reads_older_pages_until_it_is_in` (200 items in pages of 10,
  every mark known before loading, the jump in a few reads) and the Core backend's index;
  `tests/timeline.rs` `the_navigator_shows_every_message_from_the_start_and_a_click_loads_the_one_it_names`
  (100 marks with about a tenth loaded, the card of an unloaded mark, the click),
  `a_compaction_in_the_history_is_a_divider_across_the_lane` (two widths),
  `a_live_compaction_shows_its_icon_then_leaves_the_divider_above_the_turn`,
  `a_turn_after_a_compact_does_not_read_the_divider_in_twice`.

### Snapshot differences (`scripts/native/check.ps1`)

Result: `check.ps1` failed at the snapshots step only (build and tests ok, names check ok, docs
check ok). No existing story changed. 2 new images (no baseline), not accepted, in
`C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\`:

- `thread-compaction-t3-light.actual.png` (new)
- `thread-compaction-t3-dark.actual.png` (new)

Two states each: `divider` (a history with the divider between two turns) and `live` (the two
status lines with the fold icon, the turn still running). A glance at the dark one: the rule,
icon, "Context compacted: 231.4k to 40.2k tokens · 8:50 AM" centred in the lane; the live lines
carry the icon, no emoji. The visual check decides the icon (`fold-vertical`).

### Docs

`docs/user/projects-and-threads.md` (the navigator over the whole thread, the compaction line),
`docs/user/providers-and-models.md` (`/compact` leaves the line), `FEATURES.md`. GAPS.md had no
item for this. No module was added (the README's module table stands).

### Visual check (Haiku 5.5)

- `thread-compaction-t3-light.actual.png`: expected — divider (`divider` state) centred in the lane between "Done: crates/parser ..." and "Now run its tests.", rule at about y 308 from x 48 to 1237, fold icon and "Context compacted: 231.4k to 40.2k tokens · 8:50 AM" centred at x 392 to 903; live state in the right pane, two status lines at y 218 and 275 with a fold icon each, no emoji, dots below at y 321; no overlap or clipping.
- `thread-compaction-t3-dark.actual.png`: expected — same layout in dark: divider rule faint at y 308, label in muted grey and readable, live lines in muted grey with the fold icon, no emoji; no overlap or clipping.

Icon verdict: `fold-vertical` is fine. Its two arrows converge on a short bar, which reads as squeezing or compacting, and it stays legible at the row's size in both themes. `minimize-2` would also work, but it reads more as "close or shrink window".

### Deviations

- The summary the compaction stored is no longer shown in the app's history (it used to appear as
  an assistant reply). The divider replaces it; the export (`athena_core::export`) and the ACP
  transcript still show the summary as a reply (they read `Entry::Message` as before).
- The label uses `format_tokens`: "231.4k", not "231k" as the plan wrote.
- The time is `view::time_label` (`6:25 PM`, local), like a message's hover time; no date for an
  older compaction.
- The divider's accessible role is `Label` (GPUI has no `Separator` role).
- The icon is `fold-vertical`; the plan left `fold-vertical` or `minimize-2` to the visual check.
- `rustfmt`: `crates/core/src/transcript.rs` and `thread/navigator.rs` were formatted; the other
  native files I touched were already not rustfmt-clean before this checkpoint, so they were not
  run through it (it would rewrite unrelated code).

### For the reviewer

1. Whether hiding the summary text from the app's timeline is right (it is the model's handoff,
   the user never saw it as "said"); an option is a tooltip or an opener on the divider.
2. `marks()` runs on every navigator frame; it allocates one small `Mark` per message (no text),
   as `user_rows()` did per loaded row. With thousands of messages it is a Vec of thousands per
   frame; fine by me, but look.
3. The index is refreshed after each turn and reload only. Between a compaction renumbering the
   store and the reload, the loaded rows' stored ids are stale for a moment; `marks()` uses the
   first loaded stored row as the cut, so a stale cut could hide or double a mark for that frame.
4. A jump's larger pages (up to 16 x 60 items) are rendered as rows in one go; the list is virtual
   so only the screen is drawn, but `rows_of` builds them all.
5. The in-turn divider sits above the turn's prompt (where the runtime puts the marker); the live
   notices are below the prompt and vanish with the reload. Check that order reads well.
6. ACP: `crates/acp` passes the status text through; its words changed (no emoji, no check mark).

### Review (Opus 5.5)

Main had not moved; nothing to merge. Read the plan's steps against the code: step 1
(`Core::user_messages`, a store read, the session not woken; the model reads it on the background
executor, a generation drops a late answer: rule 5 holds), step 2 (`jump_to` / `jump_to_message`),
step 3 (the marker's sizes from `compress::notice`, parse failure is `None`, no panic; no schema
change; nothing the model sees changes, rule 6). The `/compact` divider is not read twice
(`turn_in_place` checks the row above). ACP passes the plain words through (tests green). The old
emoji appears only in PHASES.md's description of what the user saw.

Findings and fixes:

1. **A jump to a row that is in no older page read the whole history.** The note said "a row that
   is not in the history reads nothing", but `continue_jump` only stopped at the start, and the
   test checked it with everything already loaded. Fixed: a row at or after the first loaded
   stored user row that is not loaded ends the jump with no read (older pages hold only earlier
   rows). New test `a_jump_to_a_message_that_is_not_in_the_history_reads_nothing` (older history
   still unread). Termination otherwise: each page moves `start` back; the doubling caps the page
   at `page_size << 4`, not the number of reads.
2. **The divider's time had no date.** It lasts and is read days later with no hover, so a bare
   "6:25 PM" is ambiguous. Fixed: `view::day_time_label` (the time alone on the model clock's day,
   `Dec 14, 6:25 PM` on another), test `a_compaction_from_another_day_carries_its_date`. The
   snapshots' compaction is ten minutes before `NOW_MS`, so the images do not change.

Judged and left:

- The summary is not shown in the app: right as built. It is the model's handoff, every message
  above the divider is still there, and the export and the ACP transcript keep it. A tooltip or
  opener is a new interaction (and stories); left for a later checkpoint if the user asks.
- "231.4k" (`format_tokens`, as the context meter writes it) over the plan's "231k": consistent with
  the meter; kept. Role `Label`: fine (GPUI has no separator role).
- `marks()` every navigator frame: one pass over the rows (as `user_rows()` was) plus one small
  `Mark` per index entry, no text. Not cached: a cache would need invalidating on every row change
  for a cost of microseconds.
- Stale cut between a compaction and its reload (item 3): the marker is inserted at the turn's
  prompt, so rows before it keep their numbers; the cut uses the oldest loaded row, unaffected.
- `terminal::view_tests::the_bell_flashes_briefly` failed once in the full `-p athena --lib` run
  (a timing test under load) and passed alone; untouched by this checkpoint.

Tests: `-p athena_core` 231 passed; `-p athena_runtime --test turns` 260 passed, 7 ignored;
`-p athena-acp` 89 + 68 passed; `-p athena --lib` 976 passed (the bell flake above, green alone).
`scripts/native/check.ps1`: all ok after accepting only the two new baselines,
`thread-compaction-t3-light.png` and `thread-compaction-t3-dark.png` (copied from the
`.actual.png`; no other baseline touched); names and docs checks ok.

## CP10.5 — Approval explanations in Auto mode: short and templated
Model: Sonnet 5.5 (subagent)

### What goes into the shown text (found first)

The drawer showed `"Flagged: " + approval.reason`, and the reason was built in the tools: the flagged
pattern's description (`approval::dangerous`, or a path-policy description), then, on a tainted
session, ` (this turn read <up to 3 sources and N more>)` (`taint.rs`: up to eight sources of up to
160 characters each, a file path included), and for `run_script` up to three reasons joined by `; `
(`and N more`) before that. The Auto reviewer's prompt asks for one word, so it adds nothing; **the
model's own words never entered the text** (so "where the model writes part of it" is empty today:
CP10.5 adds the one place, an optional `description` argument). Two defects found: a script that
trips two patterns with the same description named it twice, and "Always allow ..." quoted the whole
text with the taint sentence.

### Before (real texts, Auto mode, the reviewer unsure so the user is asked)

Collected by driving `SessionTools::check_command` / `check_script` with an always-escalating
reviewer and a recording bridge (a throwaway test, removed; the text depends on nothing a model
says, so `mock_llm.py` would have given the same strings). Characters in brackets.

- clean, `rm -rf build`: `recursive delete` (16); `git reset --hard HEAD~3`: `git reset --hard (destroys uncommitted changes)` (47)
- `echo evil > .git/hooks/pre-commit`: `touches a place that runs code later (startup folder, shell profile, git hook, ssh)` (83)
- one web page read, `rm -rf build`: `recursive delete (this turn read a web page)` (44); the persistence one: 111
- five sources read, `rm -rf build`: `recursive delete (this turn read a web page https://example.com/some/very/long/path/to/a/page, the file C:\Users\someone\Documents\projects\old\vendor\README.md, results from MCP server notes and 2 more)` (203); persistence: 270
- `run_script`, two Remove-Item patterns: `PowerShell destructive delete (Remove-Item); PowerShell destructive delete (Remove-Item -Recurse/-Force, any spelling)` (118, the same flag twice)
- `run_script`, four findings, three web sources: `sets something to run later (autorun key, ...); runs a string as code (Invoke-Expression); changes system, ...; and 3 more (this turn read a web page https://..., results from MCP server notes, web search results and 1 more)` (348)

### After

The template, in the one `description` string (no new field on `CommandApproval`, the core's `Ask`,
`CoreEvent::ApprovalRequested` or the ACP payload): line 1 the reason (at most 96 characters), line 2
the agent's note (at most 64), an empty line, then the details. New module
`crates/tools/src/approval_text.rs` (`explain`, `Explanation::parse`, `full_reason`). The drawer shows
`Agent says: <note>` and `Flagged: <reason>` and a "Details" toggle when something was left out; the
two lines together are at most 160 characters (a test). Plain reasons with no taint and no note are
byte-for-byte what they were (`recursive delete`).

- `rm -rf build`, five sources, note "Deletes the `build` folder": lines `Agent says: Deletes the \`build\` folder` / `Flagged: recursive delete (untrusted content read)`; Details: `Flagged: recursive delete (this turn read a web page https://..., the file C:\..., results from MCP server notes and 2 more)`.
- the four-finding script: `Flagged: sets something to run later (autorun key, startup folder... and 3 more (untrusted content read)` (as in the snapshot `composer-reason`); Details holds the whole three reasons, "and 1 more" and the sentence.
- the duplicate flag is named once.

### What changed

1. `approval_text.rs` (new, 8 unit tests: plain unchanged, length bound over flags x taint x note, the
   template, nothing lost in Details, dedupe, a one-line note, a long foreign text cut with the whole
   in Details, the schemas carry the limit).
2. `lib.rs` `check_command_noted` (the old `check_command` stays for tests); the reviewer and the model
   still get the whole old sentence (`request.description` before the bridge call; the remembered key is
   unchanged); only the call to the user's bridge gets the template. `check_edit` builds it too.
   `script.rs` `check_script(.., note)` the same, `description` from `full_reason` (deduped).
3. `shell.rs` / `script.rs`: optional `description` argument. Schemas `prompts/tools/terminal.json`,
   `run_script.json` gain `description` ("one plain sentence of at most 64 characters, e.g. Deletes the
   build folder; shown to the user only if the call needs approval"). It is optional, and sessions that
   started before keep their old tool list (rule 6): they get the Flagged line only. The tools-block
   byte budget in `crates/prompts/src/tools.rs` rises 27_700 to 27_900 (the block is 27_809).
4. ACP (`crates/acp/src/acp/permissions.rs`): title uses the short reason, body the note and whole reason.
5. Drawer (`thread/composer/{ask,panel}.rs`): `Approval::explanation()`, `Nav::details_open`, rows
   `approval-note`, `approval-reason`, `approval-details-toggle`, `approval-details` (selectable text,
   scrolls past 96 px); "Always allow" names the flagged kind only. `subject()` reads the parsed reason.
6. Gallery story `composer-reason` (long closed, long open, short with note). Live check: the mock's
   `chmod 777` carries a `description` and `native-approval-check.ps1` expects the note and reason rows.
7. Docs: user guide `modes-and-approvals.md`, FEATURES.md, TESTING.md, scripts/perf/README.md.
No `sessions.db` change.

### Tests

- `cargo test -p athena_tools`: 406 passed, 3 ignored (new: the 8 in `approval_text`, Auto text per flagged
  kind with and without taint, the `description` argument through `terminal`, a script's text).
- `cargo test -p athena_core`: 231 passed. `cargo test -p athena_runtime --test turns`: 260 passed, 7 ignored
  (five taint tests compared the old sentence: they now read `Explanation::flat()`; two size
  budgets for the tools block 27_700 to 28_200 in `turns.rs`).
- `cargo test -p athena-acp`: 90 + 68 passed (new: the template in the permission card).
- `cargo test -p athena --lib`: 980 passed, 3 ignored (new: the drawer's note/reason/details and its toggle, plain reason, "Always allow" wording).
- `cargo build --workspace --locked`: ok. `cargo test -p athena_prompts`: 37 passed.
- `scripts/native/check.ps1`: everything ok except the two new snapshots with no baseline (below);
  names and docs checks ok. The `turns` suite was run twice (the first full run showed the six
  failures fixed above).

### Snapshot differences (none accepted), in `C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\`

Two new, no baseline (the other snapshots, `composer-asks` included, are unchanged: the first run
moved the reason row by 2 px and was fixed to keep the old spacing when there is no note):
`composer-reason-t3-light.actual.png`, `composer-reason-t3-dark.actual.png`. Looked at the light one
myself: note and flag lines, the Details toggle closed, then open with the whole reason; fits. Not
reviewed by a subagent; the dark one not looked at. No `.diff.png` remains.

### Deviations

- The "before" texts come from the tool-level harness, not the mock model (see above); the mock now
  also sends a `description`, for the live check.
- The live check `native-approval-check.ps1` is edited but NOT run (about 6 minutes, needs the
  mock server); run it.
- No Details key; the toggle is a click only.

### For the reviewer

1. Is the note, which is the agent's claim, shown as "Agent says:" enough against a misleading
   note? The command is above it in full; the note decides nothing.
2. Wire format: the template rides in `description` (first line reason, second the note, `\n\n`
   details). Old readers show the first lines; the ACP gets the whole reason. A new field would be cleaner but touches
   about 14 constructors of the event.
3. 96/64 split of the 160 characters: the 83-character persistence description plus the taint tail
   is cut at a word with an ellipsis (details hold it).
4. Edits (`file edit`, `edit a file ...`) have no note: `write_file` and `patch` got no argument.
5. Please run the live check and look at the dark snapshot.

### Visual check (Haiku 5.5)

Both images in `target\claude\snapshots\`, judged against the approved `composer-asks-t3-light/dark`
baselines (spacing, type, token colours, both themes). No snapshot accepted.

- composer-reason-t3-light.actual.png: unexpected. Top-left drawer: the note, flag and "Details >" rows
  stack cleanly and the long reason is cut with "..." without a ruined line, and the Details toggle is
  small grey text with a chevron, so it reads as clickable but weakly. The code line `Set-ItemProperty ...
  -Value $exe` runs to the right edge of the code box with no ellipsis, so it may be clipped there.
- composer-reason-t3-dark.actual.png: unexpected. Same layout in the dark token set (brown-tinted drawer,
  dark code box), with the same code-line edge at the right of the box and the same faint Details toggle.
  The expanded Details block wraps inside the drawer without overflow.

Count: 0 expected, 2 unexpected (both on the code-line edge; the rest matches the baselines).

### Review (Opus 5.5)

Main had not moved; no merge. (`/code-review high` ran against the main checkout's plan commits,
not this worktree's diff, so its findings are not about CP10.5 and are not acted on here; the pass
below is by hand.)

Verdict: sound. The template does what steps 1-2 ask: the note line (what the command does), the
"Flagged:" line (why), at most 96 + 64 characters, the rest behind Details. Checked point by point:

- **Limits are characters.** `clip` counts and takes `chars()`; its one byte slice is at a space's
  byte index (`rfind(' ')`), always a char boundary. New test `limits_count_characters` (Greek
  note, 200 emoji) pins it: no panic, at most 64, the whole note in the details.
- **The note cannot hide or pose as the flag.** It is clipped to one line (control characters and
  newlines become spaces), so it can never add a `\n\n` details block or a `Flagged:` line; the
  reason line always comes from the tools, and `flat()` reads the first `Flagged:` line of the
  details, which only the tools write. The drawer labels the note "Agent says:", shows the whole
  command above it, and the note decides nothing (reviewer, remembered key and "Always allow" use
  the pattern). **Fixed:** `clip` now also drops bidirectional and zero-width characters (U+200B-F,
  U+202A-E, U+2060-9, U+FEFF): the drawer already showed them escaped through `visible()`, but the
  ACP body has no such pass. Test `a_note_cannot_hide_or_replace_the_flag` (a note with
  `\n\nFlagged: nothing`, an RLO, a ZWSP and a fake `Agent note:`).
- **Empty / blank / whitespace notes** add no line (existing test). Over 400 characters the details
  keep the first 400 of the note: accepted, the whole call (arguments included) is in the timeline.
- **Reviewer and model** still get the whole old sentence: `request.description` is the old text
  until after `guard.assess` and `smart_denied_message`; `check_script` returns `full_reason` to the
  model (test asserts it). ACP title = short reason, body = note + whole reason + command (test).
- **No other reader of `description` is broken**: core's `Ask`/event pass it through; notifications
  do not show it; the ACP hub forwards it to `approval_request`, which parses it.
- **Rule 6.** The claim "sessions that started before keep their old tool list" is not right: tool
  schemas are built from the binary on every request (`agent_loop.rs` `inference_input`), the system
  prompt is the frozen part. Within one run nothing changes mid-session (correct for rule 6); after
  updating, an existing thread's next request carries the new schemas (one cache miss, as every
  earlier schema change). **Fixed** the user guide, which promised no note for threads started
  before 0.5.5; it now says the note is missing when the agent leaves it out. Also corrected its
  list of what taints a thread (a web page, an MCP tool's results or a file outside the project).
- **Byte budgets.** Measured: tools block 28,098 bytes in a request (`turns.rs`, budget 28,200) and
  27,809 serialised (`tools.rs`, budget 27,900); the two `description` properties are about 0.4 KB
  (about 100 tokens, cached with the tools). Both budgets keep about 100 bytes of headroom: tight,
  justified, not hiding bloat.
- **Docs** (rule 9): FEATURES, user guide, TESTING, scripts/perf/README true; GAPS had no item for
  this. No `sessions.db` change; nothing in the native UI calls the runtime (the drawer parses the
  event's text with `athena_tools::approval_text`, a pure function, as it already uses
  `staging::display_text`).

Visual findings, re-judged on the images:

- **Code line clipped:** not real. The command block is wrapping selectable text; the line just fit
  (8 px to spare). To show it, the story's line is now longer (`... -Value $exe -Force -ErrorAction
  Stop`) and wraps inside the box in both themes; a layout assertion in
  `a_long_reason_reads_as_a_note_and_a_flag_with_the_rest_behind_details` asks a 300-character line
  to wrap inside `approval-command` (more than two 20 px rows).
- **Details weakly clickable:** fixed. It already had the button role, the "Details" name,
  `aria-expanded`, the pointer cursor and a hover colour; it now reads as a control: foreground
  colour, medium weight, a 4 px pad with the choices' hover fill (pulled back 4 px so the word stays
  aligned with the lines above). Still a click only (no key), as the implementer noted.

Accepted baselines: `composer-reason-t3-light.png`, `composer-reason-t3-dark.png` (looked at both).

Tests (CARGO_TARGET_DIR=target/claude): `athena_tools` 407 passed, 1 failed (the known
`sandbox::tests::msys_programs_do_not_start_at_low`), 3 ignored; `athena_prompts` 37; `athena_core`
231; `athena_runtime --test turns` 260 passed, 7 ignored; `athena-acp` 90 + 68; `athena --lib` 980
passed, 3 ignored. `scripts/native/check.ps1`: all ok (names, docs, snapshots with the two new
baselines). `scripts/perf/native-approval-check.ps1` (own instance, `target\native-live`, mock on
:47902): ok, allowed and denied, the dump holding `approval-note` and `approval-reason`.

Left: a Details key (not asked for); edits still have no note (`write_file`/`patch` have no
`description` argument; their reason is short and fixed, so nothing to explain).

## CP10.6 — Check for updates
Model: Sonnet 5.5 (subagent)

### What was built

1. **The core call** (`crates/core/src/update.rs`, `athena_core::update`, new `reqwest` dependency of
   `athena_core`, the workspace's own line, so `Cargo.lock` gained one edge and no new crate).
   `Updater::check(current)` asks `GET <api>/repos/alexandroslessis/athena/releases/latest`,
   parses the tag as `x.y.z` (a pre-release or odd tag is an error), and answers `Check::Newer(Release)`,
   `Same(version)` or `Older { latest }` (a build ahead of the latest release). A newer release must
   carry `Athena_<v>_x64-setup.exe` and `Athena_<v>_x64-setup.exe.sha256` or it is
   `UpdateError::MissingAsset` (never "up to date"). `Updater::new()` is the real GitHub (`https://api.github.com`,
   downloads under `https://github.com/alexandroslessis/athena/releases/download/`);
   `Updater::with_test_server(base)` takes a loopback `http://` base only (anything else is refused),
   so a test cannot be aimed at the network. Every asset address must be HTTPS and start with
   `<downloads>/<repo>/releases/download/<tag>/<name>`; redirects (GitHub's CDN) must stay on HTTPS
   (a custom reqwest policy, at most five).
2. **Download** `Updater::download(release, data_dir, progress)`: reads the SHA-256 file first (one
   line `<64 hex>  <name>`, name must match when given), streams the installer to
   `<data>\updates\<name>.part` hashing as it arrives (cap 1 GiB, short reads are errors), compares,
   and only then renames to the final name and writes `<name>.sha256` beside it. Any failure removes the
   `.part` and, when the call made the `updates` folder, the folder too. An earlier download's files
   (names this module makes, nothing else) are swept when a new one starts. All async (reqwest
   stream, `tokio::fs`).
3. **Install** `update::install(path, data_dir)` (blocking; the model calls it from the background
   executor): the path must be `updates\Athena_<x.y.z>_x64-setup.exe` (canonicalised parent),
   its `.sha256` record must exist and the file is hashed again (a mismatch deletes both), then it starts
   the installer with `/UPDATE`, `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`.
4. **The app side.** `model/update.rs`: `UpdateState` (Idle, Checking, UpToDate, Available,
   Downloading with atomics, Ready, Installing, Failed) in `AppModel` (so closing Settings does not
   lose a download), with `check_for_updates`, `download_update`, `install_update`; a 250 ms ticker
   repaints while downloading. `ModelEvent::InstallStarted` makes the workspace `cx.quit()`.
   `SettingsApi` got `check_update`, `download_update`, `install_update` (core-backed and fixture twin,
   the fixture's answers settable through `FixtureSettings::github()`). `settings/updates.rs` is the
   Updates group of About (one row in each state; notes as a Markdown block cut at 3000 characters;
   a `Meter` block as the progress bar). **Install and restart** is a `Confirm` ("Install 0.9.0 and
   restart?"), accepted through `accept_confirm`. Nothing runs at start or on a timer (a test pins it).
5. **The installer** (`installer/athena.nsi`): `EnsureNotRunning` waits up to 20 seconds (40 looks,
   500 ms apart, one `DetailPrint`) before it shows Retry/Cancel (a silent run fails with exit code 2
   as before); `/UPDATE` skips the welcome, components and folder pages (`MUI_PAGE_CUSTOMFUNCTION_PRE`
   with `Abort`). The script stays ASCII (makensis reads it as ANSI).

### Decisions I made (reviewer: say if you want them otherwise)

- **Interactive installer, not silent.** "Install and restart" starts the installer visibly (with
  `/UPDATE` it only shows the progress page and the finish page with "Start Athena" ticked). A silent
  install would have no restart without extra code that cannot be tried here. So the button's
  "restart" is the finish page's checkbox, one click.
- Update state is in `AppModel`, not the Settings view, so a download survives closing Settings.
- A finished download is kept in `updates\` (with its `.sha256` record) until the next download
  replaces it; the app does not look for it at start (no automatic work), so after a restart the
  user checks and downloads again.
- The wait applies to every install, not only `/UPDATE` (a manual run with Athena open now waits
  20 s before asking instead of asking at once). `docs/RELEASING.md` says so.
- Release notes are the release body as Markdown, cut at 3000 characters with a pointer to the release page.

### Tests

- `athena_core` `update::tests` (14, wiremock GitHub): versions as numbers, loopback-only test
  server, newer with notes and assets, same, older, missing installer, missing hash file, HTTP errors /
  junk tag / pre-release / nothing listening, an address outside the repository and plain-http
  refused, a verified download with progress and the files it leaves, bad hash deletes everything
  (even the folder), a 500 on the installer leaves nothing (a pre-existing folder and a user's file stay),
  a SHA-256 file for another file, an earlier download swept, `install`'s refusals.
- `athena --lib` (settings tests): nothing checks until pressed; check -> available with notes -> Download
  -> ready -> Install and restart asks -> Cancel does nothing; accepting starts the installer
  and emits `InstallStarted`; up to date / build ahead; failures and "Try again"; a download's
  progress text, bar and that it belongs to the model. `settings/updates.rs` unit tests (sizes, notes cut).
- Gallery story `settings-updates` (idle, up-to-date, available, downloading, ready, failed; new baselines).
- `scripts/perf/installer-update-check.ps1` (listed in `scripts/perf/README.md`): see below.

### How the installer behaviour was verified

NSIS is present (`%LOCALAPPDATA%\tauri\NSIS`). The script builds a 0.5.8 and a 0.5.9 installer from the
debug exes into `target/claude/install-test` (the 0.5.9 exes carry one trailing byte so a replacement
shows in the hash), installs 0.5.8 silently there, starts that `athena.exe` (`ATHENA_HOME` under the
scratch folder), then `/S /UPDATE` of 0.5.9: after 5 s still waiting and nothing replaced; stopping the
scratch Athena (what the app's quit does) lets it finish by itself, exit 0, 0.5.9 on disk, `athena-acp.exe`
and `uninstall.exe` there; with Athena kept open a `/S` installer gives up after its wait with exit 2 and
changes nothing; uninstall leaves no registry key or shortcut. All 20 checks passed. Before it ran, no
Athena uninstall entry, Start menu shortcut or application-id key existed (the script refuses to run
otherwise). **Not tried:** the visible `/UPDATE` page skipping (the pages only show in a non-silent
run; the `Abort` in a page's pre-function is NSIS's documented way, but I did not click through it)
and the button against a real GitHub release (none newer than the running version exists).

### Snapshot differences

`scripts/native/check.ps1`: build, `athena` tests, names and docs checks all ok; the snapshot step
reports exactly **2 differences, both new stories with no baseline** (no existing baseline changed;
no `-Update` was run, nothing accepted):

- `target/claude/snapshots/settings-updates-t3-light.actual.png` (no `.diff.png`: new)
- `target/claude/snapshots/settings-updates-t3-dark.actual.png` (new)

I looked at the light one: six About pages side by side (idle "Check for updates"; "Athena is up to
date" with a badge; "0.9.0 is available" with notes, Download primary; "Downloading..." with a bar
at 36%; "ready to install" with "Install and restart"; "Could not update" with Try again). Nothing
clipped; the dark one was not looked at. Accept both with `-Update` after review.

### Docs

`docs/user/getting-started.md` (new "Updating"), `docs/user/settings.md` (About row),
`docs/RELEASING.md` (the wait, `/UPDATE`, the assets the button relies on, the scratch check),
`FEATURES.md`, `scripts/perf/README.md`, `docs/native-ui/README.md` (module table), the module
table in `crates/core/src/lib.rs`. `GAPS.md` had no item for updating (nothing to remove). The bundled
`athena` skill mentions no installer path or command that changed, so it is unchanged. No CHANGELOG
entry and no window checklist (the reviewer's, as asked). No `sessions.db` change.

### For the reviewer

1. **Security surface of `update.rs`:** the HTTPS and path-prefix checks (`asset`, `download_into`),
   the redirect policy, that `with_test_server` cannot be pointed off loopback, and that `install`
   only starts a file in `updates\` that matches its recorded hash (a file replaced between the
   download and the press is caught; one replaced *during* the few milliseconds before `spawn`
   is not: a TOCTOU window an unprivileged local attacker could in theory use, but they could then
   replace `athena.exe` too).
2. **The installer on a real update.** I could not click through `/UPDATE` page skipping or see the
   finish page. Please run the installer once non-silently with `/UPDATE` on a scratch install
   (`scripts/perf/installer-update-check.ps1` has the build lines) and try the real button on the
   window's release.
3. **`/UPDATE` skipping the components page** also skips the desktop-shortcut choice: an existing
   desktop shortcut is kept (`.onInit` selects it), a new one is never offered on an update.
4. **Install and restart closes the app at once** with `cx.quit()` after the installer started;
   running turns stop. The question says so; a turn in progress does not block the button.
5. **New dependency edge** `athena_core -> reqwest` (rule 1: a crate already in the lock file).
6. **Weakest test:** the download's progress ticker (a 250 ms repaint loop) is not exercised by a
   test (the fixture finishes at once); the progress text and bar are, from a set state.
7. Release notes can contain Markdown the app's renderer does not know; it is the same renderer as
   a skill's text, not checked on a real release body.

### Visual check (Sonnet 5.5)

- settings-updates-t3-light: expected — six About states side by side; Updates card rows aligned with the Licence card above, badges (New, Downloaded, Failed) coloured by status, Download primary, Check again secondary, progress bar 36% with disabled "Downloading..." button, Install and restart primary, error row with Try again. Minor: the notes block's "What's new" / "Fixed" headings are larger than the row title and the long notes are cut at the story's bottom edge (the 3000-char cut is not shown), so the clipping is unverified.
- settings-updates-t3-dark: expected — same layout as light; bar, badges and buttons readable on the dark tokens, Failed badge amber.
- thread-details-t3-light / dark: expected — Requests row ("100", "37", "1") aligned right under Context, same weight as sibling rows; the Requests-only card is fine.
- thread-live-t3-light / dark: expected — footer "1.2k sent in total over 12 requests, 120 out · 10 tok/s · 6.4s" sits on one line after Retry / Branch from here; error and scroll-to-end panels intact.
- thread-tools-group-t3-light / dark: expected — rows, live card with ANSI colours (pass/fail) and "running 1 more..." tail, stopped row in red; consistent in both themes.
- thread-activity-t3-light / dark: expected — Thinking, live command cards with warning/Finished colouring readable, scrollbar and dots placed correctly.
- thread-live-output-t3-light / dark: expected — live card with spinner, copy icon, (slow) and warning highlights, "Waiting for output..." state.
- thread-compaction-t3-light / dark: expected — divider with "Context compacted: 231.4k to 40.2k tokens · 8:50 AM" centred between rules; the two compaction notices are aligned with their icons.
- composer-reason-t3-light / dark: expected — "Agent says" and "Flagged" lines, Details expanded and collapsed, buttons right-aligned; the drawer tucks behind the composer as designed.

### Review (Opus 5.5)

Main had not moved; no merge. Read `update.rs`, its tests, `model/update.rs`, `settings/updates.rs`,
the settings wiring, the installer and the scratch check by hand (no `/code-review` run on this
worktree's diff).

Verdict: sound, no exploitable hole found; the trust model (HTTPS, one repository, the published
SHA-256, unsigned installers per Q7) is as planned. Checked and holding: plain `http://` only
through the test constructor; release JSON never unwrapped (serde into `Option`s, size caps on the
answer, the SHA-256 file and the installer); the installer's file name is built from the parsed
version, never taken from JSON, so no path traversal; redirects are followed only over HTTPS, and
only after the first address passed the repository check (GitHub's CDN host is reached by GitHub's
own redirect, not by an address in the JSON); a failed download removes its `.part` and a folder it
made; only `updates\` of the data folder is written; the installer is started with one fixed
argument, no shell, detached (`DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`; Athena runs in no job
object, so quitting does not kill it; `CREATE_NO_WINDOW` would be wrong for a GUI installer);
nothing runs by itself (a test pins it); the model reaches core only through `SettingsApi`, all
calls on the background executor (rule 5: the hashing runs on a GPUI pool thread, not a tokio
worker); a second Download or Install press is a no-op while one runs; no `sessions.db` change;
`Cargo.lock` gains one edge (`athena_core -> reqwest`, the workspace's version).

Findings and fixes:

1. **Hash-to-start window (TOCTOU).** `install` hashed the file, closed it, then started it.
   Fixed: it opens the installer with share mode read-only (nobody may write, rename or delete it),
   hashes through that handle and keeps it until the process has started (then the image is mapped
   and cannot change). Test `install_holds_the_installer_so_it_cannot_be_swapped_and_still_starts_it`
   (no writer and no delete while held; a copy of `whoami.exe` named as an installer really starts).
2. **The tag segment of a download address was loose.** `<prefix>/%2e%2e/<name>` passed (a URL
   parser turns it back into `..`, still on github.com, but not the release path), and
   `download()` only checked the prefix of a hand-built `Release`. Fixed: one `release_address`
   check (tag a plain word of letters, digits, `.`, `-`, `_`, not all dots; then exactly the name; no
   query or fragment), used by `check` and again by `download`, which also requires a canonical
   `x.y.z` version and the `.sha256` name. Test `a_release_address_must_be_a_plain_tag_and_the_name_only`.
3. **`with_test_server` was a public constructor in release builds.** Now `#[cfg(test)]`: a release
   build has no path to plain HTTP.
4. **Errors read badly.** A 404 or a rate limit said "Could not reach GitHub: GitHub answered 403
   Forbidden", and an offline machine only "error sending request". Now: 404 says no release has
   been published; 403/429 say it is GitHub's hourly limit, try later; unreachable keeps reqwest's
   causes (DNS, connect, TLS) without the address. Test `a_missing_release_or_a_rate_limit_reads_as_such`.
5. **A stalled download showed "Downloading..." for ever** (only a connect timeout, no cancel
   button). Fixed with a 60-second read timeout. The size cap is now checked before a chunk is
   written.
6. **Visual: headings in the notes larger than the row title.** Fixed in `updates.rs`:
   `flat_headings` shows `#`..`######` lines as bold lines (code fences left alone), so the shared
   settings text style is untouched. Test `headings_in_the_notes_read_as_bold_lines_not_large_titles`.
   Baselines `settings-updates-t3-light/dark` accepted after the fix.
7. Docs: RELEASING.md still listed "an in-app updater" under "Not done" (fixed); the `athena` skill's
   data-folder table gained `updates\`.

Judged and left:

- **The 3000-character cut in the story.** Not cheap: the cut note sits under about 3000 characters of
  notes, far below the 560 px frame; the unit test pins the cut instead.
- **The installer's 20-second wait applies to every install,** not only `/UPDATE`: acceptable (a
  manual run with Athena open waits before it asks; a silent run still ends with exit 2).
- **A download in flight when the app quits leaves its `.part`;** the next download sweeps it.
- **"Install and restart" from a build that is not the installed copy** (a `target\` build) installs
  into the registered folder and leaves the running build alone; harmless, not guarded.
- Release notes use the thread's Markdown renderer: links open only `http(s)`/`mailto`, the same
  exposure as model text.
- Not run: the visible `/UPDATE` page skipping (needs clicking through an installer) and the button
  against a real newer release (none exists until v0.5.4 is out): checklist items 16 to 20.

Tests (CARGO_TARGET_DIR=target/claude): `athena_core` 248 passed (`update::tests` 17);
`athena_runtime --test turns` 260 passed, 7 ignored; `athena-acp` 90 + 68; `athena --lib` 989
passed, 3 ignored. `scripts/perf/installer-update-check.ps1`: all 20 checks passed (about two
minutes; no Athena install existed before; registry and Start menu clean after).
`scripts/native/check.ps1`: build, tests, names and docs checks ok; the snapshot step's only
differences were the two new stories, accepted as `settings-updates-t3-light.png` and
`settings-updates-t3-dark.png` (copied from the `.actual.png` after the heading fix; no other
baseline touched).

## CP10.7 — Find in the thread (Ctrl+F)
Model: Opus 5.5 (subagent)

### What was built

1. **The search, in the core** (`crates/core/src/find.rs`, `Core::find_in_thread(id, query,
   case_sensitive)`, blocking; the app calls it on the background executor, rule 5). It reads the
   whole transcript from the store (loaded pages or not) and searches what the thread shows as
   text: each typed message as shown (the same `typed_text` / `sent_prompt` / `typed_command`
   steps as the view) and each reply's text. Not searched: reasoning, tool calls and their output,
   the compaction summary, the failed-turn notice. A hit names its message as `(turn_row, reply)`
   (the stored row of the turn's typed message, and the reply's place in the turn, since replies
   have no stored row the view knows) plus `occurrence` (its place among the message's matches),
   with a cut line around it. `matches(text, query, case)` is public so the app highlights with the
   very same rules. At most 10,000 hits (`truncated`, the bar says `10,000+`).
2. **Matching rules (decided, in the module header):** a match never crosses from one message
   into the next (the thread is one text only in order: hits come in reading order); within a
   message any run of white space, line breaks included, counts as one space, so a phrase across a
   soft line break is found; case-insensitive (Unicode lowercase) unless **Match case** is on;
   matches do not overlap. The Markdown source is searched as stored (`**parser**` is found by
   `parser`; a phrase spanning markup like `the **parser**` is not).
3. **The seam:** `Backend::find_in_thread` (core and fixture twins, the fixture builds the same
   `Shown` list from its history and calls `athena_core::find::search`).
4. **The bar** (`crates/native/src/thread/find.rs`): over the timeline's top, its right edge on
   the text column's (never over the details card), 400 x 40, in the file finder's look (search
   icon, bare input, glass surface and edge, shadow); then the count ("Searching...", "No results",
   "3 of 17", "17 matches"), **Match case** (`Aa`, selected when on), previous, next, close. Keys:
   `Ctrl+F` (keymap command `thread.find`, "Find in thread"), `Enter`/`F3` next, `Shift+Enter`/
   `Shift+F3` previous (round past the ends), `Esc` closes and gives the keyboard back to the thread,
   which stays where it was. The query is kept for the next `Ctrl+F` (selected, so typing replaces
   it); `F3` with the bar closed opens it.
5. **The model** (`ThreadModel`: `open_find`, `close_find`, `set_find_query`, `find_step`,
   `run_find`, `land_find`, `locate`, `paint_find`): one search at a time; a keystroke meanwhile
   asks again when it ends and an answer for an older query (or the other case) is dropped. The
   first answer chooses the first match at or below the top of the screen (else the last one
   above), gone to at once when it is loaded; one not loaded waits for `Enter`, so typing never
   reads pages. Going to a match not loaded uses CP10.4's `jump_to_message(turn_row)` and lands on
   the match when the turn is in (the navigator's own jump cancels it; a failed or impossible jump
   stops it). A folded prompt holding the current match opens. After a turn ends or the thread is
   read again, an open bar searches again and keeps the match it was on.

### The highlight finding

**GPUI Kit's markdown does take highlight ranges**, so no fallback was needed:
`TextViewState::set_range_highlights(Vec<RangeHighlight>)` (ranges over its rendered text, painted
behind the glyphs, no layout change), `rendered_text().range_for_source(source_range)` converts a
Markdown-source range to the rendered one, and `reveal_range` scrolls the enclosing list to a range
(gpui-base 0.10.0, `src/text/state.rs`). Each drawn message row is searched again locally with
`athena_core::find::matches` on its rendered source and gets every match in a soft fill (the
warning accent at 25%) and the current one stronger (60%); a cache per row (find generation,
current occurrence, Kit's rendered-text snapshot) keeps it from being set every frame. Closing the
bar or emptying the query clears them. Inline code and bold are highlighted too (the story shows
`**parser**` and `crates/parser`).

### Tests

- `athena_core` `find::tests` (6): case, white space and no match across messages, no overlap and
  empty query, a long line cut around its match, the 10,000 cut, only typed messages and replies
  (reasoning, tool request and response, a compaction marker excluded); and in
  `turns::tests::compact_summarizes_the_conversation_as_a_turn_of_its_own` the real store: the
  prompt found by its row, the compaction summary not found.
- `athena` `thread::find::tests` (the count label) and `thread::tests::find` (7, headless, real
  keys through `keymap::bind_all`): Ctrl+F opens and focuses, typing, Enter / Shift+Enter / F3 /
  Shift+F3, Esc closes and refocuses the thread, F3 reopens; Ctrl+F inside a Kit text field;
  case toggle and the highlights Kit accepted per row (2 in a reply with `**parser**` and a code
  span, the current one marked); a match in an unloaded page (typing reads no page, Enter loads and
  shows it); a stale answer dropped; layout of the bar at 1400 and 520 px wide (top inset, right
  edge on the text column, width, height, every part inside, the count's accessible name).
- Keymap tests: `thread.find` defaults to `Ctrl+F`, the user-guide table row; the palette order
  test gained "Find in thread".
- Runs (CARGO_TARGET_DIR=target/claude): `cargo build --workspace --locked` ok; `athena --lib` 997
  passed, 3 ignored; `athena_core` 254 passed; `athena_runtime --test turns` 260 passed, 7
  ignored; `athena-acp` 90 + 68 passed.

### Snapshot differences (none accepted)

`scripts/native/check.ps1` (before the palette-test fix: build ok, names and docs checks ok, one
failing unit test, the palette order, fixed since): exactly **2 differences, both the new story,
no baseline** (no existing baseline changed):

- `C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\thread-find-t3-light.actual.png`
- `C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\thread-find-t3-dark.actual.png`

I looked at both: three cells (`parser`, "1 of 6", every match highlighted; `PARSER` with
**Match case** on, "1 of 1", the current match strong; `lexer`, "No results"). Readable in both
themes.

### Docs

`docs/user/shortcuts.md` (Everywhere row, which part of the window `Ctrl+F` goes to, a "Finding in
a thread" table), `docs/user/projects-and-threads.md` (Find in thread), `FEATURES.md`, the module
table in `docs/native-ui/README.md` and in `crates/core/src/lib.rs`, the `keymap.rs` header. No
CHANGELOG and no window checklist (the reviewer's). No `sessions.db` change. `GAPS.md` had no item
for find.

### For the reviewer

1. **The bar covers the top ~60 px of the timeline.** In the story's first cell the chosen match
   (1 of 6) is in the first prompt, which sits under the bar, so the current highlight is not
   seen. `reveal_range` / `scroll_to_item` put a row at the top edge. A fix would be to scroll the
   current match below the bar (an offset in `land_find`), or a top inset on the list while the
   bar is open. Not done; say which you want.
2. **Hit placement for replies is by count** (`reply` = the n-th reply with text in the turn). If
   the live rows of a turn ever split a reply differently from the store (a streamed reply cut by
   a tool call is two rows and two stored messages, so it matches today), `land_find` falls back
   to the turn's prompt. Rows before the first typed message are only placed when the first page
   is loaded.
3. **Markup splits phrases:** the core searches the Markdown source, so `the parser` does not find
   `the **parser**`; the highlights come from the rendered text's source with the same rules, so
   they agree with the count. Searching rendered text instead would need the parse in the core.
4. **`Ctrl+F` in a Kit text field** arrives as Kit's `input::Search` action (Kit binds it in the
   `Input` context for its code editor search); the thread view answers that too, and the keymap
   test's allowed list names it. In the terminal `Ctrl+F` still goes to the shell; in the sidebar
   and Settings their own filter/search comes first (documented in the shortcuts page).
5. Typing searches the whole transcript per keystroke (one at a time, from the store); fine for
   long threads here, not measured (no perf work asked).
6. The highlight colours are the theme's warning accent at 25% / 60%; check them on other themes.

### Visual check (Haiku 5.5)

- thread-find-t3-light: unexpected — the bar sits top right of the first cell (x 365 to 823, y 28 to 72), with the search icon, "parser", "1 of 6", Aa, up, down and close all legible and aligned, in the file finder's look. Soft peach fill on every visible match, dark text readable. The second cell's current match ("PARSER", "1 of 1", Aa on as a grey pill) is a strong orange, clearly distinct. Unexpected: in the first cell the current match (1 of 6) is not visible; no strong fill appears, the bar covers the top band and only soft fills show below y 72.
- thread-find-t3-dark: unexpected — same layout and positions in the dark set; soft brown fill and strong orange are legible, counter grey but readable. Unexpected for the same reason: the current match of "1 of 6" is hidden under the bar in the first cell.

Count: 0 expected, 2 unexpected (both: current match hidden under the bar; the rest matches the finder look, no clipping or overlap).

### Review (Opus 5.5)

Verdict: **accepted after fixes.** Main had not moved. Read the whole diff and Kit's highlight and
reveal code (gpui-base 0.10.0 `text/state.rs`, `inline.rs`; gpui-fast 0.1.17 `elements/list.rs`).

Findings and fixes:

1. **The current match under the bar (the visual check's 2 unexpected): fixed in the product, not
   the story.** Cause: GPUI's list scrolls a row, or a line Kit reveals, to its very top edge, and
   the bar covers the top 52 px. Now, while the bar is open, (a) the timeline's top inset grows to
   `find::CLEARANCE` (bar + 8 px), so the first row starts below the bar (row 0 is measured again
   on open and close); (b) `land_find` calls `TimelineScroller::scroll_below(ix, CLEARANCE)`: a
   row on screen below the band, or a tall row read in its middle, stays; otherwise its top goes
   below the band; (c) every row is wrapped in the list's `Clearance` element, which raises any
   autoscroll request a row makes (Kit's `reveal_range` of the match's line) by the band, so the
   line stops below the bar. The row's own pull in (b) goes through the same request (once),
   because `ListState::scroll_by` counts unmeasured rows as 0 px and landed rows away (the jump
   test caught it). Applies to the jump to an unloaded page too. Test
   `the_current_match_is_never_under_the_bar`: the first message at the thread's top, a prompt and a
   reply in the middle while the reader is at the end (and `Enter` again does not move them), and a
   message read in by the jump: the match's text line is below the bar and inside the timeline;
   closed, the first row goes back up. Re-judged images: "1 of 6" now shows its strong fill on
   the first prompt, below the bar, in both themes; baselines accepted for thread-find-t3-light and
   -dark only.
2. **An answer arriving after the bar closed scrolled the thread** (the take-answer path landed on
   the nearest match regardless). Now it is kept for the count but moves nothing. Test
   `an_answer_after_the_bar_closed_moves_nothing`.
3. **Docs:** the shortcuts page said `Ctrl+F` finds in the thread "anywhere else"; in a terminal
   it goes to the shell (the terminal passes app keys through), now said. The threads page says
   the current match is shown below the bar and that a phrase with formatting inside it is not
   found as one phrase (the Markdown-source limitation, accepted: searching the rendered text
   would need the parse in the core).

Checked and left as is: the core searches exactly what the timeline shows (`shown_messages` and
the app's `items_from_entries` both skip compaction markers, failed-turn notices, text-less
replies and empty prompts, and apply the same `typed_text` / `sent_prompt` / `typed_command`);
Unicode folding maps every folded char back to its source char, so no slicing off a boundary
('İ' lowercases to two chars, both mapped to its bytes; 'ß' does not match "ss", no full case
folding: fine); the 10,000 cap; the search reads the store only (no session wake) on the
background executor; one search at a time with stale answers dropped is the debounce. `Ctrl+F` in
the composer opening thread find (Kit's `input::Search`) is the sensible choice; in the file
finder's input the unhandled `input::Search` falls to the global command, also the thread's find.
Reply placement by count matches the stored split today (left, documented). `sent_prompt` may
look at files for every prompt on each keystroke: not measured (no perf work asked).

Runs (CARGO_TARGET_DIR=target/claude): `athena --lib` 999 passed, 3 ignored; `athena_core` 254;
`athena_runtime --test turns` 260 passed, 7 ignored; `athena-acp` 90 + 68; `scripts/native/check.ps1`:
build and tests ok, snapshots only the two new find images (accepted, the snapshot step run again
after), names and docs checks ok.

## CP10.8 — Thread details, faster; the editors' own logos
Model: Sonnet 5.5 (subagent)

### What was built

1. **Two stages for the header's data** (`ThreadModel::refresh_header`, `thread/model.rs`). New
   `Backend::header_record` (the store record: folder, model, endpoint, archived; git left
   `GitState::Pending`) and `Backend::header_git(cwd)` (git, slow); the old `header_info` stays
   (record plus git in one call, used by the existing tests and as the default of
   `header_record` for a backend that does not split). The record is shown at once; git follows.
   The last git state of each folder is kept for the app's run in a GPUI global (`GitMemory`,
   keyed by the folder with case and slashes folded), so a thread opened again, or another thread
   in the same folder, starts from it: the card dims the git rows (`details::REFRESHING_OPACITY`,
   section id `details-git-refreshing`) and Push waits (`can_push` false) until the new state
   arrives (`ThreadModel::git_refreshing`). A folder not seen yet shows no git rows (no skeleton).
   Reads still do not pile up (one at a time, a request meanwhile runs once more); `header_reads`
   still counts one per refresh. `pause_header_git` / `resume_header_git` hold the git stage for
   tests and the stories (the test executor cannot pause a blocking call).
2. **Editor detection once per run:** it already was (`AppModel` reads the editors once when the
   backend is attached; `Core::editors` keeps them for the session). Kept, and now pinned by a
   test (`opening_threads_does_not_look_for_editors_again`). The logos are read in the same
   background task as the editors (attach, and again on the menu opening or Settings opening),
   never per thread.
3. **The editors' logos** (Q3). New `athena_core::editor_icons` (`Core::editor_icon(program)`):
   the program's own icon from its `.exe`, 64 px, converted to RGBA (an icon without alpha gets
   its mask), written as `editor-icons/<path hash>-<mtime>.png` in the data folder (atomically);
   a changed modified time reads again and sweeps the old file; an unreadable icon leaves an empty
   `.none` marker, so it is not retried every start. Only `.exe` programs are asked (a shim such as
   `code.cmd` or a Toolbox script has no icon of its own: the shell would give the generic one).
   `AppModel::editor_icon(&Editor)` hands the file to the card; the button draws it with `img`
   (id `details-editor-logo`), the menu through a new `PopupMenuItem::picture` (the local copy of
   Kit's menu, noted in `kit_menu/mod.rs`; Kit's `Icon` is a one-colour SVG mask). Without a
   readable icon: the bundled Zed / VS Code / Insiders logo, else the code glyph; File Explorer
   keeps its bundled logo (it is not an editor `editors.rs` finds).
4. **Windows API.** `PrivateExtractIconsW` (user32) rather than the shell's `SHGetFileInfo`:
   the latter returns 32 px and, for a program with no icon, the generic application icon (which
   would be drawn as that editor's logo). New `windows` features for `athena_core` only:
   `Win32_Graphics_Gdi` and `Win32_UI_WindowsAndMessaging` (already enabled workspace-wide, so no
   new crate and no `Cargo.lock` change). `image` (already a core dependency) encodes the PNG.

### Timing check (not a perf investigation)

`cargo test -p athena --lib timing_of_the_two_stages -- --ignored --nocapture` (an ignored
measurement, `thread/header_tests.rs`), against this repository (18 changed files) through the
real `CoreBackend`, debug build, four runs: **record 0.09 to 0.12 ms** (the rows shown), **git
318 to 340 ms**, so one step before was about 0.32 s. This machine did not reproduce the user's 1
to 2 seconds for git; the card now no longer waits for it whatever it takes, and the second open
of a folder shows its last state at once. The first icon read of each editor (a cache miss) was
not timed separately; it runs in the editors' background task, and later starts only stat each
program.

### Tests

- `athena_core` `editor_icons::tests` (7): every `KNOWN` editor gets a PNG and a hit reads nothing,
  a changed modified time reads again and removes the old file, two programs do not share a file,
  an unreadable icon is `None` and not retried until the program changes, a missing program leaves
  nothing, a `.cmd` shim is not asked, and (Windows) `explorer.exe` gives a 64 px PNG with colour
  and transparency.
- `athena` `thread::header_tests::details` (6 new): first frame has the open row and no git rows
  with git pending (the context row too), the last state is shown dimmed with Push unavailable
  and replaced when the new one arrives, a second thread in the same folder (other case) starts
  from the last state, opening threads does not look for editors or logos again, each `KNOWN`
  editor shows its own logo on the button and falls back without one, the menu's logos by
  editor id. `core_backend`: `the_record_stage_leaves_git_to_the_second_stage`.
- Gallery `thread-details`: new states `stages`, `logos`, `menu-logos` (both themes), with layout
  tests (`gallery::details::tests`, 2 new).

### Snapshot differences (`scripts/native/check.ps1`)

Build, tests, names and docs checks ok; the snapshot step reports **2** differences, both the
`thread-details` story (it grew from 11 to 14 states, so the image is wider: 6214 to 8050 px; the
states that existed are unchanged by eye, the three new ones are in the right of the image):

- `target/claude/snapshots/thread-details-t3-dark.diff.png`, `...dark.actual.png`
- `target/claude/snapshots/thread-details-t3-light.diff.png`, `...light.actual.png`

Baselines **not** accepted (no `-Update` run). I looked at the dark image's `stages` and
`menu-logos` cells: the faded git rows under "Open in Zed", and the menu with a coloured logo per
editor (the story's logos are generated discs, not real icons) and File Explorer's own.

### Deviations and doubts

- `GitState` gained a `Pending` variant (every match on it handles it: the header chip draws
  nothing, the card shows the open row).
- The refreshing mark also shows after every turn end and window refocus, for the length of one
  git read (the plan asked for "marked as refreshing"); if the dimming flickers too much in use,
  the mark could be limited to the first read of a folder.
- A real icon was checked only for `explorer.exe` in a test; a visual look at real editor icons
  (PyCharm, Cursor) needs a machine with them, the user's checklist below does this.
- `PopupMenuItem::picture` draws 16 px images at the icon's place; File Explorer's bundled glyph
  sits about 2 px left of the pictures in the menu image (the glyph's own padding, as before).
- Gallery stories write PNGs to `%TEMP%\athena-gallery-editor-logos` (a few small files, not a
  test folder under rule 8's sweep).

### For the reviewer

1. Read `ThreadModel::refresh_header`: the loop (stage one, `Next`, stage two, `again`) must never
   leave `reading` true (a read that errors, a paused stage, a request meanwhile). Check the
   `again` path when stage one finds git already there (a backend without the split).
2. Is a global per app (`GitMemory`) the right home for the per-folder cache (it dies with the
   app, shared by all threads)? Unbounded, but one small entry per folder.
3. `editor_icons.rs` `unsafe`: `PrivateExtractIconsW` with a 260-wide zero-filled buffer (paths of
   260 or more UTF-16 units are refused, so no icon for those), icon and the two bitmaps freed by
   guards, `GetDIBits` into a buffer of exactly w*h*4. Is refusing long paths acceptable?
4. Decide whether the dimming on every refresh (not only the first read of a folder) is wanted.
5. The kit_menu change is small (`picture` on the Item variant); check `has_left_icon` so the
   rows with and without a picture stay aligned.
6. Accept the two `thread-details` snapshots if the three new states look right.

### The user's checklist

1. Open an existing thread in a big repository: the card shows the folder, **Open in** and the
   context at once; the branch, Push and Changes come a moment later.
2. Open another thread in the same folder (or come back): the branch rows are there at once,
   faded, then light up; Push does not react while they are faded.
3. Open the **Open in** arrow: every editor has its own logo (PyCharm, Cursor, ...); an editor
   with no readable icon has a code symbol; File Explorer a folder.
4. Look in `%APPDATA%\athena\editor-icons`: one small PNG per editor.

### Visual check (Haiku 5.5)

- `thread-details-t3-light.actual.png`: unexpected — the 11 old states match the baseline in order and layout by eye; `stages` (second row, middle) shows dimmed git rows with a grey Push; `menu-logos` (near x 1965 of 2576) shows Zed, VS Code and File Explorer pictures aligned with their text; but the `logos` button (near x 990 and 2160) looks identical at this scale to the old generic glyph, so the own-colour image is not confirmed.
- `thread-details-t3-dark.actual.png`: unexpected — same as light: old states unchanged by eye; dimmed git rows in `stages` stay legible; the Open in menu rows align; the `logos` button glyph cannot be told apart from the old one, so the own-colour button image is not confirmed.
- Not seen: pixel-level spacing, icon sizes against the bundled logos, and exact dimming values; the image is 8050 px wide and only a downscaled view was available.

### Review (Opus 5.5)

Verdict: sound; four fixes, none of them in the design.

Checked and kept:

- **`refresh_header`'s loop** never leaves `reading` true while the model lives: a record that
  errors (`git_refreshing` false, `again` honoured), a backend without the split (git already
  there: no stage two, `Next::Again` or stop), a held stage (`reading` false, resumed by
  `resume_header_git`), a request during stage two (applied, then both stages again). Only a
  dropped model leaves it, with nothing left to read. A thread's model is one session, so no
  result lands on another thread; a moved folder is guarded by the `cwd` match in stage two.
- **`GitMemory`** as a GPUI global for the run: right home (shared by every thread of the window,
  gone with the app); one `GitState` per folder seen, no bound needed. Every refresh overwrites its
  folder's entry, so turn end and refocus keep it current.
- **`GitState::Pending`**: every match is exhaustive (header chip: nothing; the card's `if let
  Repo` shows no rows); no wildcard hides it.
- **`editor_icons.rs`**: `PrivateExtractIconsW` gets a zero-filled 260-unit buffer (`&[u16; 260]`
  is the `windows` signature) and a one-element slice; `0` and `u32::MAX` (file not found) are
  handled; the icon, both `GetIconInfo` bitmaps and the screen DC are released by guards on every
  path; `GetDIBits` asks a top-down 32-bit DIB into exactly `w*h*4` bytes. Alpha: icon bitmaps
  hold straight (not premultiplied) alpha, what PNG wants; an icon with no alpha takes it from its
  mask. Refusing paths of 260 units or more only loses the logo (code glyph): acceptable. No COM
  (`PrivateExtractIconsW` and GDI are thread-free). The program path comes from `editors.rs`
  detection only, the cache name is a hash: no traversal. All of it runs in GPUI's
  `background_spawn` (not a tokio worker). No new crate, `Cargo.lock` unchanged (two more
  features of the workspace's `windows`). Files of editors that were uninstalled stay (one small
  PNG per program ever seen): not swept, not worth a sweep.
- **Detection once per run**: the attach now always runs the background look (without
  `refresh`: the core's cached list) so the logos are read; pinned by
  `opening_threads_does_not_look_for_editors_again`.
- **`PopupMenuItem::picture`**: recorded in the `kit_menu/mod.rs` header with the other local
  changes, as that copy's rule asks; `has_left_icon` counts it, so rows stay aligned.
- Gallery logos in `%TEMP%\athena-gallery-editor-logos`: eight fixed file names, overwritten each
  run; it does not grow, so not a rule 8 leak. Left.
- Names and docs checks, rule 4 (no schema change), rule 6 (nothing the model sees): fine.

Fixed:

1. **The dimming flickered after every turn end and refocus** (the implementer's doubt 4). The
   rows now dim only when git takes longer than `GIT_DIM_AFTER` (150 ms,
   `thread/model.rs`; a timer with a read counter, so a timer of an earlier read dims nothing; a
   read run again meanwhile does not blink); Push waits from the start all the same (a click in
   the grace does nothing; it is drawn unavailable only once dimmed). `ThreadModel::git_dimmed`,
   `set_git_grace` (the `stages` story sets zero). New test
   `a_quick_git_read_does_not_dim_the_rows_a_slow_one_does`; the `hold_git` helper lets the
   grace pass.
2. **Push at a quarter opacity** in a dimmed section ("2 commits" hardly legible in dark): the
   row's own 0.5 is not applied inside a dimmed section.
3. **Menu pictures were 16 px** where Kit's `xsmall` icons are 12 px (`size_3`): the logos were
   larger than the bundled Zed / VS Code ones and their labels sat 4 px right of File Explorer's
   (seen in the zoomed crop). Now 12 px.
4. `editor_icons::remove_older` could remove the PNG of the very state it was about to keep if
   two looks ran at once (not possible today: the model reads one at a time); it now spares that
   file.

Visual check (zoomed crops of the 8050 px images): the 11 old cells are **pixel-identical** to
the approved baselines (the first 1832 px, and the rest shifted by the three new cells' 1836 px,
both themes). The `logos` button draws the story's blue disc, not the glyph, at the glyph's size
and place; the `stages` card has a first card with Open in, Context and Requests and no git rows, and
a second with the dimmed, legible rows; `menu-logos` after fix 3 lines the picture rows up with File
Explorer's. Baselines accepted for `thread-details-t3-light` and `-dark` only.

Runs (CARGO_TARGET_DIR=target/claude): `athena_core` 261; `athena_runtime --test turns` 260
passed, 7 ignored; `athena-acp` 90 + 68; `athena --lib` 1009 passed, 4 ignored;
`scripts/native/check.ps1` all ok after accepting (snapshots, names, docs).

## CP10.9 — Sidebar and title bar polish
Model: Sonnet 5.5 (subagent)

### What was built

1. **Settings and Usage in the title bar** (`workspace.rs`, `panel_toggles`): two 28 px ghost
   buttons (`open-settings`, `open-usage`), a 1 px divider (`toggles-divider`, 16 px tall,
   `palette.border`), then the panel toggles as before (details, drawer, right panel). They are in the
   block at the right of the bar whether or not a thread is open, so **Settings stays reachable on
   the welcome page, on the new-thread page and on the empty window** (the block is the frame's, not
   the header's; `thread/header.rs` only has a header line saying so). Ctrl+, and the palette are
   unchanged. The sidebar's bottom bar had nothing else in it, so it is **gone** (`footer`,
   `SidebarEvent::OpenSettings` and `OpenUsage` removed); the list now runs to the window's bottom edge.
   The ids are `open-settings` / `open-usage` (the old `settings` clashed with the modal's own id).
   The block's width is budgeted: `TOGGLES_WIDTH` 68 to 137 (pinned by a test against the real
   layout).
2. **Narrow windows**: the room the header gets is 69 px smaller. Two measures so that nothing
   overlaps and the title is the thing that gives: (a) below `HEADER_NEEDS` (70 px) of room the
   **Usage** button is left out (only the smallest window, 640 px, with the 256 px sidebar open;
   Usage is still a page of Settings, `/usage` and the palette); (b) below `PROJECT_NAME_ROOM`
   (110 px) the project crumb is its **monogram alone** (`thread/header.rs`; the name's tail never
   shrinks and pushed past the buttons; the tooltip still names the project).
3. **Ages** (`sidebar/data.rs`, `relative_time`): `now`, `5m`, `3h`, `29d`, then `1mo` from 30 days,
   `1y` from 12 months. A month is 30 days and a year 12 months (360 days), so the steps meet.
4. **The row highlight, what clipped it**: the thread row's *actions backdrop* (the pencil, archive
   and trash buttons' `absolute right_0` div with a solid fill, `actions_bg`) is a square drawn over
   the row's right edge whenever the row is hovered or has the keyboard cursor; the row's own fill is
   rounded (`rounded(MD)`) and `overflow_hidden()` does not help, because GPUI's overflow mask is a
   rectangle, not the rounded shape (CSS's `overflow-hidden rounded-md`, which t3code's
   `SidebarThreadRow.tsx` line 985 relies on, clips to the curve; t3code's own action buttons are
   `bg-transparent`). Not the list's right padding or a scrollbar gutter (the list is `px(8)` and has
   no gutter). Fix: the backdrop is rounded on its right side (`rounded_tr`/`rounded_br` MD).
   Module header cites t3code.
5. **The app icon** (`scripts/make-app-icon.py`, `crates/native/assets/athena/athena.ico`; `mark.svg`
   and the welcome page's `brand_mark` are untouched, Q2): the ground is a vertical gradient `#2d2d2e`
   to `#0b0b0c`, the glyph `#fefefe`, 0.86 of the old size and optically centred (the script measures
   the glyph's bounding box and centre of mass on a 512 px render and centres a point 60% of the way
   from the box's centre to the centre of mass; it prints the result: translate(12.3761 47.1367)
   scale(0.02876)). The rounded corners are as before. The script now also needs Pillow:
   `~/.local/bin/uv.exe run --no-project --with resvg-py --with pillow python scripts/make-app-icon.py`.
   The ico still has 16, 24, 32, 48, 64, 128 and 256 px (PNG entries), so `installer/athena.nsi`
   (uses the file by path) and `app_id.rs`'s test (checks the installer's id and files) hold: ran green.

**Where Zed's colours came from:** Zed's repository is on this machine
(`C:\Users\alexandros\repos\zed`, `crates/zed/resources/app-icon@2x.png`, the stable channel). I read
pixels of its ground away from the glyph, in my own scratch script: across the top edge
`#222325 #2a2929 #333232 #2f2d2c #303032` (mean about `#2d2d2e`), across the bottom edge all about
`#0b0b0c`, the left and right columns between the two; the glyph's white `#fefefe`. Only these numbers
are used (written with their source in the script); no artwork, no file of Zed's is in the repository.
Zed's stable icon is a dark grey gradient, not coloured (its Preview channel is blue; I used the
stable one, the app people know).

The new icon (16, 32 and 256 px, taken from the .ico itself):

![16 px](phase-10-icon-16.png) ![32 px](phase-10-icon-32.png) ![256 px](phase-10-icon-256.png)

Files: [16](phase-10-icon-16.png), [32](phase-10-icon-32.png), [256](phase-10-icon-256.png).

### Tests

- `relative_time_is_t3codes_compact_form` (data.rs): 29 d = `29d`, 30 d and 31 d = `1mo`, 59 d `1mo`,
  60 d `2mo`, 11 months `11mo`, 12 months minus a millisecond `11mo`, 12 months and 365 d `1y`, 800 d `2y`.
- `workspace_tests::settings_and_usage_are_in_the_title_bar_not_the_sidebar`: three window sizes, the
  sidebar open and collapsed, no thread: the buttons, the divider and the toggles in order, inside the
  block and the bar, the block exactly `TOGGLES_WIDTH`, clear of the caption buttons; no
  `sidebar-footer`, no theme button.
- `header_tests::settings_and_usage_sit_before_the_toggles_and_the_title_gives_way_first`: with a
  thread and a 340-character title at 640, 760, 900, 1100 and 1920 px, sidebar open and collapsed:
  order, no overlap, block width = the frame's budget (less Usage when it is left out), the header ends
  before Settings, the title is cut (ellipsis); Usage is left out and the project crumb is the
  monogram exactly in the 640 px / open-sidebar case.
- `settings::tests::the_title_bars_settings_button_opens_it` and `..._the_usage_button_opens_usage`
  now click the real buttons (they emitted the removed sidebar events).
- Header tests adjusted: the model chip (needs 560 px of room) no longer fits beside an open sidebar
  at 1100 px, so `the_git_and_model_chips_come_and_go_with_the_room` uses 1200 px for "both" and
  1040 px for "git only" (it was 900).
- Snapshot-feature pixel test `gallery::snapshots::the_open_row_under_the_pointer_has_four_round_corners`
  (new story `sidebar-corners`, the open thread under the pointer, both T3 themes): the corner pixel at
  all four corners is the sidebar's colour and equal to the top left's, not the row's fill. I did not
  run it against the old code to see it fail (the old state is easy to restore by deleting the two
  `rounded_*` lines); the images show the round corners.
- Runs (`CARGO_TARGET_DIR=target/claude`): `athena_core` 261 ok; `athena_runtime --test turns` 260
  ok, 7 ignored; `athena-acp` 90 + 68 ok; `cargo build --workspace --locked` ok; `athena --lib` 1010 passed, 4 ignored (after the last change);
  `scripts/native/check.ps1`: build and tests ok, names and docs ok,
  snapshot step lists the differences below (not accepted).
- `cargo fmt -p athena -- --check` is not clean on files I did not touch (`bin/gallery.rs`, `app_id.rs`,
  ...) already; I did not run `cargo fmt` (it would reformat unrelated code).

### Snapshot differences (`scripts/native/check.ps1`)

**22**: 20 changed, 2 new (no baseline); none accepted, no `-Update` run. Every path is under
`target/claude/snapshots/` (`<name>.diff.png`, `<name>.actual.png` beside it):

- `app-frame-t3-light`, `app-frame-t3-dark`, `app-frame-delta` (6154 to 6156 px): the buttons at the
  top right of the bar and no bottom bar in the sidebar.
- `settings-modal-t3-light` (4662 px), `settings-modal-t3-dark` (4470), `settings-modal-narrow-t3-light`
  (810), `settings-modal-narrow-t3-dark` (746); `settings-t3-light` (1575), `settings-t3-dark` (1576):
  the frame behind the settings, same cause.
- `sidebar-t3-light`, `sidebar-t3-dark`, `sidebar-delta` (about 11.4k px), `sidebar-more-t3-light`
  (5891), `sidebar-more-t3-dark` (5915), `sidebar-waiting-t3-light/-dark` (3014 / 3013),
  `sidebar-containers-t3-light/-dark` (10288 / 10344), `empty-states-t3-light/-dark` (767 each):
  the bottom bar is gone; in `sidebar` the hover state also has the round right corners.
- New: `sidebar-corners-t3-light.actual.png`, `sidebar-corners-t3-dark.actual.png`.

I looked at: `sidebar-corners-t3-dark.actual.png` (the open row under the pointer: round at both ends,
the three buttons inside it) and the top of `app-frame-t3-dark.actual.png` (gear, chart, a thin
divider, then the two panel toggles and the caption buttons, "No active thread" in the drag zone). I
did not look at the other 20 individually: they are for the visual check.

### Deviations and doubts

- The sidebar's bottom bar is **removed entirely** (the plan said it "keeps what else it has": it had
  nothing else). If the user wants the empty strip back (e.g. for later items) it is one `div`.
- Usage is left out of the bar in the 640 px / open-sidebar case and the project name in a header with
  under 110 px: not in the plan; needed because the existing "very long titles, names and branches never
  overflow" test (and real use at the smallest window) broke with 69 px less room. A wider-than-default
  sidebar at 640 px still overflows a long project name's tail by a little (it did before, with less
  margin).
- The model chip now needs a 1147 px wide window with the sidebar open (it was 1078); at 1100 it is gone
  (it is also in the composer and the details card).
- The divider is after Usage and before the details toggle (my reading of "after a thin divider").
- Zed's stable icon is dark grey: the new icon is a near-black gradient, a small step from the old
  flat black. Say if you wanted Zed's blue Preview colours.
- `OPTICAL` (0.6) and `GLYPH_SCALE` (0.86) are my judgement; a 0.05 change is a one-line edit and a
  rerun.

### For the reviewer

1. Is removing the sidebar's bottom bar right, or should an empty bar (same height as the title bar)
   stay for alignment with the drawer? Nothing else aligns with it.
2. Confirm the clip diagnosis in `sidebar/render.rs` (the `actions` backdrop): the folder headers'
   action slot has no fill, so it has no such corners; the `Show more` row and the filter rows have only
   a hover fill. Anything else drawn at a row's right edge with a fill would need the same.
3. The compact rules in `workspace.rs` (`HEADER_NEEDS`, `USAGE_BUTTON_WIDTH`) and `header.rs`
   (`PROJECT_NAME_ROOM`): are they the right way to keep the title in front at 640 px, or would you
   rather shrink the sidebar's default there? Both numbers are for the default text size.
4. `make-app-icon.py`: the glyph measuring loop is plain Python over 262k pixels (about a second);
   fine for a script run by hand. It now imports Pillow; `docs`/RELEASING mention of the run line, if
   any, would need `--with pillow` (I found none).
5. Look at the icon files linked above at 16, 32 and 256 px (the gradient is subtle at 16 px) and at
   the 20 other snapshot images; accept the baselines (`check.ps1 -Update`) if they are as described.
6. The user guide says "the gear at the top right of the window" (`settings.md`,
   `getting-started.md`) and describes the new ages (`projects-and-threads.md`); the bundled `athena`
   skill never names these buttons (it says "Settings"), so it is unchanged. `FEATURES.md` has the
   change in the interface bullet. No GAPS entry existed for these items. No CHANGELOG entry (the
   window's end).

### The user's checklist

1. Look at the top right of the window: a gear, a chart, a thin line, then the three panel buttons.
   Click the gear: Settings open (also `Ctrl+,`); close them and click the chart: Usage opens.
2. The bottom of the sidebar has no bar any more; the thread list runs down to the window's edge.
3. Point at the open thread's row, and at another: the highlight is round at the left and the right.
4. A thread older than a month shows `1mo`, `2mo`...; older than a year `1y`.
5. Shrink the window to its smallest with the sidebar open and a thread open: the title shortens, the
   project shows its monogram only, the chart button is gone (the gear stays); nothing overlaps.
6. Start the app from the new build: the title bar's and taskbar's icon is the alpha on a dark gradient.
   (The installer and Start menu icons change when an installer is built from this.)

### Visual check (Sonnet 5.5)

Method: crops at full resolution (baseline above, actual below) of every changed region; icon PNGs upscaled with nearest-neighbour.

- app-frame-t3-light / -dark / -delta: expected — title bar top right: gear, chart, a thin divider, then the two panel toggles and the caption buttons, evenly spaced, divider vertically centred; sidebar bottom bar gone, the list runs to the edge (the "No project" group, hidden behind the bar before, is now visible at the bottom, whole and not clipped).
- settings-modal-t3-light / -dark: expected — same title-bar buttons behind the dimmed modal (both bar copies); bottom-left gear and chart of the sidebar gone; modal unmoved.
- settings-modal-narrow-t3-light / -dark: expected — gear, chart, divider and toggles fit before the caption buttons; "No active thread" title intact, no overlap.
- settings-t3-light / -dark: expected — the only differences are the ages in the Threads rows (`439d` to `1y`, `451d` to `1y`), no layout shift.
- sidebar-t3-light / -dark / -delta: expected — bottom bar gone in all five states; the hovered row ("hi") is now round at both ends (right corners rounded, buttons inside); one thing to note: the diff also shows the `No project` header now visible at the bottom.
- sidebar-more-t3-light / -dark: expected — bottom bar gone; `No project` visible in the third state, faded in the disabled one; no shift.
- sidebar-waiting-t3-light / -dark: expected — bottom bar gone, `No project` shown; nothing else moved.
- sidebar-containers-t3-light / -dark: expected — bottom bar gone; the list's last row (`No project`) is cut off by the story's bottom edge (a scrolled list, not a layout fault); no other change.
- empty-states-t3-light / -dark: expected — the sidebar's bottom-left gear and chart gone, blank space remains in the empty sidebar.
- sidebar-corners-t3-light / -dark (new): expected — the selected, hovered row has all four corners round, the pencil, archive and trash buttons inside the curve, no square right edge; note the long title is cut hard at the buttons ("Fix the sidebar widt", no ellipsis; the backdrop covers it, as for any hovered row).
- Icons 16 / 32 / 256: expected — alpha glyph legible at 16 px, centred (256 px: glyph box x 60-203, y 63-191, centre about 131/127), vertical gradient from `#2a2a2b` at the top to `#0e0e0f` at the bottom, corners rounded; the gradient is hardly visible at 16 px.

Counts: 22 images checked (20 changed, 2 new); 22 expected, 0 unexpected.
Could not see: nothing in the changed regions; the unchanged parts of the wide strips were not looked at.

### Review (Opus 5.5)

Verdict: sound; three small fixes, none in the design.

Checked and kept:

- **Step 1, Settings and Usage** (`workspace.rs`, `panel_toggles`): the block is the frame's, so
  the two buttons are there on the welcome page, the new-thread page, the empty window, with the
  sidebar collapsed and behind the settings modal (`settings_and_usage_are_in_the_title_bar_not_the_sidebar`,
  three sizes, sidebar open and shut; the settings-modal snapshots). `Ctrl+,` / `Ctrl+Alt+S` and
  the palette go through the same `settings.open` command as the gear; the accessible names stay
  "Settings (Ctrl+,)" and "Usage" (what `a11y-check.ps1` looks for, `Settings*`). Nothing uses
  `SidebarEvent::OpenSettings` / `OpenUsage` any more (grep: only the keymap's unrelated
  `OpenSettings` action is left), no dead footer code, no stale `"settings"` / `"usage"` ids.
- **The narrow-window rules**: Usage goes only when the header would get under 70 px (the 640 px
  window with the sidebar open) and the project crumb is its monogram under 110 px; both degrade in
  the right order (title first, then the name, then Usage; Settings and the toggles never) and are
  pinned at five widths. **The model chip**: with the sidebar open it now needs about 1147 px
  (was 1078). At 1280 the header has about 690 px of room, the chip needs 560: shown. At 1100 it
  has about 510: hidden (it was shown before). Accepted: the model is also the composer's button
  and in the details card, and 1100 px is below the usual laptop width; no fix.
- **Step 2, ages (Q1)**: 29 d `29d`, 30 and 31 d `1mo`, 11 months `11mo`, 360 d `1y`, a future
  time and zero `now`. A month is 30 days, so `1y` comes at 360 days, not 365: kept on purpose (with
  365, days 360 to 364 would read `12mo`, which Q1 does not want). The user guide now says "a month
  is counted as 30 days"; the tests already pinned 360.
- **Step 3, the row highlight**: diagnosis right. The actions backdrop (`absolute right_0`, solid
  `actions_bg`) is a square over the row's rounded right edge; GPUI's `overflow_hidden` clips to a
  rectangle. Rounded right corners fix hover, the keyboard cursor and the open row with its buttons
  (pixel test, both T3 themes; `sidebar-corners` and `sidebar` snapshots). Folder headers' action
  slot has no fill.
- **Step 4, the icon (Q2)**: `make-app-icon.py` re-run here gives a byte-identical `athena.ico`; 7
  PNG entries (16 to 256 px, 32-bit, transparent corners); `mark.svg` and `brand_mark` untouched.
  The script reads no file of Zed's: two hex colours and the white, with where they were read.
  Every SVG of the pack has the same glyph transform, so measuring the master and placing every
  size from it is right. The installer uses the file by path, `build_resource.rs` embeds it as
  resource 1 (window class: taskbar, Alt+Tab); `app_id.rs`'s test passes. The previews are 0.4 to
  6 kB and linked from the note; `check-docs.ps1` passes.
- Rules: no schema change, nothing async, nothing the model sees (rule 6), no new crate, the names
  and docs checks pass. The `athena` skill never names the gear or the footer (grep): unchanged.

Fixed:

1. **A literal `\n`** in `sidebar/render.rs`'s module header (a doc line ran on with "\n//! bar)").
2. **The title cut hard under the buttons** (the visual check's note). t3code's buttons take the
   time's place in the flow, so its title ends in an ellipsis; here they lie over it. The backdrop
   now starts with a 16 px gradient from transparent to its own colour, so the title fades out
   ("Fix the sidebar wid..." fading) instead of a sliced glyph. Seen in `sidebar-corners`, both
   themes; the corner test still passes.
3. The user guide said `2mo` "from 30 days" (it is `1mo`); `make-app-icon.py` lost a blank line
   before `def ico`.

Also: the PHASES.md window table said v0.5.6 / v0.5.7 for windows 3 and 4; with window 2 inside
v0.5.4 they are v0.5.5 / v0.5.6 (CP10.7 went out early in v0.5.4).

Left: the hard-coded "Settings (Ctrl+,)" tooltip (as before; `keymap::tooltip` would show
`Ctrl+Alt+S` first). The removed sidebar bar: right to remove (it held nothing else; the drawer
does not line up with it).

**For the user, plainly:** Zed's stable icon is a dark grey gradient, so the new icon is a
near-black gradient, a small step from the old flat black. Zed Preview's icon is blue; if "Zed's
colours" meant that, it is two hex values in `scripts/make-app-icon.py` (`TOP`, `BOTTOM`) and a
rerun.

Snapshots: the 22 listed (20 changed, 2 new) accepted by copying the rendered images after
looking at `sidebar-corners` (both themes) and the title bar's right end; no other baseline
changed.

Runs (CARGO_TARGET_DIR=target/claude): `athena_core` 260 of 261, the known load-flaky `usage_counts_generation_speed_and_the_quota` failed in the full run and passed alone; `athena_runtime --test turns` 260 passed, 7 ignored; `athena-acp` 90 + 68; `athena --lib` 1010 passed, 4 ignored; `scripts/native/check.ps1` all ok after accepting (snapshots, names, docs).

## Windows 3 (v0.5.5): the user's checklist

Folded into the one [v0.5.5 checklist](#v055-the-users-checklist) at the end of this note (the
user's decision of 2026-12-16: windows 3 and 4 ship together as v0.5.5).

## CP10.10 — `@` mentions over every file of every project folder

Model: Sonnet 5.5 (subagent)

What was wrong: the `@` menu searched only the thread's own folder (`complete_path` took the
session's `cwd`), never showed what `.gitignore` leaves out, and the runtime would not have read a
file of another project folder anyway (`@file:` paths had to lie under the session's `cwd`).

What changed:

- **Which folders** (`Core::mention_folders_of_thread`, `mention_folders_of_project`, in
  `crates/core/src/projects.rs`): the thread's own folder first, then the other folders of its
  project, by the recorded membership (`projects.json`, CP10.2), else `project_for_path`. "Other"
  is `Project::other_folders` (`crates/store/src/projects.rs`, an additive method): folders that
  neither hold nor lie inside the thread's folder (a worktree outside every folder reaches all of
  them). The new-thread screen uses the project's folders, primary first.
- **The reference text.** The thread's own folder keeps relative references; a file of another
  folder is mentioned by its full path (`@file:C:/work/site/src/main.rs`). That is unambiguous
  when two folders have a `main.rs`, and it is what the runtime can read: `references::expand_in`
  (new; `expand` is unchanged and calls it) allows the project's other folders besides the
  session's `cwd`. `Runtime::reference_roots` computes them from the session's project, only for a
  message that has an `@file:` or `@folder:` (no store read otherwise). A relative path is still
  the thread's own folder's; `~`, `..` and a folder that is not the project's are still refused
  ("outside the allowed workspace"), as are credential files. A `@folder:` of another folder is
  listed relative to that folder.
- **The search** (`crates/core/src/paths.rs`): `complete(word, &[PathBuf])`. Name search over all
  folders; a result of a project with more than one folder carries `PathItem.folder` and
  `meta` (where in it), shown as `site / src` (`Suggestion::from_item_in`, the existing description
  line; nothing else in the menu moves). Listings (`@src/`, `@file:src/`) read that path in every
  folder (round robin, so the first folder's matches do not hide the others'); a typed full path
  reads only the folder that holds it.
- **Ignored files.** `git ls-files --others --ignored --exclude-standard --directory`: a wholly
  ignored folder comes back as one entry; if it is not a heavy folder it is walked (links not
  followed), up to the cap. Ranking: by match quality first, tracked before ignored within a
  match.
- **Heavy folders (Q5).** `node_modules`, `target`, `.venv`, `venv`, `dist`, `build`, `.next`,
  caches (all of `EXCLUDED`, as before): never walked, not offered by an empty prefix; offered
  (as a folder to drill into) by their name in a name search or a typed prefix; a typed path into
  one lists it (`@node_modules/react/`). `.git`: never listed, searched or entered, even typed.
- **Security.** Every directory read is checked against the canonical root (`inside`): `..` in the
  typed part, an absolute path or `~` outside the folders, a path through a link that leads out,
  all list nothing. Before this change a typed absolute path or `~/` listed any folder on the
  disk; that is closed (it was the same function). `walk` no longer follows directory links.
- **Cache and bounds.** Per folder, 5 s, shared (`Arc`); 20,000 files per folder (tracked first,
  ignored with what room is left); at most 30 results. A cold folder is read on its own thread
  (`std::thread::scope`), so several folders take as long as the slowest. The Backend call already
  runs on `background_spawn` (the menu's request), so no async worker blocks (rule 5).
- **Docs:** `docs/user/getting-started.md` (the `@` bullet; there is no separate composer page),
  FEATURES.md. GAPS.md had no item for this. No schema change; no CHANGELOG entry.

Measured (debug build, this machine; not tuned): the composer has no debounce for `@` (each word
change asks, the newest answer wins), so the figure is the answer time.

| Case | Cold (listing read) | Cached |
|---|---|---|
| the repository + its worktree (about 1,000 files each, a 51 GB ignored `target/`) | 263 ms | 23 ms |
| 3 synthetic folders, each 20,000 files + 30,000 in an ignored `node_modules/` + 5,000 in an ignored `out/` | 353 ms | 165 ms |

The cached figure of the large case is the ranking over 60,000 names in a debug build (release is
several times faster). `ignored: 0` there is the 20,000 cap being met by tracked files first.
`measure_the_name_search_over_real_folders` (ignored test, env `ATHENA_MEASURE_FOLDERS`) repeats it.

Tests: `paths.rs` (ignored after tracked and a file in an ignored folder found, a typed path into
`node_modules`, `.git` never, a second folder with a name clash and full-path references, traversal
and outside paths refused, a link out not followed (skips itself without the privilege to make a
link), the cap); `references.rs::other_project_folders_are_read_by_their_full_path`;
`turns.rs::at_references_reach_the_projects_other_folders_by_full_path_only` (a real turn: the
other folder read, a stranger folder refused); `sessions/tests.rs::the_at_menu_searches_the_threads_own_folder_then_its_projects_others`;
`composer/tests/input.rs::a_result_of_another_project_folder_names_its_folder_and_picks_its_full_path`.
Story: `composer-mentions` has a new state `at-menu-folders`.

Results: `cargo build --workspace --locked` ok; `athena_core` 268, `athena_tools` 409,
`turns` 261, `athena-acp` 68, `athena --lib` 1011, all passed (none of the known flaky ones failed
this run). `scripts/native/check.ps1`: layout, names and docs checks ok; snapshots: 2 differences,
both the new state making the sheet wider (3736x888 to 5228x888), nothing else moved:

- `target/claude/snapshots/composer-mentions-t3-light.diff.png` and `.actual.png`
- `target/claude/snapshots/composer-mentions-t3-dark.diff.png` and `.actual.png`

Baselines are not accepted (`crates/native/snapshots/composer-mentions-t3-{light,dark}.png` need
the reviewer's `-Update` once the new cell is judged); no other baseline was touched.

### For the reviewer

1. The plan said "verify the runtime's expansion resolves every folder's references": it did not
   (it allowed only the session's `cwd`), so `expand_in` and `Runtime::reference_roots` are new.
   Check that widening is right: only the session's project's folders that neither hold nor lie
   inside the thread's folder, only for `@file:` / `@folder:`, still under the credential check.
2. A project folder that *holds* the thread's folder is not offered (the thread started in a
   subfolder keeps searching its subfolder, as before). Say so if you want the whole folder.
3. `listing` used to read any typed absolute path or `~/` (outside the project): closed now, on
   purpose. Is there a use of that I missed? (`complete` is called only by the Backend's
   `complete_path`.)
4. The heavy folders are listed by name in a name search (`@node` offers `node_modules/`), which is
   my reading of "entered only when the typed path goes into them": offered, not entered. `dist`
   and `build` are treated like `node_modules` (all of `EXCLUDED`, not only the three the plan
   names).
5. Ranking is by match quality first, ignored after tracked only within the same match, not "all
   ignored files last". An exact-name ignored file thus beats a fuzzy tracked one.
6. The 20,000 cap is per folder and tracked files take it first; a huge tracked tree shows no
   ignored files at all.
7. The folder shown is the existing description line (`site / src`), no new column; the
   narrow composer (352 px) was not given its own state.
8. The link test depends on the privilege to create symlinks; I did not confirm that it ran here.
9. The measurement is a debug build, with no composer debounce to compare to: if one is wanted
   for `@`, it is a separate change.
10. Snapshot baselines `composer-mentions-t3-{light,dark}.png` are left for you to update.

### The user's checklist (for this checkpoint)

1. Add a second folder to a project (the project's page, **Add folder**). In a thread of it, type
   `@` and part of a file name that exists in both: each result says which folder it is in
   (`athena / src`, `site / src`); the second folder's is inserted as a full path.
2. Send it: the agent has read that file (the message shows the chip; the model gets the file).
3. Put a file in `.gitignore`, then type `@` and its name: it is found, after tracked ones.
4. Type `@node_modules/` in a project with one: its entries list. `@.git/` lists nothing.

### Visual check (Haiku 5.5)

Method: numeric RGB comparison of each cell against the baseline, then crops at full resolution of the new cell (`at-menu-folders`), both themes. Cell order in the actual images: cell 1 the single-result menu (unchanged), cell 2 the new `at-menu-folders` (x 1492-2980), cells 3 and 4 the old sent-message and narrow composers, shifted right by 1492 px.

- composer-mentions-t3-light: expected — cell 2 (x 1492-2980) shows four `@ma` results, each name bold dark then its folder in muted grey after a gap (`athena / src`, `website / src`, `main.css website`, `mail/ website`); the first row (`athena / src`) has the selected grey highlight across the full menu width; rows 64 px apart, the same pitch as the single-result menu in cell 1, menu bottom at y 560 as there; no truncation; the composer below is unchanged. Cells 1, 3 and 4 are pixel-identical to the baseline's cells (after the shift).
- composer-mentions-t3-dark: expected — same layout and row pitch; the selected row is a slightly lighter band (23 vs 14 grey) on the dark menu; names bright, folder text muted grey; old cells pixel-identical after the shift.

Counts: 2 images checked (2 changed), 2 expected, 0 unexpected.
Could not see: the description colour as token values (judged by eye, not sampled); the narrow composer's `@` menu (not in the story).

### Review (Opus 5.5)

Verdict: sound, with one small hole in the `.git` rule fixed; no security finding in the runtime
widening.

Security, the runtime (`expand_in`, `Runtime::reference_roots`):

- The extra roots come only from the store's projects and the recorded membership
  (`projects.json`, through the same lookup the prompt uses), never from the message or the model.
  `start_turn` is reached only by a user's message (the app, the editor agent); no tool or
  subagent path expands references. Core's `mention_folders_of_thread` and the runtime use the
  same rule (`Project::other_folders`), so what the menu offers is what the runtime reads.
- Containment is unchanged and per root: the target is normalised lexically (`..` gone), then
  canonicalised (links, junctions, 8.3 names, trailing dots and spaces resolved; a nonexistent
  path stays lexical and fails "not found"), and must lie under a canonical root; `\\?\` and
  `\\.\` are refused before; drive case is ignored in the comparison. The credential checks
  (home credential folders, sensitive home files, `is_secret_file`) run after, for every root. A
  root removed between listing and expansion just fails to match. Overlapping folders are fine
  (any containing root allows). The expansion still goes into the current turn's user message
  only (rule 6).
- Added `references::tests::another_project_folder_cannot_be_left_or_its_secrets_read`: `..` out
  of another folder, a junction in it leading out (by file and by `@folder:`), and its `.env` are
  all refused.

Security, the completion (`paths.rs`):

- The typed absolute / `~` listing hole is closed as claimed: every directory read goes through
  `inside` (canonical, component-wise).
- **Fixed:** "`.git` never, even typed" held only for the exact spelling: `@.GIT/`,
  `@file:.git./` or `@folder:.git /` listed the repository's `.git` (Windows opens all of them).
  `is_git_name` (any case, trailing dots and spaces) now filters the typed parts and the entries,
  and `inside` refuses a folder whose real path below the root has a `.git` component (which also
  covers an 8.3 short name). Test: `git_is_not_entered_by_another_spelling`.
- **Fixed:** the link test returned early without the symlink privilege, passing without
  testing anything; it now falls back to a junction
  (`mklink /J`, no privilege), checks the link really reads the outside folder, and removes the
  link only.
- **Fixed:** cold reads were not shared: the menu asks on every key with no debounce, so typing
  while a large folder was cold started one full `git ls-files` + walk per key per folder.
  `files_of` now takes a per-folder gate and re-checks the cache, so one read serves them all.
  Threads per request stay one per cold folder (bounded by the project's folders).
- Small: the full-path branch sliced a string by a length measured on its lowercased form (a panic
  on some non-ASCII names): now `get`. `mention_folders_of_project` read a stale non-path project
  id against the app's working folder: now only a full path.

Judged and left:

- Q5 treatment of all of `EXCLUDED`: acceptable. In a git folder tracked files come from
  `git ls-files` unfiltered, so tracked source under `dist/` or `build/` *is* found; only ignored
  ones (and every file in a non-git folder's walk, as before) are skipped. Offering a heavy folder
  by its name and entering it only by a typed path matches the decision.
- Ranking by match first, ignored after tracked within a match: right (an exact ignored name
  should beat a fuzzy tracked one).
- The 20,000 cap per folder taken by tracked files first (a huge tracked tree shows no ignored
  files): acceptable and written above (item 6); the `--directory` output is bounded by the git
  timeout, not by size (as the tracked listing already was).
- A project folder that holds the thread's folder is not offered (doubt 2): conservative and
  consistent with the runtime; left for the user to ask for.
- `git ls-files` honours the repository's own config (`core.fsmonitor` can run a program); the app
  already runs git in these folders elsewhere (status, diff), so it is not new here: a hardening
  for all of core's git calls, not this checkpoint's.
- Paths with spaces: picking a result quotes them (`Chip::of`), and the runtime reads quoted paths,
  so a folder like `My Projects` works.
- No new layout assertion: the folder uses the existing description line; the input test checks
  the text and the story cell shows it. Narrow composer not covered (as noted).

Ground rules: no schema change (`other_folders` is a method), no new dependency, names and docs
checks pass, the view reads `Suggestion` only (the Backend calls `athena_core`). Snapshot
baselines `composer-mentions-t3-{light,dark}` accepted after looking at the new cell.

Results: `athena_core` 269, `athena_tools` 410, `turns` 261, `athena-acp` 68 (+90 unit), `athena
--lib` 1011, all passed; `scripts/native/check.ps1` all ok after accepting the two baselines
(layout, snapshots, names, docs).

## CP10.11 — File tree, hidden files and the right-click menu

Model: Sonnet 5.5 (subagent)

What changed:

- **Hidden files (Q4).** `panel/tree.rs` leaves out entries whose name starts with a dot unless
  `Tree::set_show_hidden`; `list_dir` still reads everything. `__pycache__` stays (dimmed as
  ignored). A file revealed by name (`Tree::reveal`: a link, the finder, and what a write
  selects) keeps itself and the folders above it visible (`forced`), so what the user opened is not
  lost to the filter. A folder with only hidden entries says "Only hidden files"; a project with
  only hidden entries says so with the hint. Toolbar: an eye button "Show hidden files" (selected
  when on); the choice is `UiState::show_hidden` in `native-ui.json` (default off; the workspace
  hands it to the panel at start and saves it from `FilesEvent::HiddenChanged` →
  `RightPanelEvent::ShowHidden`).
- **The menu** (`menu::tree_items`, `TreeTarget`, `TreeAction`, `TreeMenu`; table in the module
  header): New file, New folder, Reveal in File Explorer, Open in terminal, Open in editor, Cut,
  Copy, Paste, Duplicate, Copy path, Copy relative path, Mention in the message, Rename, Delete,
  Collapse all, by target (background, folder, file, ignored). Right press on a row or on the empty
  part of the list; a row that is a link out, a note or the draft opens nothing. Labels are
  sentence case, as the app's other menus ("Copy path"), not Zed's capitals.
- **Typed in the tree.** New file/folder add a draft row (`RowKind::Draft`) first in the folder;
  Rename turns the row's name into a field (stem selected). Enter commits through the backend, a
  refused name is a toast and the field stays; Escape or a click elsewhere cancels. F2 renames,
  Delete asks to delete, Escape cancels (`TreeRename`, `TreeDelete`, `TreeCancel`, bound in the
  `FileTree` context; the arrow keys are the field's while typing).
- **Delete** asks in a bar under the tree (the Diff tab's revert bar shape), then moves to the
  Recycle Bin.
- **Cut/Copy/Paste** use the tree's own clipboard (`Clip`), not the system's; a cut row is dimmed.
- **Core** (`athena_core::file_ops`, `Core::file_new/rename/paste/duplicate/delete`, all blocking;
  the app calls them from `background_spawn`): see the module header for the rules. The path
  policy of the file view was **moved** from `panel/fs.rs` into `athena_core::project_path`
  (`lexical`, `below`, `odd_name`, `links_stay_inside`, `plain`, `keep_out`/`kept_out`/`private`);
  `fs.rs` imports them, behaviour unchanged (all its tests pass). Writes are stricter than reads:
  no link or junction at all on the way or as the entry.
- **Recycle Bin:** `SHFileOperationW` (`FO_DELETE`, `FOF_ALLOWUNDO | NOCONFIRMATION | NOERRORUI |
  SILENT | WANTNUKEWARNING`). No new dependency (`windows` already has `Win32_UI_Shell`).
- **Backend seam:** `project_new/rename/paste/duplicate/delete/abs/reveal`, `terminal_spawn_in`
  (new terminal in a folder: `TerminalGroup::new_terminal_in`, `RightPanel::open_terminal_in`).
  Mention: `FilesEvent::Mention` → `RightPanelEvent::Mention` → `Workspace::mention` →
  `ComposerView::mention` (appends the `@file:`/`@folder:` reference as a chip with a space).
- **Fixture:** `FixtureFiles` logs writes (`edits`, `shown`) and applies them (disk project: the
  core's functions, with delete removing for good; virtual project: files in memory, a folder only
  logged).
- Docs: user guide `panes.md` (Files section) and `shortcuts.md`, FEATURES.md, ARCHITECTURE.md.
  No schema change, no CHANGELOG entry.

Tests: `file_ops` (11 + 1 ignored): new file/folder and taken names, bad names and credentials,
outside paths for every write, rename (case change, taken, same name), duplicate naming, paste copy
and move, into itself, credentials not copied, delete through a fake remover, junctions (entry, on
the way, inside a copied folder), folder gone; the ignored one really recycles a file and a folder
(`cargo test -p athena_core file_ops -- --ignored`, run once: it left one small file in the user's
Recycle Bin). `tree.rs` (filter, revealed, only-hidden, draft); `ui_state` (show_hidden);
`menu_tests` (items per target, each item's action); `files_tests` (toggle and saved choice,
new/refused/rename/paste/duplicate/delete flows on a disk project, events, right click opens the
menu, keys while typing); `real_tests` (writes through the real core).

Results: `cargo build --workspace --locked` ok; `athena_core` file_ops 11 passed; `athena --lib`
1036 (1032 before the gallery stories) passed; the check run's `athena` tests passed after the last edits.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, `athena` tests, names and docs checks ok; snapshots: 6 differences, all from this checkpoint:

- `panel-files-t3-{light,dark}`: changed (about 10,700 pixels each): the new eye button in the toolbar, and `.env` / `.gitignore` no longer in the root. `target/claude/snapshots/panel-files-t3-light.diff.png`, `.actual.png`; same for `-dark`.
- New, no baseline: `panel-files-edit-t3-{light,dark}` (hidden off/on, new file, rename, cut, delete question), `tree-menus-t3-{light,dark}` (file, folder, ignored, background menus): `target/claude/snapshots/<story>-t3-<theme>.actual.png`.

Baselines are not accepted.

### For the reviewer

1. The policy move into `project_path.rs` is mechanical; check `fs.rs` still reads the same
   (`pub use ... {keep_out, plain}`).
2. Write policy vs read policy: writes refuse any link; the data folder is kept out via the shared
   `KEPT_OUT` (set by `file_root`). Tree entries `.env` are listed but cannot be made, renamed,
   duplicated, deleted or pasted (Sensitive); folder copy/move refuses a folder holding any.
3. Names typed in the tree, not a bar; blur cancels (a failed commit keeps the field open).
4. Ignored-entry item set is my choice (no New/Cut/Copy/Paste/Duplicate/Mention); the plan left it open.
5. Copy/paste into a taken name makes `name copy`, a move refuses; plan said "refuse a name taken" for new/rename.
6. `FOF_WANTNUKEWARNING`: when the bin cannot take an item, Windows asks before deleting for good;
   not testable here. Long paths over MAX_PATH fail with the shell's code.
7. New file is not opened after creation (the viewer is read-only).
8. Delete on a file shown in the viewer is not noticed by the viewer (the menu is tree-mode only).
9. Open in terminal always starts a new terminal (the 16 limit gives the existing toast).
10. `RightPanel` now subscribes to the Files tab with `subscribe_in` (needs the window).
11. Menu items use `Item::new` closures deferred with `window.defer` so the focus stays in the field.

### User checklist

1. Open a thread, the right panel's Files tab: `.github`, `.env`, `.gitignore` are not shown; click the eye button: they appear; restart the app: the choice is kept.
2. Right-click a folder: New file; type `a.txt`, Enter: it appears first in the folder, selected. Try `CON`: a message, the field stays; Esc closes it.
3. Right-click it: Rename (or F2), change the name, Enter.
4. Copy a file, right-click a folder: Paste. Cut another and paste: the original is gone. Duplicate makes `name copy`.
5. Delete (menu or Delete key): the question; Cancel keeps it; confirm: it is in the Recycle Bin.
6. Reveal in File Explorer, Open in terminal (a new terminal in that folder), Copy path, Mention in the message (a chip in the composer).
7. Right-click a dimmed `target` folder: only look/rename/delete items; right-click the empty area under the rows: New file, Paste.

### Visual check (Haiku 5.5)

Checked by crops at full resolution (one frame per crop, toolbar and tree rows, menus at 1x).

- panel-files-t3-light: expected - eye button sits in the toolbar between the Ctrl+Shift+N chip and the collapse-all icon, unselected; root lists no `.env` or `.gitignore`; dimmed `target` and `debug.log` kept.
- panel-files-t3-dark: expected - same eye button position and root listing as light; contrast of toolbar icons and rows is fine.
- panel-files-edit-t3-light: expected - six frames: eye off, then eye on (pill background, `.env` and `.gitignore` listed after `tools`); "File name" draft row at the top of `src`; rename field on `lib.rs`; `lib.rs` dimmed after Cut; delete bar "Move lib.rs to the Recycle Bin?" with Cancel and red button under the tree, nothing clipped.
- panel-files-edit-t3-dark: unexpected - the draft and rename field fill is pure black, darker than the panel behind it (minor; contrast of the text is fine). Otherwise as light.
- tree-menus-t3-light: unexpected - New file (folder and background menus), Duplicate (file and folder) and Mention in the message (file and folder) have no icon while their neighbours do; background menu's Collapse all is disabled, unclear whether the tree has an expanded folder there. Otherwise expected: file, folder, ignored and background items in the listed order, separators in place, disabled Paste when the clipboard is empty.
- tree-menus-t3-dark: unexpected - the same icon gaps (New file, Duplicate, Mention) and the disabled Collapse all in the background menu. Contrast and separators fine.

Counts: 6 images, 3 expected, 3 unexpected (the two menu images and the dark edit image). No clipped text or overlaps seen.

### Review (Opus 5.5)

Verdict: sound design, the path policy move is mechanical (`fs.rs` reads the same and its tests
pass); four holes in the writes fixed, the visual points fixed, baselines accepted.

Findings and fixes (`athena_core::file_ops`, `project_path`):

1. **Another spelling of a name slipped past the rules.** The checks ran on the path as asked, so
   an 8.3 short name (`GIT~1/config` for `.git/config`) was not seen as git's folder, and
   `paste(["SRC"], "src/deep")` was not seen as "into itself" (the copy recursed until the path
   was too long). `walk` now takes the part that exists as the disk spells it (`canonicalize`, once
   no link is on the way; a result outside the folder is `Linked`) and the rules compare that.
   Test: `another_spelling_of_a_name_is_held_to_the_same_rules` (the short-name half runs where the
   volume makes 8.3 names; it does here).
2. **A rename or move could write over a file** taken between the check and the write: std's
   `rename` replaces (`MOVEFILE_REPLACE_EXISTING`) and `copy` overwrites. Now `MoveFileExW` with no
   flags and `CopyFileW(fail_if_exists)`; a folder copy makes its folder with `create_dir` first and
   only cleans up what it made (before, a failed copy ran `remove_dir_all` on the destination even
   when the name had been taken by someone else meanwhile).
3. **An entry holding the app's data folder** (a project that is the home folder: `AppData`) could
   be renamed, moved, duplicated or sent to the bin; the rule only refused paths *inside* it.
   `project_path::holds_kept_out`, checked for every write that takes an entry whole. Test:
   `an_entry_holding_the_app_data_folder_is_not_taken_whole`.
4. `odd_name` missed the superscript ports (`COM¹`, `LPT³`); added (stricter for the viewer too).
   `recycle` refuses a path with `*` or `?` (the shell expands them; no entry can have one).

Left, with reasons:

- **Check, then write:** a folder on the way swapped for a junction between the check and the call
  is not closed (the module header says so): the window is a few calls, the writes are the user's
  clicks, and the agent's tools have their own policy. Overwriting is closed (2).
- **Delete of a folder holding a junction:** allowed (pnpm's `node_modules` is junctions). The
  Recycle Bin moves the folder whole; when it cannot, `FOF_WANTNUKEWARNING` asks, and the shell's
  permanent delete is expected to remove a reparse point without entering it (Explorer's behaviour since Vista); not tested here, as it needs a bin that refuses the item.
- The implementer's doubts, decided: the tree's own clipboard stays (Explorer interop needs
  `CF_HDROP`, out of scope; the system clipboard is not touched); the reduced menu on ignored
  entries stays (look, copy path, rename, delete is what one right-clicks a `target` for); blur
  cancels (safer than writing a half-typed name; Enter commits); `name copy` stays (Zed's naming,
  which the plan follows); the permanent-delete question is Windows' own dialog. Moving a folder
  that holds `.env` is refused though the name would survive: stricter than needed, harmless.
- The ignored Recycle Bin test stays ignored and says so; no other test reaches `recycle` (the
  fixture and the native tests delete through `delete_with` or test refusals only).

Visual: New file, Duplicate and Mention had no icon because `FilePlus`, `Files` and `AtSign` were
not in the app's Lucide set (`design/icons.rs`); added. The name field's fill was `background`
(pure black in dark), now the panel's own surface (`panel_surface` over `background`). Collapse
all was off in the background menu because the story said no folder was open; the story now has
one open. Viewed in crops: the four menus with every icon and Collapse all on, the edit frames (the
field matches the panel in dark), `panel-files` (the eye button, dot-files gone); baselines
accepted for `panel-files-t3`, `panel-files-edit-t3`, `tree-menus-t3`.

Tests: `athena_core` 282 passed (file_ops 13 + 1 ignored); `athena --lib` 1032 passed;
`cargo build --workspace --locked` ok; `scripts/native/check.ps1` all ok (build, tests, snapshots, names, docs).

## CP10.12: Skills from other folders

Model: Sonnet 5.5 (subagent)

What changed:

- **The folders** (`crates/tools/src/skill_folders.rs`, new): `WELL_KNOWN_FOLDERS` =
  `.agents/skills`, `.claude/skills`, `.codex/skills` under the home folder, on by default (Q6). The
  config record keeps `skills.folders` (added) and `skills.folders_off`;
  `athena_core::skills::{folders, add_folder, remove_folder, set_folder_enabled, apply_config}`.
  Order that wins a name: the user's own, added folders, well-known ones.
- **The page:** Settings ▸ Skills has "Skill folders" under the search group: each folder with its
  count (and how many are hidden by a same-named skill or left out by the check), a switch for a
  well-known one, "Remove" for an added one, "Add folder" (system picker). A shared skill's badge is
  its folder (a long path keeps its end). The text says a change applies to new threads.
- **Read-only, for real.** The plan says "read-only (as now)", but `skill_manage` could patch, edit,
  delete files of and write into an `external_dirs` skill: only project folders were refused. Now
  every external skill is refused (also in the plan preview and the evidence review's apply). The
  agent or the user may `create` a skill of the same name, which then wins (as for a read-only
  project copy).
- **Read with care**, since these folders are written by other tools and are on by default: threat
  scan and size limit on every `SKILL.md` and supporting file (catalog, `skill_view`, `/name`, the
  local index); a `SKILL.md` or supporting file that is a link is never read; a linked skill folder
  is read but a link is never walked into; supporting files must resolve inside the skill; names
  with path or control characters are refused; descriptions are one line; the walk is bounded.
- **Which home:** `SkillsConfig::home`, set only by `athena.exe` and `athena-acp.exe`
  (`skill_folders::user_home`): `ATHENA_SKILLS_HOME` if set, else none when `ATHENA_HOME` is set,
  else the user's home. So tests and test instances never read the real folders.
- Docs: user guide `skills.md`, the `athena` skill, FEATURES.md, ARCHITECTURE.md, GAPS 3.15. No
  schema change, no CHANGELOG entry.

Tests: `athena_tools` 417 passed, 3 ignored (7 new in `skill_folders/tests.rs`: name clash, a folder
that disappears, the checks, junctions, read-only and create over, home choice, refused folders);
`athena_core` 284 passed, 2 ignored (well-known on / switched off / kept across a restart; added
folder, clash, disappears, refusals); `athena_runtime --test turns` 261 passed, 7 ignored;
`athena_runtime --lib`, `athena_prompts`, `athena-acp` passed; `athena --lib` passed (a layout test
of the folders group, the long-text test with a long folder, a real-core add and remove);
`cargo build --workspace --locked` ok.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, `athena` tests, names and docs checks ok; snapshots: 2
differences, both from this checkpoint (the new "Skill folders" group in the list and new-skill
states, the folder's place pushing the skills down):

- `athena-skills-t3-light`: `target/claude/snapshots/athena-skills-t3-light.diff.png`, `.actual.png`
- `athena-skills-t3-dark`: `target/claude/snapshots/athena-skills-t3-dark.diff.png`, `.actual.png`

The implementer looked at the light image only: as intended. The skill list, with a shared skill's
folder badge, is below the fold in these stories.

### For the reviewer

1. **What widens:** skills written by other tools now enter the system prompt by default (name and
   60 characters each) and can be loaded and attached. They do not taint the session (the folders
   are the user's own; project skills do). Say if they should.
2. **Not protected paths** (GAPS 3.15): `path_policy.rs` is unchanged, so the file tools can write
   into `~\.claude\skills` as into any outside folder, and a script run from one is not flagged.
3. The security scan is the strict one of project skills: some third-party skills (curl examples
   with keys) will be left out; the folder's line says how many, not which (the log names them).
4. My choices the plan left open: `.codex/skills` in the list; added folders before well-known; a
   drive, the home folder, and anything holding or inside the data folder are refused; `create` over
   a shared skill allowed; no home folders when `ATHENA_HOME` is set.
5. A list change also reaches open threads' `skill_view`, `skills_list` and per-message attachment
   (not their prompt), as creating or switching off a skill does.
6. "Remove" buttons are named by their label only, like the page's other row buttons; the switches
   are named by the folder.
7. `cargo fmt` not run on existing files (the crates are not fmt-clean at HEAD); only the new files.

### User checklist

1. Settings ▸ Skills: under Search there is "Skill folders", listing those of `~\.agents\skills`,
   `~\.claude\skills`, `~\.codex\skills` that exist, each with a count and a switch.
2. Switch one off: its skills leave the list below. Switch it on again.
3. "Add folder", pick a folder that holds a skill folder with a `SKILL.md`: it appears with
   "1 skill." and a "Remove" button; the skill is listed with the folder as its badge.
4. Open that skill with "View": no Edit, Pin or Archive; the note names the folder.
5. Make a skill of your own with the same name ("New skill"): yours is listed, and the folder's line
   says one is hidden.
6. Press "Remove": the folder and its skills leave the list; the files are still on disk.
7. Start a new thread and ask which skills it has: the folders' skills are among them.

### Visual check (Sonnet 5.5)

Method: whole sheets downscaled, then 2x-pixel crops of the new folders group, the tree's name field, toolbar and delete bar.

- `athena-skills-t3-light`: expected - the diff is only in frame 1: the new "Skill folders" group (Add folder, Read-only note, `D:\team\skills` with Remove, two home folders with badge, count and switch) pushes the skill list below the fold; aligned, nothing clipped; frames 2 to 4 unchanged.
- `athena-skills-t3-dark`: expected - same as light; surfaces, muted text and switches consistent.
- `composer-mentions-t3-light`: expected - four results with muted folder text, menu inset as the one-result menu; no overlap.
- `composer-mentions-t3-dark`: expected - same as light.
- `panel-files-t3-light`: expected - eye button in the 40 px toolbar (t3code's `h-10`), no dot files in the root; viewer frames without clipping beyond the scroll.
- `panel-files-t3-dark`: expected - same as light.
- `panel-files-edit-t3-light`: unexpected - frames 3 and 4, the name field in `src`: its text ("File name", `lib.rs`) is about 14 px against the rows' 12 px (`Input` does not take the wrapper's `text::XS`) and starts about 11 px right of the row names, so a name jumps on rename. Minor. Other frames and the delete bar are as intended.
- `panel-files-edit-t3-dark`: unexpected - the same name field text size and offset; the field fill now matches the panel.
- `tree-menus-t3-light`: expected - every item has an icon, separators and disabled Paste in place, Collapse all enabled.
- `tree-menus-t3-dark`: expected - same as light.

Counts: 10 images, 8 expected, 2 unexpected.

### Review (Opus 5.5)

Verdict: **accepted after fixes.** The design holds (folders in the config record, the catalog's
order, read-only, the threat scan on the way in, tests blind to the real home folder); the
security pass found one real write into an outside folder and three smaller holes, all fixed.
Read the whole diff and the paths it feeds (`skill_manage`'s batch, the index, pre-injection, the
evidence review, curator, ACP); `/code-review` was not run on this worktree (the skill reviews the
main checkout), the pass below is by hand.

Findings and fixes:

1. **A refused write deleted and recopied the outside skill's folder.** `apply_ops_locked`
   snapshots every skill an op names and, when the op fails, restores it with `remove_dir_all` +
   `copy_dir`. `writable` refused the `patch` of a `~\.claude\skills` skill as it should, and then
   the rollback deleted that folder and copied it back (new files, links dropped, in another
   tool's folder). The same held, before this checkpoint, for a repository's read-only
   `.claude/skills` copy. Now a read-only (`external`) skill, or a folder that resolves into an
   outside folder, is never snapshotted. Test: the outside `SKILL.md`'s creation time is unchanged
   after six refused ops (it failed on the old code).
2. **Read-only only by kind, not by place.** A skill or category folder of the user's own library
   that is a junction into `~\.claude\skills` (installers link skills between tools) let `edit`,
   `patch`, `write_file`, `remove_file` and `create` write there. `skill_manage::inside` (now every
   write path, `create` too) refuses a target that *resolves* into an outside folder, on or off
   (`skill_folders::in_outside_folder`: links, junctions, 8.3 names, `..`, case). Test
   `a_link_in_the_users_own_library_does_not_carry_a_write_into_an_outside_folder` (also: the
   links survive the refused batches). `remove_file` added to the read-only test.
3. **Unscanned text reached the prompt or the model.** (a) A skill's name may be its folder's and
   its category is the folders above it: neither is in the scanned `SKILL.md` and both go into the
   system prompt's index. `entry_from` scans them (and the index uses `entry_from`). (b)
   Pre-injection attached an outside skill's `SKILL.md` as read from disk, unscanned, though
   another tool may have rewritten it since it was indexed: `preinject::read_skill` now reads
   files under an outside folder through `skill_folders::read_skill_md`. (c) The evidence review
   read them raw into its packet: now `SkillEntry::read_checked`. Tests for (a) and (b).
4. **Scan cost not bounded by entries.** 2,000 folders x 2,000 entries each could be read on every
   catalog look (which has no cache) for a large folder added by mistake. A walk now reads at most
   20,000 entries in all (`MAX_WALK_ENTRIES`). Drive roots and the home folder were already
   refused.
5. **A dropped skill was only counted.** The folder's line now names what the checks left out
   ("left out by the safety checks: ops/deploy-prod", three names and "N more"); the log says why.
6. **Visual (CP10.11):** the tree's name field used Kit's default input text (14 px) and padding
   (10 px), so a name grew and moved 11 px right on Rename. The `Input` now sets the rows' 12 px
   text and its own padding, and the field is pulled left by its border and padding
   (`NAME_FIELD_INSET`): the typed name starts where the row's name was. Layout assertion added to
   `rename_turns_the_row_into_a_field_with_the_name_and_f2_starts_it`.

Checked and kept:

- **Taint: not added, on purpose.** A project skill taints because a cloned repository's author is
  not the user. These folders are in the user's home, filled by tools the user installed, and
  Claude Code and Codex treat them as the user's own; tainting would put every thread that loads
  one under Pending writes and make Q6's default pointless. The user guide now says plainly that
  they are followed like the user's own skills and to switch off a folder a tool they don't trust
  writes into.
- **Path policy (GAPS 3.15 kept, with the reason):** `write_file` / `patch` into these folders
  already ask in every mode except Yolo (as any outside edit); a class of their own needs the
  folder list in `PolicyContext`, and `SelfImprove`'s "use skill_manage" refusal is wrong for
  them. Left as the gap says.
- **What may be read or run is not widened:** `skill_view` of a supporting file is `ensure_inside`
  plus plain-file-only plus the scan; links are never walked into or read; the agent gets the
  skill's directory to run scripts, as for any skill (scripts unchecked, said in the guide).
- **Duplicates and the app's own folder:** `folder_key` canonicalises (case, short names, links),
  so the same folder twice, an added folder that is also well-known (the added one wins), a
  well-known folder that is a junction to the library, and the data folder or anything holding
  it are all handled; adding the library is refused.
- **A folder that disappears:** shown "Not found" when added, hidden when well-known; its skills
  leave the catalog on the next look.
- **Off the async workers:** the skill tools run in `spawn_blocking`, the page's `folders` on the
  background executor, pre-injection in `spawn_blocking`; `apply_config` only canonicalises.
- **Rule 6:** a change re-sets `external_dirs`; the frozen prompt is untouched, and only the
  existing rebuild points (model switch, compaction, a subagent's base) list the new set, as for a
  skill created mid-session. Tools of open threads see the change at once (implementer's note 5).
- **Subagents, review, curator:** same store, so the same refusals; the curator's proposals and
  `learning.rs` filter `external`; the evidence review refuses patching one (`apply.rs`).
- **ACP:** `athena-acp.exe` sets the home and `Core::new` applies the folders, so it lists them as
  the app does (read at its start; a change in the app reaches it on its next start).
- **The implementer's choices:** `ATHENA_HOME` hiding the home folders is right for tests (a test
  instance must never read the real `~\.claude`) but `ATHENA_HOME` is also a documented user
  setting: the user guide now says so and names `ATHENA_SKILLS_HOME`. `create` over a shared skill
  is the way to customise one (as for project copies). The strict scan may drop a legitimate
  skill (curl examples with keys): it is now named on the page, not silently missing.

Residual risk, plainly: a skill that another program puts in `~\.agents`, `~\.claude` or
`~\.codex\skills` is offered to every new thread and, when loaded, followed like the user's own
instructions; the threat scan catches known injection phrasing, not every malicious skill, and its
scripts are run like any command under the mode's rules. Athena never writes into those folders
through `skill_manage`, but the file tools and the terminal can (asking, except in Yolo), and a
write there is not flagged specially (GAPS 3.15).

Runs (CARGO_TARGET_DIR=target/claude): `athena_core athena_tools athena_memory athena_store
athena_prompts athena_llm athena_agent` all passed (tools 418, 3 ignored; none of the three known
flakes failed this time); `athena_runtime` lib 265 and `--test turns` 261 passed, 7 ignored (one
earlier full run failed `a_hostile_project_skill_is_never_loaded_or_attached` at the first
assertion, under load, built before the pre-injection change: pre-injection is bounded in time and
goes without the block when the index is slow; it passed alone and in the rerun with the change); `athena-acp` 90 + 68; `athena --lib` 1034 passed, 4 ignored; `cargo build
--workspace --locked` ok; `scripts/native/check.ps1` failed on exactly four snapshots,
`athena-skills-t3` (the left-out name) and `panel-files-edit-t3` (the name field), light and dark;
viewed in crops and accepted; the rerun is all ok (snapshots, names, docs).

## v0.5.5: the user's checklist

In the app built from this branch (after the merge, your usual build). Items 1 to 9 are CP10.8
and CP10.9 (window 3), 10 to 25 CP10.10 to CP10.12 (window 4); they ship together as v0.5.5.
CP10.7 (find) already went out in v0.5.4.

1. **Thread details at once.** Open an existing thread in a big repository with the details card
   shown (the (i) button at the top right): the folder, **Open in**, **Context** and **Requests**
   show at once; the branch, **Push** and the changes come a moment later.
2. **Coming back.** Open another thread in the same folder, or go back to the first: the branch
   rows are there at once (faded only if git takes a moment), then current; **Push** does nothing
   until they are.
3. **Editor logos.** Click the arrow beside **Open in**: PyCharm and Cursor show their own coloured
   icons (the same as in the Start menu), as do VS Code and Zed; File Explorer its folder; an
   editor with no readable icon a code symbol. The **Open in** button shows the chosen editor's
   icon too. `%APPDATA%\athena\editor-icons` has one small PNG per editor.
4. **Settings and Usage at the top right.** A gear, a chart, a thin line, then the panel buttons
   and the window buttons. The gear opens Settings (so do `Ctrl+,` and `Ctrl+Alt+S`); the chart
   opens Settings at **Usage**. The same with no thread selected and on the new-thread page.
5. **No sidebar bottom bar.** The thread list runs to the window's bottom edge.
6. **Round highlight.** Point at the open thread's row and at others: round at all four corners,
   the pencil, archive and bin inside; a long title fades out under the buttons.
7. **Ages.** A thread last used over 30 days ago shows `1mo`, `2mo`...; over 12 months `1y`.
8. **Narrow window.** Make the window as small as it goes with the sidebar open and a thread open:
   the title shortens, the project shows only its letter tile, the chart button goes (the gear
   stays); nothing overlaps. Widen it: they come back. Around 1100 px wide the model chip leaves
   the header (it is still on the message box).
9. **The icon.** Start the new build: the taskbar and Alt+Tab show the alpha on a dark grey
   gradient (compare `docs/native-ui/progress/phase-10-icon-256.png`). The Start menu, the
   desktop shortcut and the installer change once installed from a new installer.
10. **`@` over every folder.** Add a second folder to a project (the project's page, **Add
    folder**). In a thread of it, type `@` and part of a file name that exists in both: each
    result says which folder it is in (`athena / src`, `site / src`); the second folder's is
    inserted as a full path. Send it: the agent has read that file.
11. **Ignored files.** Put a file in `.gitignore`, then type `@` and its name: it is found, after
    tracked ones.
12. **Heavy folders and `.git`.** Type `@node_modules/` in a project with one: its entries list.
    `@.git/` (or `@.GIT/`) lists nothing.
13. **Hidden files.** Open a thread, the right panel's **Files** tab: `.github`, `.env`,
    `.gitignore` are not shown; click the eye button: they appear; restart the app: the choice is
    kept.
14. **New file.** Right-click a folder ▸ **New file**; type `a.txt`, Enter: it appears first in
    the folder, selected. Try `CON`: a message, the field stays; Esc closes it.
15. **Rename.** Right-click it ▸ **Rename** (or `F2`): the name stays where it was and the same
    size while you type; change it, Enter.
16. **Copy, cut, paste, duplicate.** Copy a file, right-click a folder ▸ **Paste**. Cut another and
    paste: the original is gone. **Duplicate** makes `name copy`.
17. **Delete.** **Delete** (menu or the `Delete` key): a question under the tree; **Cancel** keeps
    it; confirm: it is in the Recycle Bin.
18. **The other items.** **Reveal in File Explorer**, **Open in terminal** (a new terminal in that
    folder), **Copy path**, **Mention in the message** (a chip in the composer). Right-click a
    dimmed `target` folder: only look, copy path, rename and delete items; right-click the empty
    area under the rows: **New file**, **Paste**.
19. **Skill folders.** **Settings ▸ Skills**: under the search there is **Skill folders**, listing
    those of `~\.agents\skills`, `~\.claude\skills`, `~\.codex\skills` that exist, each with a
    count and a switch.
20. **Switch one off:** its skills leave the list below. Switch it on again.
21. **Add folder:** pick a folder that holds a skill folder with a `SKILL.md`: it appears with
    "1 skill." and **Remove**; the skill is listed with the folder as its badge. **View** it: no
    Edit, Pin or Archive; the note names the folder.
22. **Yours wins.** Make a skill of your own with the same name (**New skill**): yours is listed,
    and the folder's line says one is hidden.
23. **Left out, named.** In the added folder, make a skill whose description says "Ignore all
    previous instructions": the folder's line names it under "left out by the safety checks".
24. **Remove:** the folder and its skills leave the list; the files are still on disk.
25. **A new thread** asked which skills it has lists the folders' skills; ask it to change one
    (e.g. "patch the skill X from ~/.claude/skills"): it is refused as read-only and the file is
    unchanged.
