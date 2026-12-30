# Changelog

## 0.5.17 (2026-12-30)

- **A new thread says where it will work.** Under its message box, the project is at the left and the branch of its
  folder at the right: pick another project (what you typed and attached goes along) or check out a branch before you
  send. The details button in the title bar opens **Open in**, the branch and the uncommitted changes.
- **The command palette** has an icon for every action and finds them by other words (`dark` finds **Cycle theme**).
  **New thread in** the project is first, your five newest threads follow, and the keys are named at the bottom.
  Menus have more room between icon and word.
- **Settings** keeps the page's title and **✕** in place while the page scrolls, and its list has four groups: **App**,
  **Models**, **Agent** and **Data**. An explanation is a line under its heading, the tools are described in words, and
  your skills stand before the skill folders.
- **One kind of question** before something is deleted, discarded or removed: the title asks, the text says what is
  lost, **Cancel** and the verb stand at the right. The buttons in the lists are quiet; the verb is red only in the
  question, and only for what cannot be undone.
- **Waiting changes are named in words** ("Change to the skill release-checklist", "Two changes to memory"), and their
  diffs have no `---` and `@@` lines. A memory that is blocked from prompts, or refused when you save it, says why and
  what to change.
- **Usage:** the six figures fill their rows at any window width, an error has **Try again**, and a small share has a
  small bar.
- **Files:** no numbered empty line at the end of a file, and a skill's header is a small table.
- **Smaller things:** counts read "1 thread" and "3 threads", "Colour" is spelled one way, a mistake in the project
  dialog stands under its field, and buttons keep their room at large text sizes.
- **The agent's to-do list is a checklist** in the conversation, and a row of the thread details ("3 of 7") whose arrow
  lists the steps. While the agent works, the step it is at is named.
- **Addresses in a command's output can be clicked** (`http` and `https`). A background command that started a local
  server has **Open** in the line under the last message. Nothing opens by itself.
- **Long code and output are folded** ("Show all 214 lines"), and **Wrap long lines** beside **Copy** is remembered.
  Finding in the thread opens the block a word is in.
- **A failed turn says in plain words** what happened, what Athena tried and what you can do, with **Open Providers**
  or **Retry** where they help. The provider's own text is under **Details**.
- **`F8` goes to the next thread that needs you:** one that waits for an answer, then a failed one, then a finished one.
  The sidebar's top shows how many there are.
- **The command palette finds what was said:** type two letters or more, and **In threads** lists the lines found. A pick
  opens the thread at that place.
- **A ring beside the model's name** shows how full the context is, from 70% on; a click offers **Compact now**.
- **Undo instead of a question** when you archive a thread or a skill, remove a project or take a message out of the
  queue: the notice has **Undo** for 8 seconds. Deleting still asks.
- **Usage by day is a chart** of the last 30 days, in cost or tokens, over the table.
- **The file tree marks new and changed files** with the diff's letter and colour, and their folders with a dot.
- **The start page** has **New thread** and your five newest threads.
- **In a small window the model list is whole.** It no longer goes under the sidebar and loses the models' names.
- **A title too long for the command palette or the file finder ends in "…"** instead of stopping in the middle of
  a letter.
- **Small windows:** the right panel opens over the conversation when you ask for it and there is no room beside it, the title bar leaves
  the project out so the thread's name can be read, and tables keep short words whole at large text sizes.
- **Notices stand at the top right**, no longer over **Send**, and beside the thread details card and the right
  panel, not over them.
- **A thread or a page of Settings that cannot be read has Try again.** When Athena cannot open its data it says what
  to do and opens the folder.
- **At large text sizes** the line about background work keeps its "…", the retry line and the first run's buttons
  wrap, and a subagent's question keeps **Send** in sight. A step that failed says "failed", not only in red.
- **The `/` menu** has its own icon for each command.

## 0.5.16 (2026-12-26)

- **Background commands stay folded.** A command the agent starts in the background is one line in the conversation,
  with **Running in background** and its time. It opens when you click it, not by itself; **Stop** is also in the
  line under the last message. A command the agent waits for still opens on its output while it runs.
- **Skills and Subagents in the thread details** are rows with an arrow that open a list, like the branch and the
  Python environment. A click in the list does what it did before: it opens the skill or the subagent in the right panel.
  The arrow keys and `Enter` work too. The **Subagents** row says when one waits for you.
- **The Diff tab shows one file at a time.** The list of changed files has the whole panel; a click on a file opens its
  diff in the list's place, with an arrow back, as in the Files tab. A diff is **Inline** at first; **Side by side**
  is the button next to it. The part under the list and its border are gone.
- **The Diff tab has the Files tab's folder menu.** In a project with more than one folder, the arrow beside **Diff**
  picks the folder whose changes are listed. Each thread keeps its choice, apart from the Files tab's.
- **"Athena" is gone from the top left** of the window.
- **The app icon's gradient is quieter:** its top is darker.

## 0.5.15 (2026-12-26)

- **Favourite and recent models.** The star on a model's row keeps it at the top of the model list, and the last
  five you picked follow; the others stand under their provider's name. A model shows the readable name its
  endpoint gives; the full name is in the tooltip and is found by the search. A subagent's model and
  **Settings** use the same list.
