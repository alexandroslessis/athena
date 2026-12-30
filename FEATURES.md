# Athena features: what is kept, what is later, what is dropped

Rewritten on 2026-12-09 (Phase 9, CP9.3). The original inventory was a row-per-feature list of the
agent Athena grew out of; the scope it settled still holds and is stated here in words. What is
actually built is the code; what is missing is [GAPS.md](GAPS.md).

Athena is a Windows desktop app for working with a coding agent on your own machine, with an
OpenAI-compatible endpoint (a local server such as Ollama, LM Studio or llama.cpp, or OpenRouter).

## Kept (built)

- **Agent core:** a tool-calling loop with an iteration budget, interrupts, a queue behind a running
  turn (two lines a message until clicked; per message a **Steer** switch, on to go in at the agent's next step, off to
  wait, and **Send now**, which stops the turn; **Stop** holds the queue; a setting turns Steer on by default, CP11.13),
  steering, retry (of any prompt, a failed first one included) and undo, a sent message edited in place and
  sent again (the thread is cut there, the files the agent wrote since go back from the checkpoints, all or
  none, what cannot be undone is named first, and a cut that did not lead to a new turn is undone, also at the
  next start; CP11.17), a failed request tried again in sight
  (rate limits, server errors, dropped connections and replies cut off midway: the error, a countdown, **Retry
  now** and **Stop**; 0 to 10 times, 4 by default, CP11.14), context compression
  (at a context window the server reports, or
  one the user sets per endpoint or per model; and on demand with `/compact [what to keep]` in the
  app's message box, v0.5.3), a stable system prompt for prompt caching,
  reasoning effort, a provider fallback chain, subagents, a request ledger and budget profiles.
- **Learning loop:** persistent memory (`MEMORY.md`, `USER.md`, tiers and notes in `memory.db`),
  skills (bundled, learned, project skills, and read-only skills from other folders: `~\.agents`,
  `~\.claude` and `~\.codex` skills on by default, plus folders you add in Settings ▸ Skills,
  CP10.12), a background review, the curator, staging of proposed
  changes for the user's approval (a change still applies after another one to the same file, under
  its new diff; one in conflict can be adapted by a model and is read again; the changes of one
  skill apply or go together, CP11.18), taint tracking for untrusted content. A skill another program
  adds, changes or deletes is picked up without a restart (before each turn and when the `/` menu
  opens), and the conversation says "Skill loaded: *name*" whenever a skill's text comes into it;
  the thread details list the loaded ones and how each came in (CP11.12; a pop-up list like the branch's
  since v0.5.16). Agents from other folders
  (CP11.26, off by default): Markdown agent definitions of Claude Code and OpenCode from their home
  folders, folders you add, and a project's folders (each off until switched on), listed in Settings
  ▸ Agents. A new thread can take one (its text in the instructions, its model if set up here, only
  its tools) and so can a `delegate_task` task; an agent only narrows what is allowed.
