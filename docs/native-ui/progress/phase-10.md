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

Result: `check.ps1` failed at the snapshots step only (names check ok, docs check ok). 6 images differ (3 stories x t3-light, t3-dark), not accepted (no UPDATE_SNAPSHOTS); the visual check and the reviewer decide. Directory `C:\Users\alexandros\repos\athena-n10\target\claude\snapshots\`:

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