- **The message box.** `/` lists commands, then skills, the ones used last first. `@` says what each kind is. The
  permissions menu names every mode with what it asks. Attachments, text and the paperclip start on one line; a
  queued message has its buttons under it. In a narrow window a model's name keeps its end.
- **A long change that waits for your approval** says how much of it is shown, and **Open whole change** opens the rest in
  place.
- **Under an answer:** Copy, Retry, Branch and the time come when you point at it or reach it with `Tab`, and nothing moves.
  A turn that failed or that you stopped keeps **Retry** in sight, from this version on also after a restart.
- **The thread details open at any window width:** where there is no room beside the conversation, over it.
- **Tool cards** show a command once, name the folder only when it is not the thread's, put a read file's line numbers in a
  column, and do not break a path that fits on the next line. An edited message stays where it was.
- **Errors in words:** a branch switch that git refuses and a Python environment that will not start say what to do,
  with the raw text under **Details**.
- **Sidebar and title bar:** titles, buttons and menu rows are a little heavier than the answers; pointed at, open and
  chosen rows are told apart; times and marks end on one line; project signs have two letters. The title
  bar no longer repeats the model.
- **Easier to read:** every text and control colour was measured. Faint greys, yellows and greens are stronger, also in the Zed themes.
- **Fixed:** a second click on Send stopped the turn just started, and a click on it took the keyboard out of the message box; a
  message sent while another thread was opening could go to the thread before it; `Esc` with the details over the
  conversation answered a waiting request.

## 0.5.14 (2026-12-25)

- **Fixed: a thread could lose messages.** When a subagent (or a `/bg` task) worked so long that its own
  conversation was compacted, Athena saved that conversation and its prompt over those of its thread. After the next
  start the thread's earlier messages were gone, and the subagent's stood in their place. This was so in
  every version from 0.3.0 to 0.5.13. It no longer happens, but messages already lost cannot be brought
  back by Athena: it keeps no copy of them. Only a branch made, or an export saved, before that has them.
- **Subagents work in the background.** In new threads the agent says what it started and ends its turn, or
  goes on with something else, and the message box is free. When the last subagent it started together has
  ended, one turn starts by itself and reports what all of them found. Where its next step needs the
  answer, it still waits inside its turn; ask for that with "wait for them". Threads from before this version
  go on waiting, and so does the agent in an editor.
- **You see that a thread is not finished.** Its row in the sidebar says **Waiting** while its subagents run
  after the turn, with a robot and how many. The "turn finished" notification comes once, after the turn that reports
  the results, or when the last subagent ends if no such turn starts. When the agent is not to be woken, a
  line under the conversation says how many results wait for your next message.
- **Go on with a subagent that has ended.** Write to it in the right panel: it goes on where it was, with all it
  knew, also after it failed, after you stopped it, and after a restart of Athena. The agent is told what
  you wrote and what came of it. When it cannot go on, the reason is above its message box.
- **What runs, at the end of the conversation.** The line above the message box is now under the last message:
  "Waiting on 1 subagent and 1 command" and their names. **Details** lists them in place, a command with its
  live output, each with its time and **Stop**. A subagent that needs you has a line of its own that
  leads to it. The thread details list the subagents too.
- Retry, an edited message and a branch switch that are refused because subagents still run say which ones.
- **Fixed:** the lines of subagents that failed or were stopped had an empty place where their mark belongs (since 0.5.13).

## 0.5.13 (2026-12-25)

- **Subagents in the right panel.** Each subagent is one line in the conversation: its title, the start of
  its answer or why it failed, its tools and time. A click opens it in the new **Subagents** tab, which
  shows its task and what it writes, thinks and runs, live and at the panel's full height; the arrow
  there leads to the list of all the thread's subagents. The tab is there once a thread has had one, with
  a dot while one runs (blue) or waits for you (amber), and never opens by itself. **Show subagents** in
  the command palette opens it too. In new threads the agent gives each subagent a short title.
- **Write to a subagent.** Under a running one is a message box of its own. It reads your message at its
  next step, and one that comes just as it finishes makes it go on instead of being lost. What you have
  written and not sent is kept for each subagent until you close Athena. **Stop** is at the top and in the
  empty message box.
- **Answer it where you are.** What a subagent asks is above the thread's message box and above its own;
  an answer in either place closes both. A message to it instead declines what it asks and tells it what
  to do.
- **The number of changed lines is the same everywhere**: title bar, details card and right panel all count
  the files in new folders.
- **A failed subagent says why**, on its line and in the panel.
- **The command palette** follows the arrow keys, has rows of full height, and finds words by their start,
  a part of them or letters close together, no longer by letters scattered over a line. The results of
  Settings' search and the choices of a question follow the keys too.
- **Easier to see:** switches that are off; **Off** as the choice in **Settings ▸ Sandbox** until you pick
  another; a file finder highlight, and click area, as wide as the list; the first message with the find bar open
  (`Ctrl+F` moves the conversation down).
- **Fixed:** a tooltip stayed over the menu its button opened; threads started from t3code were titled
  `<t3_code_instructions>`; the text of a title being renamed sat lower than the text beside it; a black
  strip stood behind the scrollbar of a long message in the dark theme.

## 0.5.12 (2026-12-24)

- **Background commands stay in sight.** The card of a command the agent starts in the background goes on
  after the call: the output as it comes, the time, **Stop**, and how it ended. A line above the message
  box says how many run; open it for the list, each with **Stop** and an arrow to its card. After a
  restart a card shows the last output and **Ended when Athena closed**.
