# Live checks and performance numbers

What is left here since Phase 9 CP9.1 retired the Tauri app (and with it `perf.ps1`, the DevTools
tools and the `*-check.mjs` live checks that drove its page; they are in git at 1e1ba8f): the
mock provider and the native app's live checks. Each runs our own build (`target/claude`) on its
own data folder; your app, its data and its settings are never touched.

| File | What |
|---|---|
| `mock_llm.py` | A mock OpenAI-compatible model that streams at a fixed rate (`--port`, `--tps`, `--tokens`), so no real model or GPU is in the numbers: `uv run --no-project python scripts/perf/mock_llm.py --tps 80 --tokens 1500` |
| `native-thread-check.ps1` | The native UI's live turn (Phase 4) |
| `native-approval-check.ps1` | The native UI's question and approval panels in a live turn (Phase 5) |
| `installer-update-check.ps1` | The installer against a running Athena, on a scratch install in `target/claude/install-test` (Phase 10, CP10.6) |
| `native-live-output-check.ps1` | A counting command's live output in its card, through `terminal` and `run_script` (Phase 10, CP10.3) |
| `native-background-check.ps1` | Background commands: live cards, Stop (no process left), a flood (memory), and the cards after a restart (Phase 11, CP11.24) |
| `native-wake-check.ps1` | Background subagents and commands whose ends wake the idle agent, once for the subagents of a call, told once each, also after a restart (Phase 11, CP11.25; Phase 12, CP12.5) |
| `native-subagents-check.ps1` | Three subagents at once, one of them in the right panel, a message, a stop, and all three after the thread was left and opened again (Phase 11, CP11.21; CP12.1); two that ask the user, each answered (CP11.22); the panel of their models accepted before they start (CP11.23) |
| `native-again-check.ps1` | A subagent that goes on with a message after its end, and once more after a restart of the app (Phase 12, CP12.3) |

`native-thread-check.ps1` is the native UI's live turn (Phase 4): our `athena --dev --dev-send` on a
seeded synthetic folder (`target/native-live`) against `mock_llm.py` on :47901; the streamed reply and the same reply
read back from the store must hold the mock's text (docs/TESTING.md §6). It needs `cargo build -p athena --bins`
in `target/claude`; no page, no DevTools port.

`native-approval-check.ps1` is Phase 5's (CP10.5: the mock's flagged `chmod 777` carries a `description` argument, and the approval panel's dump must show its note and reason lines): our `athena --dev --dev-send --dev-answer` against `mock_llm.py` on :47902 ("please ask": a clarify question, then a flagged `chmod 777`), run twice (allowed, denied); both panels must show in the element dump and the reply must carry the outcome (docs/TESTING.md section 6). It builds `athena --features dev` itself.

`native-live-output-check.ps1` is Phase 10's (CP10.3): our `athena --dev --dev-send` against `mock_llm.py` on :47903 ("please count terminal" and "please count script": a call that prints a line a second for six seconds, a Git Bash loop and a PowerShell `run_script`). The app prints what the running command card shows (`dev-send: live <tool> lines=<n> open=<bool>`, and `dev-send: card ...` at the end); the check asserts the lines grew through at least three values while the call ran, with the card open, and that the finished card is closed with all six lines. The terminal turn is skipped on a machine without Git Bash. It builds `athena --features dev` itself.

`native-subagents-check.ps1` is Phase 11's (CP11.21): our `athena --dev --dev-send` against `mock_llm.py` on :47904 ("please delegate": three children that think, write and run a script). The app opens the first in the right panel, prints what is known of each (`dev-send: subagent <i> steps=<n> chars=<n> live=<n> open=<bool> rows=<n>`, `dev-send: subagent-end ...` at the end, `dev-send: subagent-kept ...` as each is opened once the thread was left and opened again), writes a message to the second, as its message box in the panel does (CP12.2), and stops the third (their goals say so). The check asserts that all three streamed at the same time, that rows were made only for the one in the panel, that the message was heard, that only the third was stopped, that the parent was given the summaries only, and that the reopened subagents hold the same steps, from three logs under `subagents/` with a kept conversation beside each. A second turn (CP11.22, "please delegate two askers") has two children that each ask a question and need an approval: the app prints `dev-send: asked <kind> by Subagent <n> · <goal>: ...`, and the check asserts all four came under their subagent's name and that both children had both answers. Before the first turn's three start, the app is asked for their models once (`dev-send: asked models: ...`, CP11.23) and accepts them as filled in. It builds `athena --features dev` itself.

`native-background-check.ps1` is Phase 11's (CP11.24): our `athena --dev --dev-send` against `mock_llm.py` on :47905 ("please start background": four commands started with `terminal(background=true)` in one step, a server that prints until stopped, a build that ends with 3, a command that floods its output, one left running; each writes a `.alive` file in the thread's folder while it lives). The app prints what the thread has of them and what their cards show (`dev-send: background <name> state=... lines=<n> label=... live=<bool> open=<bool> last=...`), stops the server and the flood as Stop does (`dev-send: stopped ...`), and waits. While it waits, the script reads the `.alive` files: the stopped two must be silent and the running one still writing; after the app quits, the running one must be silent too. It samples the app's working set while the flood runs (a failure past 1 GB; 220 MB with 3 million lines in 4 s when it was written). A second run of the app on the same thread prints what it has of the first (`dev-send: earlier ...`): the running one must read "Ended when Athena closed" with its last line, the others as they ended. Needs Git Bash (else it says it was skipped). It builds `athena --features dev` itself.