- **Tools:** terminal with approvals (and an optional sandbox), file read, write and patch, search, web search and
  extract, vision, checkpoints, `run_script`, and delegation. The terminal and `run_script` show their
  output while they run: the running card opens on its last twelve lines (colours kept) and follows the
  end until you scroll up; Python children run unbuffered (Phase 10, CP10.3). A command started in the
  background keeps its card live after the call (CP11.24): "Running in background" and its time on one
  line, which a click unfolds (never by itself, v0.5.16) to the newest output and **Stop** (which ends
  everything it started), then its exit code or "Stopped"; a line
  under the last message (CP12.4) names what runs ("Waiting on 1 subagent and 1 command", "Running"
  while the agent works) and opens in place with **Details**: a subagent's row opens it, a command
  shows its live output and a jump to its card, each has its **Stop**, and the line's **Stop** ends
  them all but not the turn; a request of a subagent has its own line above it
  ("2 subagents need approval"), the thread details card says how many run or wait and
  lists the subagents with their state and time in a pop-up list, and a sidebar row says how many run;
  after Athena closes (without asking, as before) the card shows the last output and "Ended when
  Athena closed" (the newest 8 KB kept, `processes\` in the data folder); a `process_manage` wait or
  check reads as a command's card and relays what comes meanwhile. A delegation is a line
  for each subagent in the thread (CP12.1): its title, "Waiting for you" or the start of its answer,
  why it failed, tools used and time. A click opens it in the right panel's **Subagents** tab (there in
  a thread that has had a subagent, with a dot while one runs or waits; also "Show subagents" in the
  command palette): all the thread's subagents, newest first, or one of them at the panel's full
  height, its task and its own timeline live, its words, thinking and tool
  cards with their output, following its end, its answer the last row, and **Stop** (the others and
  the turn go on). Under it is a message box of its own (CP12.2) with its model and effort: Enter
  sends, the subagent reads it at its next step ("Steer"), and one that comes during its last step
  makes it go on instead of being lost; a draft is kept for each subagent while the app runs. One
  that has ended goes on with a message too (CP12.3): in the background, with all it knew, on its own
  model and provider, in the same timeline, also after a restart, and the agent is told what came of
  it, once for each run. When it cannot, the reason is over the message box; one from before 0.5.14
  has a line there instead that says so. A thread remembers
  which it showed while the app runs. The agent gives each subagent a short title (threads started
  since 0.5.13). What each did is kept in the data folder (the newest 200 steps, long tool
  output cut) and deleted with its part of the thread, so a reopened thread shows the same; the
  agent itself is still given the answers only. A subagent's flagged commands, edits and questions
  reach you in the thread's own drawer under its name ("Subagent 2 · its task wants to run this"),
  one after another when several ask, and above the subagent's own message box in the panel (CP12.2):
  an answer in either place closes both, and a message there declines what waits and says what to do
  instead; its line says **Waiting for you**. It follows the thread's mode, also when that changes meanwhile, and what you allow it for
  the session or always is allowed in the thread (CP11.22). Each subagent has its own model and
  effort (CP11.23): a panel above the composer shows them before any starts, filled in with the
  agent's choice or the default, to change (one by one, or "Use for all"), accept (Enter) or refuse
  (Esc). Settings ▸ General has the switch (on by default; never in YOLO or in the editor agent)
  and the default, "Subagent model". A subagent uses the key, limits, context window and usage
  count of its own provider, and several can run on different ones at once. Subagents run in the
  background unless the agent's next step needs their result (`background: false`; the default since CP12.5, a thread
  from before keeps waiting for them): the call returns at once and they run on after the turn, with the same lines,
  questions and approvals, listed with the running commands in that line; the turn's Stop does
  not end them. What a background subagent, or a command started with `notify`, came to is given
  back to the agent by itself and once: at its next step while it works, else with your next
  message, and an idle agent is woken for it (Settings ▸ General ▸ "Wake the agent when background work
  finishes", on; once for a call, when the last of its subagents has ended; several that end together make one turn;
  never for what you stopped, after a Stop,
  or more than five times in a row without a message from you). Until then the thread's sidebar row says "Waiting", and
  the "turn finished" notification comes after the turn that reports the results, or, where none follows, when the last
  subagent ends; where nothing wakes the agent a line says that the results wait for your next message (CP12.5). It waits in a side file, so closing
  the thread or Athena loses none. The thread shows a line for each ("Background task finished:
  *name*") that leads to its card. An approval request
  reads as two short lines (the agent's own note on what the command does, from the new optional
  `description` argument of `terminal` and `run_script`, and "Flagged: ..." with the reason) and a
  "Details" toggle for the rest, whatever the mode (CP10.5).
- **Interface (native, GPUI):** threads and projects in a sidebar (a thread stays in the project it was started in, even when two projects share a folder; removing a project, with Undo for 8 seconds, archives its threads so nothing rebuilds it, and a restored one is under No project; the automatic group of a repository's folder has the same menu, and renaming it or changing its icon makes it a project of yours, CP11.8; thread ages read `now`, `5m`, `3h`, `2d`, `2mo`, `1y`; the sidebar has no bottom bar: Settings and Usage are two buttons at the top right of the title bar, before a thin divider and the panel toggles, with or without a thread; the open thread's title there is one button with its actions menu, a chevron on hover and double click to rename, and the project's name starts a new thread in it, CP11.9; the highlighted row is round at all four corners; the app icon is the alpha on a dark gradient, CP10.9, with a darker top since v0.5.16, steeper on the small frames so the taskbar shows it, CP11.2), the thread view with tool cards
  (CP12.8: under a turn's last reply Copy, Retry, Branch and the time come on hover and on keyboard
  focus without moving anything, the turn's tokens in the time's tooltip, and a failed or stopped turn
  keeps its Retry in sight, also after a restart (`stopped-turns.json`); a command is shown once, in its row while closed and in its card while
  open, its folder labelled and only when it is not the thread's, a read file's line numbers in a
  column, no empty lines at the end, and paths not broken at a slash; a sent message's editor stands
  where its bubble was, as wide, with **Cancel** and **Send**; a thread that opens keeps the old one
  on screen until it can be drawn; the thread details card opens over the conversation where there is
  no room beside it, and so does the right panel when it is asked for; notices stand top right, beside the thread's card and
  the panel and under the tabs and the find bar)
  (its message navigator has a mark for every message of the thread from the start and loads the
  older part a jump needs; a context compaction leaves a lasting "Context compacted: 231k to 40k
  tokens" line where it happened, CP10.4; `Ctrl+F` finds in the whole thread, typed messages
  and replies, with "3 of 17", a case toggle, `Enter`/`F3` and the matches highlighted in the
  text, the conversation moving down to make room for the bar, CP10.7, CP12.6; every row starts on one left edge; every body (cards and their arguments, output
  and diffs, reasoning, what subagents did, notes, errors) can be selected and has a right-click
  menu with Copy and Copy all; in YOLO the note after untrusted content is one short line with
  "Details" for every source, counted when it repeats in a turn, CP11.10),
  (CP12.12: the agent's to-do list is a checklist in its card and a "3 of 7" row of the details card
  with the steps in a pop-up list, the step at work named while a turn runs; `http` and `https`
  addresses in command output are links that open in the browser on a click, and a background
  command that prints a local address has **Open** in its line; code blocks and output over 20 lines
  fold behind "Show all N lines" and `Ctrl+F` opens one that holds a match, with a remembered line
  wrap switch beside Copy; a failed turn says in plain words what happened, what Athena did and what
  to do, with **Open Providers** and **Retry**, the raw text under **Details**),
  (CP12.13: `F8`, the palette and a button at the sidebar's top go to the next thread that needs
  you, those that wait for an answer first, then failed, then finished ones; the command palette
  also searches what was said, under "In threads" with the line found, and opens the thread at that
  message; from 70% of the context window a ring by the message box, its numbers in the tooltip,
  opens "Compact now"; archiving a thread or a skill, removing a project and taking a message out
  of the queue happen at once, with "Undo" on the toast for 8 seconds; the Usage page draws the
  last 30 days as bars, of cost or tokens, over the table; the Files tree marks uncommitted files
  with the diff's letters and colours and their folders with a dot; with no thread open, the five
  newest threads and "New thread"),
  a composer with modes (Manual, Plan, Accept edits, Auto, YOLO; a thread starts in Auto, or in the
  mode Settings ▸ General sets as the default for new threads, CP11.1), a model picker that stays
  open after a model so the effort can be chosen (CP11.1; it opens on the current model, CP11.9; favourites and the last picks stand on top, kept in `native-ui.json`, then the others under their provider's name, in the endpoints' order, each under the readable name its endpoint gives, and the same list serves a subagent's model and Settings; `/` lists commands, then skills, the ones used last first; `@` shows each kind with its own icon and a plain note; the permissions menu names every mode with what it asks; an approval of a long change says how much it shows and opens the rest, CP12.9), a red Stop button while a turn runs (CP11.9), `/` anywhere in a message (skills only after the first word) with skills as chips: several per message, kept in drafts, the queue and the sent message, a click opens the skill's text in the right panel (CP11.11), attachments and a queue (a long queued prompt folds at ten lines with "Show more" /
  "Show less", as a sent one does, v0.5.3), a right panel with diff (three scopes: This turn, Working tree, Branch, CP11.1; the changed files as a
  list or a folder tree, a click opening that file's diff in the list's place, inline or side by side, and in a project with more than one folder a folder menu on the tab as the Files tab has, with a choice of its own per thread that starts on the agent's folder, v0.5.16; `@` finds files of every folder of the thread's project, ignored ones after the others, `node_modules`/`target`/`.venv` only when the typed path goes into them, CP10.10), files (a tree that leaves out dot-files and what git ignores unless "Show hidden and ignored files" is on, ignored ones dimmed, a tracked file that a pattern matches and the folders that lead to it not counted as ignored (the tree and Go to file), kept in `native-ui.json`, and a right-click menu: new file and folder typed in the tree, rename, cut, copy, paste, duplicate, delete to the Recycle Bin after a question, reveal in Explorer, open in default app (Zed's command, `Ctrl+Shift+Enter`), open in editor, copy path, mention in the message, collapse all; the writes are `athena_core::file_ops`, inside the folder, never through a link, CP10.11; in a project with more than one folder the Files tab is a split button whose menu picks the folder shown, per thread, everything in the tab following it while the agent's folder stays; a thread working in none of the project's folders (a worktree) has its own there too and starts on it, CP11.15), a command palette (an icon for each action, "New thread in ..." first, recent threads before you type, other words such as "dark" for actions, a line of keys, CP12.10), a new-thread screen with the folder and the branch under the message box and a details card behind its button (CP12.10), themes (Delta is the dark default since v0.5.2; the "Thinking" shine
  is drawn with its own contrast so it shows in every theme; text is at least 4.5:1 and controls 3:1 in every
  theme Athena ships, a faint colour of a Zed theme corrected as it loads, and hover, the open row and the chosen part
  grow in strength, CP12.7), one typeface at every weight (Inter; titles, buttons, chips, menu rows and row labels
  are medium, messages and answers regular, CP12.7), text
  sizes in pixels for the interface, the conversation and code (`Ctrl+=`, `Ctrl+-` and `Ctrl+0`
  change them all, as in Zed), and settings pages (each choice button as wide as its choice, CP11.9) for providers, models, budget, tools, sandbox,
  keybindings, memory, skills, agents, staging (one short line per item, the whole sources in its tooltip, CP11.1; grouped by skill, CP11.18), review results and usage (an
  endpoint is shown by its current name, a removed one by its last, two of one name by their hosts
  too, CP11.7). The settings list stands in four groups (App, Models, Agent, Data), the page's title
  stays while it scrolls, a waiting change is named in the user's words, a question before anything
  is one shared dialog whose button is red only when it cannot be undone (CP12.11). The mouse wheel scrolls only the
  list or page under the pointer, never what lies behind a menu or a dialog (v0.5.2). **Open in** (the
  thread details card, `Ctrl+O`, "Open in editor" in the diff and file views) lists the editors found
  on the machine (Zed, the VS Code family, Cursor, Windsurf, Sublime Text, Notepad++, JetBrains IDEs,
  Visual Studio; v0.5.2), and every menu shares one shape (`design::menu`: 28 px rows, corners
  concentric with the menu's). The thread details card counts the thread: **Context** (the last
  request's prompt against the model's window, "over the window" when it is larger, never cut; a
  daily request limit no longer empties what Athena knows of the windows) and **Requests** (the
  thread's model requests); a turn's footer reads "6.3M sent in total over 37 requests, 76k out"
  with its tokens per second (Phase 10, CP10.1). The card opens in two steps (Phase 10, CP10.8):
  the folder, the **Open in** row and the context from the thread's record at once, the git rows
  when git answers (the folder's last state, faded, until then); every editor found shows its
  logo, t3code's, in the button and the menu alike (a code symbol for one t3code has none for). **Branch selector** (CP11.3): the card's branch row is a split row that opens
  a list as Zed's branch picker: a filter, local then remote branches with their last commit, checkout
  (git decides about uncommitted changes and its message shows under the row), create from `HEAD` or
  the default branch, delete (forced only after a confirm); closed while a turn runs in the thread,
  and a switch or a new branch is refused while another thread of the same repository folder runs
  (CP11.8).
  **Python environment selector** (CP11.4, Zed's toolchain selector): in a Python project the card
  has a Python row under the branch with the thread's environment (Zed's names, Zed's order: the
  root's `.venv` file, nearness, uv workspace, uv, venv, virtualenv, conda, `CONDA_PREFIX`), found by
  Microsoft's python-environment-tools locators copied in (uv, venv, virtualenv, conda; files only,
  nothing runs); only an environment the user picked, or added for the project or subproject, is
  active (a found one is shown as "Suggested", not active, and nothing of it runs); the pick is kept
  per project folder and subproject in `python-envs.json`; environments can be added by path with
  Zed's three scopes and removed. The agent's shell (Git Bash or PowerShell, `low` too) activates
  the active one before its next command and says so in that command's result; its background
  processes activate it at their start, `run_script` scripts start with its variables and `PATH`
  and Python ones run on its interpreter (with nothing picked: uv's system Python, never a `.venv`),
  subagents inherit it, and one that works in another folder gets only an environment picked for
  that folder (CP11.23).
  **Session tabs** (CP11.5, Zed's pane tab bar; off by default, Settings ▸ General ▸ "Show threads
  as tabs", kept in `native-ui.json`): open threads as tabs above the thread, with the sidebar's
  status mark; a sidebar click opens the preview tab (italics), replaced by the next until a message
  is sent or the tab or row is double-clicked; back and forward, `+`, sideways scrolling, drag to
  reorder, a right-click menu (Close, Close Others, Close to the Right, Close All, Pin), middle
  click closes; `Ctrl+Tab`/`Ctrl+Shift+Tab` (most recent first), `Ctrl+W`, `Ctrl+Shift+T`,
  `Alt+2`..`Alt+9`; the tabs and their order come back on start.
  **Check for updates** (Settings > About; nothing
  runs by itself): asks GitHub's latest release of the repository, shows its notes, downloads the
  installer into the data folder's `updates/` with a progress bar, checks it against the release's
  SHA-256 file (a mismatch or a failed download leaves nothing behind), and on a second question
  starts it and closes the app; the installer waits for the running Athena to exit (Phase 10,
  CP10.6). Windows notifications when a thread waits for the user and (v0.5.2)
  when a turn finishes or fails while the window is not in front; a click opens the thread. A red
  count on the taskbar icon: the threads that finished, failed or wait and were not looked at, the
  sidebar's own marks, until each is opened or answered (a setting, on; CP11.16).
- **Import threads** (Settings ▸ General; CP11.19, CP11.20): another app's threads copied into No project, from a
  database picked or found in the usual places, ticked in a list (title, date, messages, folder), with
  progress and Cancel, and what the database's version lacks said; titles, dates, model names, text, thinking, tool calls and results, and a valid
  history to carry on with; the source is read from a copy and never written; what was imported is kept
  in `imports.json`. Three sources: another coding agent and its Rust port (the names are in the app),
  and OpenCode (its database, version 1 or 2, its older folder of JSON files, or a file it exports;
  unknown parts are skipped and counted).
- **Editor agent:** `athena-acp.exe` serves the Agent Client Protocol to Zed and t3code
  ([docs/acp/README.md](docs/acp/README.md)).

## Later (wanted, not built)

Skill hub, MCP configuration in the app, restoring a checkpoint, goals and loops, scheduled jobs,
voice dictation, multiple windows, a language-server bridge, git worktrees per thread, a log file for
the app. Each is a row in [GAPS.md](GAPS.md).

## Dropped (not coming)

Messaging gateways, a hosted or server mode, an OpenAI-compatible API server, a web dashboard or
remote backend, a plugin system for third-party code, accounts, profiles, telemetry, language packs,
multi-model "mixture" runs, wake words and live voice, kanban boards, and training-data tooling.