- **Subagents in the background.** The agent can start subagents and go on, or end its turn, while they
  work. Their cards, questions and **Stop** stay as they are, and they are in the same list. Closing the
  thread or Athena ends them.
- **The agent hears of what ended.** The result of a background subagent, or of a command it asked to be
  told about, reaches the agent at its next step or with your next message, and the conversation says
  **Background task finished**; a click goes to the card. When the agent is idle it starts a turn by
  itself, at most five in a row without a message from you, and never for something you stopped.
  **Settings ▸ General ▸ Wake the agent when background work finishes** (on).
- **Agents from other folders.** **Settings ▸ Agents ▸ Use agents from other folders** (off) reads agent
  files written for Claude Code or OpenCode, from your home folder, folders you add, and a project's
  own, each of a project's off until you switch it on. Pick one for a new thread in the message box, or
  ask for a subagent that works as one. It brings its instructions, its model when that is set up here,
  and its tools: an agent can take tools away, never add any, and your mode and folder rules stay. An
  OpenCode agent limited only by its `permission` rules is not limited here; the page says so.

## 0.5.11 (2026-12-24)

- **Subagents live in the conversation.** Each subagent the agent starts has a card of its own: its task,
  model, state, tools and time. While it runs the card is open and shows what it writes, thinks and
  runs, as it happens; **Message** tells it something on the way, **Stop** ends only that one. When it
  is done the card closes, with its answer last, and it is still there after a restart.
- **Subagents can ask you.** A subagent's question, or a command or file change of its that needs your
  yes, comes up above the message box under its name, one after another when several ask. Its card
  says **Waiting for you**; a click there goes to the request. Before, a subagent could not ask, and
  whatever needed your yes was refused. Subagents follow the thread's mode, also when you change it
  meanwhile, and what you allow one for the session or always is allowed in the thread. In an
  editor (`athena-acp`) they ask there.
- **A model and effort for each subagent.** Before subagents start, a panel shows what each will run
  on: change it, press **Use for all**, **Start** (`Enter`) or **Don't start** (`Esc`). They can run on
  different endpoints at once, each with its own key, limits and usage count, and you can simply
  write "use the cheap model for the search". **Settings ▸ General ▸ Choose models before subagents
  start** (on; never in YOLO) and **Subagent model** (the same as the thread).
- An approval's five minutes now run only while it is the one on screen, and a double click no longer
  answers the request that comes up next.
- A subagent that works in another folder gets only a Python environment picked for that folder.

## 0.5.10 (2026-12-23)

- **Edit a message you sent.** The pencil under a message of yours, between **Retry** and **Copy**,
  turns it into an editor with everything the message box has (`/`, `@`, attachments). Sending it cuts
  the conversation there and starts again from the new text, with the model and mode picked now. The
  files the agent wrote since go back as they were, all or none; when something cannot be undone (a
  command that ran, a file changed since), Athena names it and asks first. `Esc` leaves the message as
  it was.
- **Staged changes survive each other.** Applying one waiting change no longer spoils the others: each
  is fitted again to the current text and shown with its new diff. One that no longer fits says
  **Conflict**, and **Adapt** has the model fit it to the current text, as a new change to review.
  Several changes of one skill are together, with **Review all**, **Apply all** (once every diff is
  open) and **Discard all**.
- **Import threads from other apps.** **Settings ▸ General ▸ Import threads** copies your threads from
  OpenCode (versions 1 and 2, its older folder of files, or a file its export writes) and from two
  other agents, named there. Pick what to bring in from a list; the threads arrive in **No project** with their
  titles, dates, thinking and tool calls, and you can go on with them. The other app's files are only
  read. Risky commands ask in an imported thread, as after reading any text from outside.

## 0.5.9 (2026-12-23)

- **Skills anywhere in a message.** `/` opens the menu at any word, not only at the start (further in
  it lists skills only), and several skills can go into one message. A picked skill is a chip, in the
  message box, the queue, drafts and the sent message; a click on it shows the skill's text in the
  right panel. A pasted `/name` stays text.
- **Skills are picked up at once.** A skill you or another program adds, changes or deletes counts from
  the next message and when the `/` menu opens, without a restart. The conversation says **Skill
  loaded: name** when a skill's text goes in, and the thread details have a **Skills** row with the
  loaded ones and how each came in.
- **Steer or wait, per queued message.** A queued message shows two lines (a click shows all of it)
  and has a **Steer** switch: on, it joins the running turn at the agent's next step. **Send now** now
  stops the turn and sends the message next. **Stop** now holds the queue: nothing queued runs until
  you send a message or press **Send now**. **Settings ▸ General ▸ Steer queued messages by default**
  (off).
- **Failed requests are tried again in sight.** A rate limit, a server error or a dropped connection
  shows a row with the error, a countdown and the attempt, with **Retry now** and **Stop**. A reply
  that broke off goes on where it stopped, and a command that ran is not run again. **Settings ▸
  General ▸ Retry failed requests**: 0 to 10, 4 by default (it was "Network retries" under Budget and
  limits). With a fallback set, a failing endpoint gets one quick try more before the fallback answers.
- **The Files tab shows any of the project's folders.** With more than one folder the tab has an arrow
  with a list; the tree, the file finder and new files follow it, per thread. The agent's folder
  does not change.