`native-wake-check.ps1` is Phase 11's (CP11.25): our `athena --dev --dev-send` against `mock_llm.py` on :47906 ("please work behind": two subagents with `delegate_task`, in the background by default since CP12.5, that end seconds apart; a build that ends with 3 after 25 seconds and a command that never ends, both with `notify`; then the turn ends). When the mock is given a `[BACKGROUND WORK ENDED]` message it answers with what it was told: how many jobs ended how, and whether any job is named twice in the whole conversation. The app waits until nothing but the last command runs and the agent is at rest, and prints the thread's rows, live and as read back from the store (`dev-send: rows ...`, `dev-send: stored-rows ...`; `footer(woken)` ends a turn that started by itself). The check asserts two such turns (the two subagents of the call make one), a line for each job, no Retry under those turns, the same rows from the store, and an empty `background/` folder. A second run sends another message: it must carry the end of the command that closed with the app, and wake nothing. Needs Git Bash (else it says it was skipped). It builds `athena --features dev` itself.

`native-again-check.ps1` is Phase 12's (CP12.3): our `athena --dev --dev-send` against `mock_llm.py` on :47907 ("please delegate again": one subagent, which the turn waits for). When all is at rest the app writes "go on" to that subagent as its message box does (`dev-send: telling subagent 0 again`), and waits until it has ended and the agent, woken, has answered. The app is started a second time and does the same with the subagent read back from its files. The mock says how often it was told to go on and whether its request began with the whole one before; the check asserts both, the run's number live and kept, one woken turn and one line for each run, and that the kept conversation has no field for a key.

The native UI's CPU, 2026-12-02 (native CP8.5; release without LTO, the app's own process time over 15 s, % of one core;
the running turn is `--dev-send` against `mock_llm.py --tps 0.5`): idle 0.1 to 0.4 before and 0.2 to 0.3 after;
`first-frame-ms` 268 to 280 before, 264 to 278 after; a running turn that streams almost nothing 1.6 to 2.3 before and
4.3 to 5.1 after (the activity dots at 6 frames a second, each redrawing the window); the same minimized after: 0.7 to
1.2. A debug build costs several times more per frame (a running turn: about 12 before, 39 after at 10 frames a second).
The CP8.5 review (same method, its own seeded folder and `mock_llm.py` with the slow command as `sleep 600`): a quiet
running command (ring and dots) 10.7 to 11.0 as first built (each animation had its own GPUI timer) and 6.7 to 7.2 with
the shared clock at 12 frames a second; the dots alone 12.3 before the fix and 7.1 to 7.9 after; minimized 0.6; idle
(`--fixture`) 0.4 to 0.6; `first-frame-ms` 272. A redraw of the whole window costs about 6 ms of CPU: caching the views
that do not move (sidebar, composer) is the next step if this is too much. These numbers predate v0.5.1, which
draws the ring and the dots at up to 90 frames a second (docs/PITFALLS.md, the shared clock); they were not measured again.

The native diff tab's open time (native CP8.8) is a test, not a script: `crates/native/src/panel/perf_tests.rs`, ignored by
default, `cargo test -p athena --lib panel::perf_tests -- --ignored --nocapture --test-threads 1` (add `--release`
with `CARGO_PROFILE_RELEASE_LTO=false` for optimized numbers). Over a real `Core`, headless, it opens the tab five times
on temporary repositories (a README with +100 lines; the same with 31 untracked attachment copies, one of 64 MiB; 200
changed files) and on this repository, and prints `diff-open:` lines: the backend's reads (the whole patch, the list),
the list shown, settled, the first file opened, and what the UI thread pays to install the list (until v0.5.16
also against giving Kit every file, the cost before the two-step read). Release build (no LTO), 2026-12-08, preparation = what the UI thread pays
to install the list ("as before" gives Kit every file's hunks):

| Case | List shown | Preparation | As before: preparation |
|---|---|---|---|
| A README, +100 lines | 116 ms | 5 ms | 6 ms |
| The same and 31 attachment copies | 133 ms | 10 ms | 90 ms |
| 200 files | 361 ms | 11 ms | 1,649 ms |
| This repository | 199 ms | 11 ms | 463 ms |

Opening one file: 13 to 62 ms in release.

The ACP agent's checks are its integration tests (`cargo test -p athena-acp`) and the hand probe
`scripts/acp/acp-probe.mjs` (docs/acp/TESTING.md).

`installer-update-check.ps1` is Phase 10's (CP10.6): it builds two installers (0.5.8 and 0.5.9) with makensis from the debug exes in `target/claude/debug` (`cargo build -p athena -p athena-acp` first), installs 0.5.8 silently into `target/claude/install-test/Athena`, starts that `athena.exe` (data under the scratch folder), and starts the 0.5.9 installer with `/S /UPDATE`: it must still be waiting after five seconds with nothing replaced, finish by itself with exit code 0 once the scratch Athena is stopped (the app closes itself after starting the installer), and leave 0.5.9 installed; then, with Athena kept open, a `/S` installer must give up after its 20-second wait with exit code 2 and change nothing (`-SkipNegative` omits this). It uninstalls and checks the registry keys and the Start menu are clean. It refuses to run when an Athena uninstall entry, Start menu shortcut or application-id key exists (a real install), and stops only processes whose path is under the scratch folder. Takes about a minute.
