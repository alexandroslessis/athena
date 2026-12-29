# Projects and threads

The sidebar on the left lists your **projects**, and under each its **threads** (conversations),
newest first. Pinned threads sit at the top under **Pinned**.

## Projects

A project is a named container with folders: usually one folder (a repository), sometimes
several, sometimes none.

**To add a project:** press **New project** (the folder icon at the top of the sidebar). Give it a
**Name**, choose an **Icon** (a glyph, **Choose picture…** for an image of your own, or
**Monogram**: the first two letters of the name, or the first letter of each of its first two
words), and press **Add folder…** under **Folders** for each folder it covers. The first
folder is the **Primary** one: new threads start there (**Make primary** changes it). Press
**Create**.

**To change a project:** right-click its header (or use the gear on it) for **New thread**, **Copy
path**, **Edit project…**, **Rename project**, **Colour** and **Remove project**. Removing a folder
from a project never deletes anything on disk.

**To remove a project:** **Remove project** (or `Delete` with its header selected) archives the
project's threads and takes the project off the sidebar at once. Nothing on disk is touched and no
thread is deleted. A notice offers [**Undo**](#undo) for 8 seconds, which puts the project back with
its icon, threads and pins. After that the threads are in **Settings ▸ Archived threads**, and one
you **Restore** comes back under **No project**, also when you have added the folder as a project
again (**Move to project** puts it into one). A new thread started in the project's folder makes a
group for that folder again.

- While one of the project's threads is running, or has a subagent or a background process still
  running, a box names it instead and offers **OK** only: stop it (a process has **Stop** on
  its card and in the line under the conversation, see
  [Commands in the background](#commands-in-the-background)), then remove the project.
- If a thread cannot be archived, the message says which one, and the project and its threads stay as
  they were.

**A project with no folder** is fine for work that is not about a folder (research, writing,
questions). Each of its threads gets its own working folder inside Athena's data folder
(`scratch\<thread>` in `%APPDATA%\athena`), where the agent's files, its commands and the Files tab
work. Deleting such a thread deletes its scratch folder with it.

A folder can be in more than one project. A thread stays in the project it was started in, even
when another project covers the same folder, and its agent is told about the folders of that project.
Threads made before this release stay where their folder put them.

Threads whose folder no project covers are grouped by repository automatically; threads with no
folder at all sit under **No project**. Such an automatic group has the same menu, with **Change
icon…** in place of **Edit project…**: renaming it, or pressing **Save** in that dialog, makes it a
project of yours with that folder (its threads, colour and open or closed state come along).
**Remove project** works on it as on any project.

## Threads

**To start one:** `Ctrl+N`, the **New thread** button at the top of the sidebar, or the one on a
project's header when you point at it. The thread works in the project's primary folder.

**Folder and branch:** under the new thread's message box, the button at the left names the project;
click it to start the thread in another one (or in **No project**). The attached files, the mode, the
effort and the agent go with you (the agent only if that project has it), and so does what you typed,
unless something already waits there. The button at the right names the branch of the folder and
opens the branch list: pick one to check it out, or type a new name to create it. A checkout is
refused while a thread is running in that folder, and **Send** waits until it has ended. The details
button in the title bar opens a small card with **Open in** *editor*, the branch and the uncommitted
changes.

**To find one:** **Filter threads** (`Ctrl+F` in the sidebar) narrows the list by title; `Ctrl+K`
searches threads, projects and actions together. A project shows its newest threads first;
**Show more** lists the rest. Each thread shows its age at the right: `now`, `5m`, `3h`, `2d`, then
months from 30 days (`1mo`, `2mo`) and years from 12 months (`1y`); a month is counted as 30 days.

**What needs you:** a thread that finished, failed or waits for an answer while you were elsewhere
is marked in the list, and the marked threads are counted in red on Athena's taskbar icon (**9+**
above nine) and at the top of the sidebar (**2 need you**). Click that, or press `F8` (**Go to next
thread that needs you**), to go to the next of them: first the threads that wait for an answer, then
the failed ones, then the finished ones, the oldest first in each. A finished or failed thread keeps its mark until you open it, a waiting one until you
answer; bringing the window to the front clears only the thread it shows. The thread in front of
you is never counted. The marks do not outlast a restart. To hide the number: **Settings ▸ General ▸
Show a count on the taskbar icon**. (If it never shows, look at Windows' own **Show badges on taskbar
apps**, in the taskbar's settings.)

**Right-click a thread** (or point at it for the quick buttons) for:

- **Rename** (also `F2`, or double-click the thread in the sidebar or the title above the
  conversation; with tabs on, a double click in the sidebar keeps the tab instead).
- **Pin** / **Unpin**: keep it at the top of the sidebar.
- **Archive**: take it out of the sidebar without deleting it; a notice offers [**Undo**](#undo).
  Archived threads are in **Settings ▸ Archived threads**, where **Restore** brings one back and **Delete** removes it for good.
  **Archive idle threads** there archives threads you have not used for a number of days (pinned
  and running threads stay).
- **Move to project**: put it in another project (dragging it onto the project works too).
- **Copy thread ID**.
- **Delete…**: removes the conversation for good, after a question. It cannot be undone.

### Undo

What can be brought back is done at once, without a question, and a notice at the bottom right says
what happened, with **Undo** for 8 seconds: archiving a thread, removing a project, archiving a
skill, and taking a queued message out of the queue. **Undo** puts the thread back with its pin and
tab, the project with everything that was in it, the queued message at its place in the queue (it
does not go into a turn that started meanwhile). The offer is only good while Athena runs; a thread
or a skill can still be restored from **Settings** later. What cannot be brought back, such as
deleting a thread, still asks first.

**The start page.** With no thread open, the middle of the window has **New thread** and your five
newest threads; click one to open it.

**Threads as tabs.** With **Settings ▸ General ▸ Show threads as tabs** on (it is off at first),
the threads you open stay as tabs in a bar above the conversation, as Zed keeps files:

- A thread you click in the sidebar opens in the **preview tab**, whose title is in italics; the
  next thread you click takes its place. Send a message in it, or double-click the tab or the
  thread in the sidebar, and it stays as a tab of its own. While tabs are on, a double click in the
  sidebar keeps the tab instead of renaming the thread: rename with `F2` or the menu.
- Each tab shows the thread's title and the same mark as the sidebar (working, waiting for you
  or for its subagents, failed, done). Click a tab to show its thread; its **×** (on the tab you are on, or the one you
  point at) or a middle click closes it. Closing a tab does nothing to the thread: it stays in the
  sidebar. Closing the tab you are on shows the one you were on before it; so does archiving or
  deleting its thread, which takes its tab away.
- The arrows at the left go back and forward through the threads you looked at; **+** at the right
  starts a new thread in the current project. Tabs that do not fit scroll sideways. Drag a tab to
  move it.
- Right-click a tab for **Close**, **Close Others**, **Close to the Right**, **Close All** and
  **Pin**. Pinned tabs go first, have a pin instead of **×**, and stay when you close the others.
- The keys: `Ctrl+Tab` and `Ctrl+Shift+Tab` switch tabs, `Ctrl+W` closes one, `Ctrl+Shift+T`
  reopens the last one closed, `Alt+2` to `Alt+9` go to that tab ([Keyboard
  shortcuts](shortcuts.md#tabs)).
- The tabs, their order and the one you were on come back when Athena starts again. Switching tabs
  off takes the bar away and keeps them for the next time.

**The title bar** names the open thread. Click the project's name to start a new thread in that
project. Click the thread's title (a small arrow shows when you point at it) for its menu;
double-click the title to rename it. The menu (also a right click there) has **Rename thread**, **Pin thread**,
**Branch from latest reply**, **Export as Markdown…**, **Export as HTML…**, **Copy thread ID** and
**Archive thread**. **Settings ▸ Data ▸ Export all…** saves every thread as Markdown.

## Inside a thread

- **Retry:** point at one of your messages and press its **Retry** button to run it again. If
  later turns would be lost, Athena says so first ("Retry from here also deletes the 2 later turns
  after this message.") and waits for **Retry anyway**. Files the agent changed stay as they are:
  Retry does not undo them.
- **Edit message:** the pencil beside **Retry** opens the message where it stands, with its text,
  skills and attachments. Change it and press `Enter` (or **Send** under it):
  the thread restarts from that point. See [Edit a sent message](#edit-a-sent-message).
- **Branch from here:** the button under a reply starts a new thread with the conversation up to
  that reply. The original stays as it was.
- **Copy message:** the button beside a message, or right-click it.
- **Copy anything else:** the tool cards (with their arguments, output and diffs), the reasoning,
  what subagents did, notes, errors and what a `/command` answered can all be selected with the
  mouse (`Ctrl+C` copies). Right-click one for **Copy** (what you selected, else the whole block)
  and **Copy all**.
- **Long code and output:** a code block or a command's output of more than 20 lines is folded.
  **Show all 214 lines** (in the top right corner of a code block, beside the output's lines) opens it, **Show less** folds it again; a command's
  output shows its last lines while folded, other output its first. One button opens every long
  block of a message. **Wrap long lines**, beside **Copy**, breaks long lines to the width; with
  it off, code scrolls sideways and a long line of output is cut. It is one choice for code blocks (on at first) and one for output
  (off at first), and Athena remembers both.
- **Addresses in command output:** an `http` or `https` address in the output of a command is a
  link: click it to open it in your browser. Nothing opens by itself. An address with a user name,
  other letters or hidden characters in it is left as plain text, and `0.0.0.0` opens as
  `localhost`.
- **The to-do list:** when the agent keeps one for a long task, its card shows the steps with
  their marks (to do, in progress, done, cancelled), and while a turn runs the step at work is
  named beside **Working for**. The latest list is also a row of the thread details card (below).
- **The message navigator:** with two or more of your messages and room on the left of the text,
  a thin column of marks shows one mark per message you wrote, in the whole thread, from the
  moment it opens (a long thread is read a part at a time, but every message has its mark). Point
  at a mark to see that turn, click to jump to it: a message further back than what is shown yet
  is read in first (its card shows only your words until then), then scrolled to the top. The
  keys work too: `Tab` to the column, the arrow keys, `Home` and `End`, `Enter`.
- **Find in thread:** `Ctrl+F` opens a find bar at the top right of the thread, and the
  conversation moves down to make room for it. It searches
  the whole thread, including the parts not shown yet, but only what you wrote and the replies'
  text: not the reasoning, the tool calls or their output. The bar counts the matches ("3 of
  17") and every match is marked in the text, the current one more strongly. `Enter` or `F3`
  goes to the next one, `Shift+Enter` or `Shift+F3` to the previous one; a match further back is
  read in first. The **Match case** button makes `Parser` and `parser` different. A match stays
  inside one message (a word at the end of one message and the start of the next is not found),
  and line breaks and runs of spaces within a message count as one space. A phrase with
  formatting inside it (`the parser` where only "parser" is bold) is not found as one phrase;
  each word is. A folded code block in a message with a match is opened. `Esc` closes the bar
  and leaves the thread where you are; the next `Ctrl+F` brings back the same words.
- **When the context was compacted:** when Athena summarizes a long conversation to free up
  context (on its own near the window, or with `/compact`), the thread shows "Compacting context"
  with a fold icon while it works (the same line says when it is done), then leaves a thin line across
  the thread where it happened:
  **Context compacted: 231k to 40k tokens** with the time. The line stays when you open the
  thread again. Everything above it is still there for you; only the model reads the summary
  instead.
- **Thread details:** the first button of the title bar (**Toggle thread details**) shows a card
  with the thread's folder, branch and **Open in** to open the
  folder in your editor (`Ctrl+O`). The arrow beside it lists every editor found on this PC and
  File Explorer, to open the folder in another one this once (see
  [Your editor](panes.md#your-editor)). Each editor is shown with its logo; one without a logo has
  a code symbol instead.
  Where the window has room beside the conversation, the card stands there and the button hides it
  or shows it again. In a narrower window the button opens it over the conversation, until you
  click somewhere else, press `Esc` or click the button again.
  The card opens in two steps: the folder and **Open in** show at once, the branch, **Push** and
  **Changes** a moment later, when git has answered (a second or two in a big repository). The
  branch rows you saw last time in that folder stay on screen, faded, until the new ones arrive;
  **Push** waits for them. Two rows at the bottom of the card count the thread:
  - **Context** is how full the model's window is: the size of the **last request's** prompt
    (`27k / 200k`), not a sum. If that prompt is bigger than the window Athena knows, the bar is
    full in the warning colour and the row says **over the window** in its tooltip; the number is
    the real one, never cut to the window. Set the right window in **Settings ▸ Models ▸ Context
    window** (see [Providers and models](providers-and-models.md#context-window-per-model)).
  - **Requests** is how many model requests the thread has made (`100`). The tooltip says what is
    counted: the thread's own requests, its subagents' and the background review's included.
    There is no maximum; the provider's daily limit is on the **Usage** page.

  Once the agent has written a to-do list, a **To-do list** row says how far it is (`3 of 7`,
  the cancelled steps not counted). Click it (its name or its arrow) for the steps with their
  marks.

  Once the thread has had a subagent, a **Subagents** row says how many wait for you, else how many
  run, else how many there were. Click it (its name or its arrow) for the list: each one's name, how
  it stands and its time, first those that run, then the ones that have ended under **Previous
  subagents**. Click one to open it in the right panel; **Show in right panel** shows the
  **Subagents** tab. In the sidebar, a thread's row shows a small robot with the
  number of its subagents that run.

  Once the thread has skills, a **Skills** row follows with their number. Click it for a list of each
  one's name and how it came in: **automatically** (attached because it fit a message), **by you** (named
  with `/`) or **by the agent**. Click a name to read the skill in the right panel. A skill whose
  text a compaction summarized away is no longer listed.

  In both lists the arrow keys move, `Enter` opens the marked row and `Esc` closes the list.
- **Switching branches:** click the branch row of the details card (its name or its arrow). A list
  opens with a filter field on top, your local branches and then the remote ones, most recently
  committed first, each with the age and subject of its last commit; the current one has a tick. A
  remote branch that a local one already follows is not listed twice. The button beside the field
  (`Ctrl+Shift+I`) shows **All**, **Local** or **Remote** branches.
  - `Enter` or a click checks the branch out. A remote branch gets a local branch of the same name
    that follows it. If you already have a local branch of that name, that branch is checked out
    as it is (its own commits stay; it is not moved to the remote's), and set to follow the remote
    one only if it follows nothing yet.
    Uncommitted changes go along with you; when git refuses because they would be overwritten,
    nothing changes: under the row Athena says what to do, with git's own message under
    **Details** (Athena never stashes or forces).
  - Type a name no branch has to get **Create branch** `name`, from where you are now (spaces
    become dashes). Its **from main** button (or `Ctrl+Enter`) starts it from the default branch
    instead; such a branch does not follow the default branch.
  - To delete a local branch other than the current one, use the bin on its row or
    `Ctrl+Shift+Backspace`. If it holds commits no other branch has, Athena asks before it deletes it
    anyway. Remote branches are not deleted.
  - While a turn runs in the thread the row says **turn running** and cannot be opened: the agent's
    files would change under it.
  - For the same reason, switching or creating a branch is refused while **another** thread working
    in the same repository folder (or a folder inside it) is running: “*title* is running in this
    folder. Stop it or wait, then switch.” shows under the row. A separate git worktree is a folder
    of its own.
- **The Python environment:** in a thread whose project is a Python project (a `pyproject.toml`,
  `requirements.txt`, `setup.py`, `uv.lock`, a `.venv`, or `.py` files), the details card has a row
  under the branch (under **Open in** when the folder is not a git repository) with the thread's
  Python environment, named as Zed names it (`Python 3.12.7 (myproj; uv)`), or **No virtual
  environment**. Click it (its name or its arrow) to pick one; your pick is kept for the project's
  folder (and the subproject, the nearest folder with a `pyproject.toml` above the thread's), so it
  does not change when a new environment appears. The row says the environment's name and Python
  version; hover it for the whole name and the interpreter's path.
  - **Nothing is activated until you pick it.** When you have picked nothing, the row shows the
    first environment Athena found, in grey and marked **suggested**: it is not active, and nothing of
    it runs in the agent's terminal or its scripts. Pick it (the same row in the
    list, or `Enter` on it) to use it. An environment you added yourself for this project or
    subproject counts as your choice: the first one is active where you have picked nothing.
  - The list has a filter (**Select a virtual environment for the project root…**), the
    environments you added first, then those Athena found: uv projects and workspaces, `.venv`,
    `venv` and other virtual environments in the project and the folders directly inside it, and
    conda environments (from `CONDA_PREFIX`, `conda` on the `PATH`, the usual install folders such
    as `%USERPROFILE%\miniconda3`, `~\.conda\environments.txt` and `.condarc`). Each row has the
    interpreter's path; the active one has a check, a suggested one says **Suggested** and has no
    check. `Enter` or a click picks.
  - **Add Virtual Environment** (`Ctrl+Shift+A` in the list): give the path of a Python interpreter
    or of an environment folder (or **Browse…** for a folder), then its name and where it is
    offered: **Global** (all your projects), **Project** (anywhere in this project) or
    **Subproject** (only in the subproject you are in). A Project or Subproject one is active
    there unless you picked another; a Global one is listed everywhere but active only where you
    pick it. The bin on its row removes it (and your pick of it); then the next one you added for
    the project is active, else none. `Escape` goes back to the list.
  - **What it changes:** wherever the agent runs Python, from its next command: its terminal
    (`python`, `pip` and `VIRTUAL_ENV` are the environment's; the command's result tells the agent
    once), the commands it starts in the background, the scripts it runs with `run_script` (they
    start with the environment's `VIRTUAL_ENV` or `CONDA_PREFIX` and its folders first on the
    `PATH`), and its subagents (one that works in another folder gets only an environment picked for
    that folder). The
    approvals and the `low` sandbox apply as before. Finding the environments only reads files:
    nothing in them runs until you pick one. The agent's Python scripts (`run_script`) run on
    the picked environment's own interpreter, so its packages are there; with nothing picked they
    run on a Python of your machine that uv finds, never on the project's `.venv`. If the picked
    environment's interpreter has been deleted, the script fails with a message naming it: pick
    another.
  - **Known limits:** a venv is activated with its PowerShell script, `activate.ps1` in its
    `Scripts` folder, which the agent's PowerShell runs whatever your execution policy is. Conda
    environments are activated through conda's own shell hook (`conda shell.powershell hook`, so
    `conda init powershell` is not needed). A conda environment Athena cannot name (one made by
    path, outside the install) is listed but never activated in a shell (once picked, the agent's
    Python scripts still run on its interpreter).
    When the agent's terminal could not activate the environment, a warning under the row says
    so, with the shell's message under **Details**; a background command does not report an
    activation failure, only an interpreter that is gone.
- **Under an answer:** point at the last reply of a turn (or reach it with the keyboard) for
  **Copy**, **Retry**, **Branch from here** and the time. A turn that failed or that you stopped
  keeps its **Retry** button in sight (a failed one [under its error](#when-a-turn-fails)), also
  after a restart, until you write the next message.
- **What a turn used:** hover the time under the turn's last reply. A turn of
  one request reads `12.3k in, 480 out` (the same number as **Context**); a longer one reads
  `6.3M sent in total over 37 requests, 76k out`, because every request sends the whole
  conversation again, so the prompts add up far past the window (the tooltip says "All 37 requests,
  added up" under it). That is what the turn cost in tokens,
  not how full the context is: **Context** in the card is that. When the provider's replies could
  be timed it gives the turn's speed too, such as `· 100 tok/s` (the turn's output tokens over the
  time spent generating them, not waiting for tools). A thread read back from disk has the time
  alone.

### When a request fails

A request to the model that fails for a passing reason (a rate limit, an overloaded or broken server, a
lost connection, a reply that breaks off) is tried again by itself. A row at the end of the
conversation shows the error, how long the wait is and which attempt comes next ("Trying again in 9
seconds · Attempt 2 of 4"):

- **Retry now** does not wait.
- **Stop** ends the turn.

The waits are 5, 10, 20 and 40 seconds, or what the server asks for. A reply that broke off goes on where it
stopped, and a command that already ran is not run again. When every attempt fails, the turn ends with
the last error and you can **Retry** the message. A wrong key, an unknown model, a request the server
refuses and a used-up quota are not tried again. How often: **Settings ▸ General ▸ Retry failed
requests**. With a [fallback](providers-and-models.md#side-jobs-and-fallbacks) set, an endpoint that is
down is tried only once more before the fallback answers. A subagent's wait shows on its line.

### When a turn fails

The conversation says in plain words what happened ("The provider refused the API key."), what
Athena did before it gave up (it tried again, or moved to the fallback model) and what you can do,
with a button where there is one:

- **Open Providers** opens that page of the settings.
- **Retry** runs your message again. It is offered on the newest turn only, in place of the one
  under the reply.
- **Details** shows the provider's own text, with **Copy**.

A turn that hit one of Athena's own limits says so in one line. A right click copies the whole.

### Commands in the background

The agent can start a command that goes on after its step: a server, a watcher, a long build.

- **Its card stays live, on one line:** the command, **Running in background** and how long it has
  run. Click it to see the newest output as it comes, with **Stop** under it; click again to close
  it. It never opens by itself. When the command ends, the card says its exit code (when it failed) and how long it ran,
  or **Stopped**.
- **A line under the last message** says what you are waiting on ("Waiting on 1 subagent and 1
  command"; "Running" while the agent works) and names them, background subagents too. It scrolls
  with the conversation. **Details** opens the list in place: a subagent's row opens it in the right
  panel, a command shows the end of its output, each has its time and its own **Stop**, and the
  arrow button beside a command takes you to its card. The line's **Stop** ends everything it lists, not the
  agent's turn.
- **A server's address:** when a command in the background prints an address of this computer
  (`http://localhost:5173`), the line gets **Open**, which opens it in your browser. With more
  than one such command, each has its own **Open** under **Details**.
- **A request that waits** (a subagent needs approval or has a question) gets a
  line of its own above that one, such as "2 subagents need approval"; **Open approval** (or **Open
  question**) shows the request and the subagent.
- **Stop** ends the command and everything it started. So does deleting the thread or moving it to
  another folder.
- **Closing Athena** ends them all, without asking. When you open the thread again, the card shows
  the last output and **Ended when Athena closed**.

A check of such a command by the agent (waiting for it, reading its output) shows as a command's
card too. Athena keeps the newest lines of the output (about 8 KB on the card), so a very chatty
command does not fill the memory. A command a subagent starts ends when the subagent does, and is
not listed.

The agent can ask to be told when a command ends: see
[When background work ends](#when-background-work-ends).

### Subagents

The agent can hand parts of a task to **subagents**, several at once, also as
[agents from other folders](skills.md#agents-from-other-folders). They work in the background: the
agent says what it started and ends its turn, and you can go on writing to it meanwhile. Each has a line in the
conversation: what it is called, the start of its answer when it has one, and on the right how many
tools it used and for how long. Click it to open the subagent in the right panel.

Before they start, a panel above the message box shows what each one will run on. It is filled in
with what the agent chose, or your default.

- Click a **model** or an **effort** to change it. **Use for all** (`A`) gives the lit row's choice
  to the others.
- **Start** (`Enter`) starts them. **Don't start** (`Esc`) starts none, and the agent is told so.
- With the keyboard: the arrow keys and `Tab` go from one menu to the next, `Space` opens one.
- You can also just say it in your message: "use the cheap model for the search".
- You can look at another thread first: the panel waits, with what you picked so far.

Each subagent's requests count under its own endpoint, with that endpoint's daily limit. To skip the
panel, turn off **Settings ▸ General ▸ Choose models before subagents start**; in YOLO it never
shows. The agent then picks by itself, from the models of all your endpoints, or takes the default:
**Subagent model**, under the switch.

**The Subagents tab** of the right panel is there once a thread has had a subagent, with a dot while one
runs (blue) or waits for you (amber). It never opens by itself: click a subagent's line, the tab, or run
**Show subagents** from the command palette (`Ctrl+K`). It lists all the thread's subagents, the newest
first. Click one to see what it does; the arrow at the top goes back to the list.

- At the top is what it was asked: click it to read all of it. Under that is what it writes, thinks
  and runs, as it happens. The panel follows the end until you scroll up.
- At the bottom is a message box of its own, with its model and effort. `Enter` sends, `Shift+Enter`
  starts a new line. It reads the message at its next step, also when it was about to finish: then it
  goes on with it. What you have written and not sent is kept for each subagent until you close Athena.
- **Stop** is the red square at the top and in the empty message box, or on its row in the list when
  the pointer or the keyboard is on it. It ends that subagent. The others and the agent's turn go on.
- When it needs your approval or has a question, it says **Waiting for you**. The request shows
  above the thread's message box as the agent's own do, with the subagent's number and title, and in the
  panel above the subagent's. Answer in either place. Or send it a message there: that declines the
  request and tells it what to do instead. The other subagents go on meanwhile. See
  [Modes and approvals](modes-and-approvals.md).
- When it ends, its line has a tick, or says **Failed** (and why) or **Stopped**, as does the top of
  the panel. Everything it did stays in the panel, with its answer at the end, also in a thread you
  open later.
- After its end you can still write to it. It goes on where it was, with all it knew, in the
  background, and the agent is told what you wrote and what came of it. This also works for one that
  failed or that you stopped, and after a restart of Athena. When it cannot go on, the reason is above
  the message box: its folder or its provider is gone, or as many as can run in the background do
  already. One that ended before version 0.5.14 has no message box.

The agent itself is given only the answers. Of a very long run the newest 200 steps are kept, and
long tool output is shortened.

**In the background.** Subagents run on when the agent's turn is over. The line under the
conversation lists them next to the commands, and the thread's row in the sidebar says **Waiting** until
the agent has reported what they found. The notification that the turn finished comes then, too.

- **Stop** in the message box ends the agent's turn, not them: use **Stop** in the right panel or in
  that line.
- While one runs, a message from before it started cannot be retried or edited, and the branch of its
  folder cannot be switched. Athena says which subagent it is: stop it, or wait for it.
- Deleting the thread, moving it to another folder or closing Athena ends them.
- When the agent's next step needs the answer, it waits for them inside its turn instead. You can ask
  for that: "wait for the subagents before you go on". In a thread started before version 0.5.14 the
  agent always waits, unless you ask for the background.

### When background work ends

The agent is told what a background subagent answered, and how a command ended that it asked to hear
of, with its last output. The conversation shows a line for each, such as **Background task
finished: Find where the parser reads a frame**; click it to go to the command's card, or to the subagent in the
right panel.

- **While the agent works** it is told at its next step.
- **When it is not working** it is woken: a turn starts by itself. Subagents that were started
  together wake it once, when the last of them has ended; write to it earlier and it is told of those
  that have. Such a turn has no **Retry**, as it has no message of yours. To have the agent told with your next
  message instead, turn off **Settings ▸ General ▸ Wake the agent when background work finishes**. The
  line under the conversation then says how many **results wait for your next message**.
- It is not woken for work you stopped, nor after you pressed **Stop** in the message box, until you
  write again. After a turn that failed, only work that ends later wakes it. And it is woken at most five times in a row without a message from you; the thread
  then says that a result waits.
- **Nothing is lost** when you close the thread or Athena. What ended goes with your next message,
  also what was still running and ended with Athena.

### Edit a sent message

Point at any of your messages and press the pencil (**Edit message**). The message turns into an
editor where it stood, as wide as it was, and everything below it is dimmed: that part is **deleted**
when you send. **Send** or `Enter` sends, `Shift+Enter` makes a new line, **Cancel** or `Esc` leaves
everything as it was. You can add
and remove attachments (files dropped anywhere on the thread go to the message you are editing), and `@`
and `/` work as in the message box. The model, the effort and the mode
are the ones chosen under the thread. No copy of the old conversation is kept: to keep it, use **Branch
from here** first.

**The files.** What the agent wrote with its file tools since that message goes back to what it was
before, and Athena names the files. This needs **Settings ▸ General ▸ File checkpoints** to have been on
when they were written. If one of the files was changed by something else since (you, a command,
another program), or has no copy, **no** file is put back.

**What stays.** Before it changes anything, Athena lists what it cannot undo: those files, the commands
that ran and the programs they started, changes to memory and to skills, MCP tools (but not those that
say they only read), and what subagents did. **Send anyway** goes on, **Keep editing** goes back to the
text. What a background review learned is not in the list.

The pencil is grey while a turn runs, and for a message from before the conversation was compacted (the
agent has only a summary of that part). If the new turn cannot start, the thread and the files are put
back and your edit is still open; if Athena closes before your message is saved, they are put back when it
starts again. When you open another thread, the text of an edit you have not sent is kept until you come
back, or until Athena closes; attachments you added to it are not.

## Project instructions

If the project's folder has a file of instructions for agents, the agent reads it at the start of
each thread: the first one found of **.athena.md** or **ATHENA.md**, else `AGENTS.md`, else
`CLAUDE.md`, else `.cursorrules`. `/init` in the message box asks the agent to write or update an
`AGENTS.md` from a scan of the repository.