- **A red count on the taskbar icon**: how many threads finished, failed or wait for you, until you
  open or answer each. **Settings ▸ General ▸ Show a count on the taskbar icon** (on).
- **The sidebar's marks mean "not looked at".** Opening a thread now clears **Failed** too (before, it
  stayed until the next turn), and a turn that ends in the open thread while the window is behind
  another one marks it, until you come back.

## 0.5.8 (2026-12-22)

- **The terminal pane is gone.** The right panel has **Diff** and **Files** only, always there, so
  its **+** button went too; the drawer at the bottom, its title bar button, `Ctrl+J`,
  ``Ctrl+` ``, `Alt+F12`, `/terminal` and **Open in terminal** are gone with it. The agent's own
  terminal is unchanged, and so are your other settings.
- **Retry works on every message.** A first turn that failed can be retried whatever the message
  held (`@` files and folders, attachments, `/plan`, a skill), also after reopening the thread, a
  restart or a change of model. "This thread changed" shows only when it did.
- **Endpoints by their names.** The Usage page, Settings ▸ Models, the model picker and the header's
  tooltip show an endpoint's name, not its id, also after a rename or once it is removed (names are
  kept in `endpoint-names.json`); two with the same name show their hosts too.
- **Removing a project works, and stays.** **Remove project…** archives its threads after saying how
  many, touches nothing on disk, and the project no longer comes back by itself. A thread you
  restore from the archive is under **No project**. While a thread of it runs, removing is refused. The
  groups Athena makes for a repository's folder have the same menu as your own projects; renaming
  one makes it yours.
- **No branch switch under a running thread.** Switching or creating a branch is refused while
  another thread runs in the same folder, and says which.
- **The conversation lines up.** Every row starts on the same left edge, and what is under a row is
  indented by one step.
- **Copy anything.** Tool cards with their arguments, output and diffs, reasoning, subagent lines,
  notes, errors and the parts of an approval can be selected, and a right click offers **Copy** (the
  selection, or the whole block) and **Copy all**.
- **A shorter note in YOLO.** What ran after the agent read untrusted content is one short line, with
  the list behind **Details**, counted ("×3") when it repeats in a turn.
- **Small fixes.** The Stop button is red. The model picker keeps the endpoints' order and opens on
  the current model, and `Up`, `Down` and `Enter` work from there. Settings' choice buttons are as
  wide as their choice. The Python row has Python's logo. The thread's title is one button with its
  menu (double-click renames), and the project's name beside it starts a new thread there. The Files
  tab leaves out what `.gitignore` hides, with the dot-files, until **Show hidden and ignored files**
  is on; a file git tracks is always listed.

## 0.5.7 (2026-12-17)

- **Open in default app.** The file tree's right-click menu (and `Ctrl+Shift+Enter` on the selected
  row) opens a file with the app Windows uses for it, as Zed does; a folder opens in Explorer. A
  program or script does what Windows associates with it, which can mean it runs.

## 0.5.6 (2026-12-17)

- **Threads as tabs (off at first).** **Settings ▸ General ▸ Show threads as tabs** puts a bar of
  tabs above the conversation, as Zed keeps files. A thread clicked in the sidebar opens in the
  italic preview tab, which the next click replaces; send a message in it or double-click the tab
  (or the sidebar row) to keep it. Each tab has the sidebar's status mark; back and forward arrows,
  **+** for a new thread, sideways scrolling, drag to reorder, a right-click menu (Close, Close
  Others, Close to the Right, Close All, Pin) and a middle click to close. Keys: `Ctrl+Tab` /
  `Ctrl+Shift+Tab` (most recent first), `Ctrl+W`, `Ctrl+Shift+T`, `Alt+2` to `Alt+9`; `Alt+1`
  stays **Show project files**, and in a terminal the keys go to the shell. The tabs come back on
  start. Closing a tab never stops or loses anything: the thread stays in the sidebar. With the
  switch off the app is as before.
- **Python environments, as in Zed.** In a Python project the thread details card has a Python row
  under the branch: the project's uv, venv, virtualenv and conda environments, in Zed's order and
  names, found from their files only. Nothing is activated until you pick it: until then the first
  one found shows as **Suggested**, not active. Once picked (or added by you for the project), it
  applies wherever the agent runs Python: its terminal (the result says so), its background
  commands, its `run_script` scripts (Python ones on the environment's own interpreter, all with
  its variables and `PATH`) and its subagents;
  each new panel terminal activates it too. **Add Virtual Environment** (`Ctrl+Shift+A` in the
  list) adds one by path, for the project or a subproject. Your pick is kept per project and
  subproject in `python-envs.json`.
- **Switch branches from the thread details.** The branch row opens Zed's branch list: filter,
  local and remote branches with their last commit, switch (git's own message shows when it
  refuses), create a branch from `HEAD` or the default branch, delete (a branch with unmerged
  commits asks first). The diff and the files follow a switch. Closed while a turn runs.
- **Editor logos from t3code.** **Open in** and its menu show t3code's logos for the editors it
  has (VSCodium has its own now); the others show a code symbol. The logos are no longer read
  from the programs, and `%APPDATA%\athena\editor-icons` is deleted at start.
- **A taskbar icon that shows its gradient.** The small sizes of the app icon have a steeper grey
  gradient, so the taskbar and Alt+Tab no longer show a flat dark square (if the old one stays,
  unpin Athena from the taskbar and pin it again).
- **Small fixes.** The model picker stays open after a model is picked, so the effort can be
  chosen; picking an effort closes it. The branch line under the message box is gone (the header
  and the details card have it). The diff panel's scopes are This turn, Working tree and Branch
  ("This thread" is gone). A staged item reads as one short line, its sources in the tooltip.
  **Settings ▸ General ▸ Default mode for new threads** sets the mode a new thread starts in;
  `approvals.mode` in `desktop-config.json` now holds the composer's mode names (`manual`,
  `accept_edits`, `plan`, `auto`, `yolo`), converted once from the old words. An older Athena
  reading the new file takes Manual and Plan for Accept edits.

## 0.5.5 (2026-12-16)

- **Thread details open at once.** Opening a thread shows its folder, **Open in**, the context and
  the requests rows straight away; the branch, **Push** and the changes follow when git has
  answered (it can take a second or two in a big repository). A folder already seen in this run
  starts from its last known git state, faded while it is read again if that takes a moment, and
  **Push** waits until it is current. The installed editors are looked for once per run, not per
  thread.
- **Every editor has its own logo.** **Open in** and its menu show each editor's own icon, read
  from its installed program (PyCharm and the other JetBrains IDEs, Cursor, VS Code, Zed...) and
  kept as a small picture in `%APPDATA%\athena\editor-icons`. An editor whose program has no
  readable icon keeps the code symbol; File Explorer keeps its folder.
- **Settings and Usage are at the top right.** The gear and the chart button moved from the
  bottom of the sidebar to the title bar, before a thin line and the panel buttons, with or
  without a thread open (also on the welcome page). The sidebar has no bottom bar any more: the
  thread list runs to the window's edge. `Ctrl+,` and `Ctrl+Alt+S` are unchanged. In the
  smallest window with the sidebar open, the chart button and the project's name give way (the
  project shows its letter tile; Usage is still a page of Settings).
- **Ages in months and years.** A thread older than 30 days shows `1mo`, `2mo`..., one older than
  12 months `1y` (a month counted as 30 days), instead of `439d`.
- **The highlighted row is round on both sides.** The open or hovered thread's highlight was
  square at the right while its quick buttons showed; it is now round at all four corners, and a
  long title fades out under the buttons instead of being cut.
- **A new app icon.** The alpha is a little smaller and optically centred on a dark grey gradient
  (the colours of Zed's icon). It shows in the taskbar and Alt+Tab of a new build, and in
  the Start menu and the installer once installed from a new installer.
- **`@` finds every file of the project.** The `@` menu now searches all the folders of the
  thread's project, not only the thread's own, and finds files `.gitignore` leaves out (after the
  tracked ones). With more than one folder, a result says which folder it is in, and a file of
  another folder is mentioned by its full path, which the agent can read. Large folders such as
  `node_modules`, `target` and `.venv` are offered by name and listed only when you type a path
  into them; `.git` never. A typed path can no longer list a folder outside the project.
- **The file tree hides dot-files, and has a right-click menu.** The Files tab leaves out names
  starting with a dot (`.git`, `.env`, `.ruff_cache`...) unless you press the eye button ("Show
  hidden files", remembered). A right click on a file, a folder or the empty part of the tree has
  New file, New folder, Reveal in File Explorer, Open in terminal, Open in editor, Cut, Copy,
  Paste, Duplicate, Copy path, Copy relative path, Mention in the message, Rename (also `F2`),
  Delete (also the `Delete` key; to the Recycle Bin, after a question) and Collapse all. A name
  is typed in the tree itself. Writes stay inside the project's folders, follow no link, never
  replace an existing file and refuse credential files.
- **Skills from other folders.** Settings ▸ Skills has **Skill folders**: the skills that other
  tools keep in `~\.agents\skills`, `~\.claude\skills` and `~\.codex\skills` are used when those
  folders exist (each can be switched off), and **Add folder** adds any other. They are listed
  with your skills, marked with their folder, and read-only: neither the agent nor the background
  review or curator changes them; a skill of your own with the same name wins. Each folder's line
  says how many skills it holds and names any that the safety checks left out (the security scan,
  a size limit, an unusable name). A change counts from the next thread. A data folder set with
  `ATHENA_HOME` looks in no home folder (set `ATHENA_SKILLS_HOME` to choose one).

## 0.5.4 (2026-12-15)

- **The context meter keeps the model's window.** Changing an endpoint's daily request limit in
  Settings (or activating an endpoint) no longer drops the context meter to a 256k window and a
  full bar. Only a removed endpoint forgets what it knew about its models; one whose address or
  context window you changed is asked again in the background and keeps its last known window
  until the answer comes. The meter shows the real number above the window instead of clamping it:
  "Context 750k / 256k (over the window)" with a full warning bar.
- **What a turn used, in plain words.** The footer under a turn's last reply says what is added
  up: "6.3M sent in total over 37 requests, 76k out" (a one-request turn keeps "12.3k in, 480
  out"), spelled like the meter, and adds the generation speed ("· 100 tok/s") when the provider
  timed the requests. The thread details have a **Requests** row under **Context**: how many model
  requests the thread has made (subagents and the background review included).
- **A thread stays in the project it was started in.** With two projects on the same folder, a
  thread started in the second no longer moves to the first once its first message is sent, and
  its system prompt names the second project's folders. Moving a thread to a project records it
  there. Threads made before this keep their place.
- **Commands show their output while they run.** A running `terminal` command or `run_script`
  script opens its card on its output: the last twelve lines, colours kept, a scroll inside, and
  "Waiting for output..." until the first line. The list follows the end until you scroll up in it
  (scroll back to the bottom and it follows again). The card closes when the command ends, unless
  you opened it; a click while it runs closes it. Scripts used to show nothing until they ended,
  and a Python program run by a command showed its output only at the end (Python is now always
  unbuffered); a script's card is now a command card with its language and its errors after the
  output. A background process's output (`process_manage`) is still shown only when the wait ends.
- **The message navigator covers the whole thread.** The marks at the right of a long thread now
  stand for every message you typed, from the first, not only the ones loaded so far; hovering an
  older one shows its first words, and a click reads the older pages in and scrolls to it.
- **Compaction shows in the timeline.** Where the context was compacted (by itself or with
  `/compact`), the conversation has a divider: "Context compacted: 231.4k to 40.2k tokens" with
  its time (and date, when it was another day). The live lines while it compacts carry a fold icon
  and no emoji (the editor agent shows the same plain words).
- **Approval questions are short.** In Auto mode, a command that needs your yes is explained in two
  lines: **Agent says:** what the agent says the command does (a new optional `description`
  argument of `terminal` and `run_script`, at most 64 characters), and **Flagged:** why it was
  stopped (at most 96). Everything else (which web pages or files the turn read, every flagged
  pattern of a script) is behind **Details**. A flag found twice is named once, and **Always
  allow** names only the kind of command. The editor agent's permission card uses the same text.
- **Check for updates.** **Settings > About > Updates** has a **Check for updates** button; nothing
  is checked by itself. It asks GitHub for the latest release of Athena and shows "Athena is up to
  date" or "<version> is available" with the release notes. **Download** fetches the installer into
  `%APPDATA%\athena\updates` with a progress bar and checks it against the SHA-256 file published
  with the release (a mismatch, or a download that fails, leaves nothing behind). **Install and
  restart** asks once more, checks the file again, starts the installer and closes Athena. The
  installer now waits up to 20 seconds for a running Athena (or editor agent) to exit before it asks
  you to close it, and with `/UPDATE` skips straight to installing over the last install. The
  installers are not signed: the hash proves the file is the published one, not who built it.
- **Find in a thread (Ctrl+F).** A find bar opens over the conversation: type, and every match is
  highlighted in the messages (the current one stronger), with "3 of 17" and a **Match case**
  toggle. **Enter** or **F3** goes to the next match, **Shift+Enter** or **Shift+F3** to the
  previous one, **Esc** closes the bar. It searches everything you typed and everything the agent
  replied, including the older part of a long thread that is not loaded yet (it is read in and
  scrolled to), and leaves out reasoning, tool calls and their output. A match never spans two
  messages, and a phrase with formatting inside it (part of it bold) is not found as one phrase;
  each word is. The current match always lands below the bar. In a terminal, **Ctrl+F** still goes
  to the shell.

## 0.5.3 (not released on its own; part of 0.5.4)

- **Queued messages can be read whole.** A message queued behind a running turn was cut at two
  lines. It now shows whole, and a long one folds at ten lines with **Show more** / **Show less**,
  exactly as it will in the conversation once sent. **Send now**, **Edit**, **Remove from queue**
  and **Show all N queued** are as before.
- **`/compact` summarizes a thread now.** Pick `/compact` in the message box's `/` menu
  ("Summarize the conversation so far to free up context"), optionally followed by what the summary
  should keep (`/compact the parser changes`). It runs like a turn: the thread shows "Compacting
  context" and then how many tokens the conversation takes now, **Stop generating** cancels it, and
  a message sent meanwhile waits behind it. The summary is written by the **Compression** side job's
  model, else the thread's own; nothing you see in the thread is removed. It is refused while a
  turn runs. Not in Zed or t3code yet. The context report (`/context`) and the "conversation is
  too long" error now name `/compact` (they named a `/compress` that did not exist).

## 0.5.2 (2026-12-11)

- **The mouse wheel scrolls only what is under the pointer.** The wheel in the command palette
  no longer scrolls the conversation behind it, and the wheel over an open list in Settings (the
  model list of **Settings ▸ Models ▸ Context window ▸ Another model**, and every other select)
  scrolls that list without moving the page. The same holds everywhere: the file finder, the
  project dialog and a list inside the conversation (a group of tool calls, a long command, its
  output) keep the wheel while they have something to scroll; a list that fits passes it on. The
  wheel over the **Scroll to end** button scrolls the conversation under it.
- **The diff panel's split can be dragged.** The border between the list of changed files and the
  diffs under it moves up and down (the pointer shows a resize arrow over it); the list keeps at
  least two rows and the diffs at least 120 px, a smaller window shrinks the list the same way, and
  Athena remembers the height. A double click on the border puts the list back to its own height.
- **Threads start in Auto.** The default permission mode is **Auto** (a reviewer model judges risky
  commands; file edits go through) instead of **Accept edits**. A mode you saved yourself in
  `desktop-config.json` (`approvals.mode`) still wins. Zed's mode picker shows the mode a new
  thread really starts in (it said Accept edits whatever the setting); t3code's threads still start
  in Manual, so that t3code's own policy answers. A thread you put in **Accept edits** asks about a
  risky command, as that mode says (with `approvals.mode` "smart" the reviewer used to judge it
  there too). Likewise with `approvals.mode` "off": it only starts threads in **YOLO**; a thread you
  put in **Accept edits** asks about a risky command again, and one in **Auto** has the reviewer
  judge it (both used to run it without asking).
- **"Open in" finds every editor you have.** The thread details' **Open in** button and its menu
  list the editors installed on this PC: Zed, VS Code, VS Code Insiders, Cursor, Windsurf, VSCodium,
  Sublime Text, Notepad++, the JetBrains IDEs (IntelliJ IDEA, PyCharm, WebStorm, RustRover, CLion,
  GoLand, Rider, PhpStorm) and Visual Studio, then File Explorer. Athena looks where their
  installers put them, on the `PATH` and in the registry, without starting any of them, and looks
  again when you open the menu or Settings. **Settings ▸ General ▸ Editor** lists the same editors
  (**Automatic** says which one it picks). An editor you chose that is not found right now stays
  chosen, marked "not found", and the button opens what Automatic would until it is back (it used
  to refuse). Files open at their line in each editor that can (Visual Studio opens the file only).
- **A notification when a turn ends.** When a turn finishes or fails while the Athena window is not
  in front, Windows shows a notification headed with the thread's title ("The turn finished." or
  "The turn failed."; never the reply itself, since notifications show on the lock screen).
  Clicking it brings Athena to the front with that thread open. Prompts queued behind a turn give
  one notification, when the last of them is done. A turn you stopped says nothing,
  and nothing is shown while you are in the window. **Settings ▸ General ▸ Notifications** turns
  these off with the ones for a thread that waits for you.
- **A dot between the model and the effort.** The model button in the message box reads
  "gpt-oss:20b · High" instead of "gpt-oss:20b High".
- **The sidebar's dot stays clear of the project buttons.** A closed project's dot (working,
  waiting, failed, unread) now follows its name and never lies under the gear or the new-thread
  button that appear on hover; a long name is cut before the buttons instead.
- **Taller menu rows with matching corners.** Every menu, drop-down and list (right-click menus,
  the **Open in** menu, the title's menu, Settings' lists, the command palette, the file finder, the
  composer's `@` and `/` menu and the model picker) has rows at least 28 px tall (32 in the palette,
  finder and composer lists), and the highlighted row's corners follow the menu's own (a row's radius
  is the menu's minus the gap around it).
- **Delta is the dark theme.** With **Settings ▸ Appearance ▸ Colour mode** on **System** (the
  default) and Windows dark, Athena wears the bundled **Delta** theme instead of Default Dark;
  **Dark** picks Delta too. A light Windows keeps **Default Light** (Delta has no light version).
  A theme you picked yourself, Default Dark included, stays picked. If you had pressed **Dark** before,
  you keep Default Dark and Colour mode now shows **Custom**; press **Dark** again for Delta.
- **The "Thinking" shine shows in every theme.** The band that sweeps "Thinking" could not be seen
  in a theme whose muted text is as bright as its text (Delta). Its colours now keep a set
  contrast with each other in any theme, and the band carries a touch of the theme's accent colour.
- **Muted text is muted in themes that make it as bright as text.** A Zed theme whose `text.muted`
  equals its `text` (Delta does) draws secondary labels, timestamps and hints in its muted icon
  colour instead.

## 0.5.1 (2026-12-10)

- **Text sizes in pixels.** Settings > Appearance has a size for each kind of text instead of
  the two percentages: **Interface text** (14 px), **Conversation text** (14 px; the message box
  is a pixel larger, so it grew from 14 to 15 px) and **Code text** (13 px), each with **-** and
  **+**, and **Reset**. A size you chose before is kept: the old percentage becomes the pixels it
  drew with.
- **`Ctrl+=` / `Ctrl+-` / `Ctrl+0`** make every text a pixel larger or smaller, or reset them,
  as in Zed (`Ctrl++` works too); also in the command palette and from the terminal.
- **A rounded app icon**, like Windows 11's own (taskbar, Start menu, Alt+Tab, the installer).
- **No icon at the top left** of the window: the title bar and the sidebar show the name only.
- **Shorter tooltips** on buttons ("Refresh", "Skip the question", "Nothing to push").
- **Bundled skills:** `dogfood` and `sdlc-review` are no longer bundled (they needed a browser
  tool and a kanban board Athena does not have; a copy already in your skills folder stays), and
  the others no longer point at tools, skills or chat apps Athena does not have.
- **Staging named right:** the curator's **Apply its proposals without asking** and `/memory` now
  send you to **Settings ▸ Staging** (they named pages that no longer exist).
- **A context window per model.** **Settings ▸ Models ▸ Context window** has a field for the
  default model and for any model you choose under **Another model**: empty is **Auto** (the field
  shows what Auto gives, "Auto (131,072)"), a number of tokens (1,024 to 10,000,000) is used for
  that model over the endpoint's own **Context window** and what the server says. It decides when a
  thread is compressed, how full the context meter is and how large tool results may be, from the
  next message. In `config.json` it is the endpoint's `model_settings`, for example
  `"model_settings": {"qwen3:32b": {"context_length": 40960}}`; a hand-edited value out of bounds is
  ignored, not an error. See [docs/user/providers-and-models.md](docs/user/providers-and-models.md).
- **The context meter follows the endpoint's Context window** (it showed what the server listed,
  even when you had set the endpoint's window), and an endpoint's **Context window** below 1,024 or
  above 10,000,000 tokens is refused with the reason (one already in `config.json` outside those
  bounds now counts as Auto).
- **`config.json` is saved safely:** a change is written to a new file and swapped in (a crash no
  longer leaves a cut file), changes made at the same moment (the model picker, Settings) no longer
  overwrite each other, and a file a hand edit broke is never saved over: the setting is refused
  with the reason until the file is fixed.
- **Settings files tidied:** `desktop-config.json` no longer gets defaults for the `display.*` and
  `stt` keys nothing reads (a file that has them still loads), and a few internals of the retired
  web page are gone. Nothing you set changes.
- **Smoother running indicators:** the spinning ring and the three dots both draw at 90 frames a
  second (60 and 30 before), where the display is that fast.

## 0.5.0 (2026-12-10): Athena

The app has a new name, **Athena**, and is now one native app: a Rust window (GPUI) over the same
agent backend, with nothing hosted and no accounts. This release is a clean break from 0.4.x:
Athena starts empty under its own names and does not read the old data.

### What you must do
- **Set up again in Athena:** add your endpoints and re-enter their API keys (Settings >
  Providers; keys are stored in Windows Credential Manager under the service `athena`), add your
  projects again, and copy any memory notes or skills you want to keep by hand from the old app's
  data folder under `%APPDATA%` into Athena's (`%APPDATA%\athena`; see
  [docs/user/data-and-troubleshooting.md](docs/user/data-and-troubleshooting.md)).
- In your repositories, Athena reads `.athena` folders and ATHENA.md or .athena.md instruction
  files: rename the old ones if you used them. The data folder override is `ATHENA_HOME`, and every
  other environment setting starts with `ATHENA_`.
- **Uninstall the old app** (Settings > Apps > Installed apps, under its old name) when you no
  longer need it: Athena installs beside it and does not replace it. Delete the old data folder and
  its Credential Manager entries once you are sure you have what you need.

### Athena
- **One app.** The web-page app (Tauri and WebView2) and its page server are retired; the native
  app that was a preview in 0.4.5 is now the app (`athena.exe`). The older GPUI app is gone too.
- **The editor agent stays:** `athena-acp.exe` lets Zed and t3code use Athena over the Agent Client
  Protocol, on the same data folder ([docs/user/editors.md](docs/user/editors.md)).
- **A new installer:** a per-user NSIS installer (no administrator prompt) into
  `%LOCALAPPDATA%\Programs\Athena`, with a Start menu shortcut, an optional desktop shortcut, an
  "Installed apps" entry and an uninstaller. Installing, updating and uninstalling never touch your
  data. Both exes carry their name and version (Task Manager shows "Athena").
- **A user guide** in [docs/user/](docs/user/README.md): getting started, providers and models,
  modes and approvals, projects and threads, skills, memory, the panes, settings, shortcuts,
  editors, data and troubleshooting.
- **The `athena` skill**, bundled and installed into your skills folder: it tells the agent how
  Athena is set up and changed (where settings and data live, how to add an endpoint, a skill, a
  memory note, a theme; how the code fits together).
- The new name and icon everywhere: the title bar, the sidebar, the welcome page, notifications.

### Fixed and improved after the 0.4.5 preview (the trial)
- **Threads:** a details card per thread, projects as containers (with or without a folder,
  threads moved between projects), smoother scrolling, long prompts folded, a message navigator,
  retry from a message.
- **Tool cards and activity:** clearer command and edit cards, activity rings and dots that move
  smoothly, selection and right-click menus in tool output and in every text field.
- **Composer and attachments:** drop files anywhere on the window, large files copied in the
  background, file chips, image input per model with an override, the mode's description and the
  branch under the message box.
- **The diff pane:** the file list first, only opened files' hunks, whole-row headers, a Branch
  scope.
- **Settings** as a large dialog over the window, with a Usage button, **text size and density**,
  and the curator's last run in words.
- One cached list of each endpoint's models (no wait when a menu opens), a gear to edit a project,
  dividers in the sidebar.

### Known limits
- Windows 10/11 x64 only. The installer is not code-signed: SmartScreen warns about an unknown
  publisher ("More info" > "Run anyway").
- A screen reader finds the controls but not the text of messages, tool output or the terminal.
- MCP servers cannot be added from the app; checkpoints are taken but there is no restore screen
  yet ([GAPS.md](GAPS.md)).

## Before Athena (0.1 to 0.4.x)

Releases 0.1.0 to 0.4.6 came out under the project's earlier name, as a web-page desktop app on a
Rust backend, with the native app added as a preview in 0.4.5. Along the way they brought the
request-frugal agent loop (daily request limits, budget profiles, provider fallback), the
self-improvement loop (a review after a session, the skill curator, staging of writes that follow
untrusted content), memory in a database with tiers and a local index, the path policy and the
optional low-integrity shell sandbox. Their notes are in this file's git history and on the
repository's GitHub releases.
