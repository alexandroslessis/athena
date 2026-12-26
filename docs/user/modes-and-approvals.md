# Modes and approvals

The agent can change files and run commands. The **mode** decides what it does on its own and what
it asks you first.

## The modes

The mode button sits at the left of the message box's footer. Click it to open **Permissions**,
which lists each mode with what it asks, and pick one (or use the arrow keys and `Enter`). Each thread has its own mode. The mode
you pick holds while Athena runs; after a restart (or after moving the thread to another project)
the thread is back in the default, so pick again if you want another mode.

The default is **Auto**. **Settings ▸ General ▸ Default mode for new threads** changes it to any of
the five below. It only picks the mode a thread starts in: threads open since Athena started keep
the mode they are in, and a thread you put in another mode follows that mode. (In the file,
`"approvals": {"mode": ...}` in `desktop-config.json` in the
[data folder](data-and-troubleshooting.md), with `manual`, `accept_edits`, `plan`, `auto` or
`yolo`. A file from an older Athena is converted once, the first time it is read: its `manual`
meant Accept edits, `smart` Auto and `off` YOLO. If you go back to an Athena older than 0.5.6, it
starts threads in **Accept edits** whatever the default says, also for **Manual** and **Plan**,
which ask more than that.)

| Mode | What it means |
|---|---|
| **Manual** | Always ask before making changes. |
| **Plan** | Create a plan before making changes. The agent reads and thinks, and may write its plan (under `.athena\plans\` in the project), but does not change your files. |
| **Accept edits** | Auto-approve edits, ask before risky commands. |
| **Auto** | Edits go through; a reviewer model judges risky commands (the model of the **Approvals** side job in **Settings ▸ Models**). When it is unsure, or cannot be reached, you are asked. The default. |
| **YOLO** | Never ask (commands that must never run still don't). |

Whatever the mode, some things are always refused: the agent's file tools never write into
Athena's own data folder, and commands that must never run (wiping a disk, for example) do not run.

## Answering an approval

When the agent wants to run a flagged command or edit a file, a panel opens above the message box
with the command (or the file and its diff) and why it was flagged. Choose:

- **Allow once** (`Enter`): run it this time.
- **Allow for this session**: don't ask again for commands like this in this thread.
- **Always allow**: don't ask again for commands like this, in any thread. Athena asks you to
  confirm first, because this adds the pattern to your permanent allow-list.
- **Deny** (`Esc`): the agent is told no and carries on without it.

A file change shows its first lines, long ones wrapped. Under a longer one the panel says how
much that is ("Showing 8 of 71 lines"), and **Open whole change** opens the rest in place, in a
taller box that scrolls (a very long one 300 lines at a time, with **Show more**); **Show less**
folds it again.

Under the command the panel keeps to two short lines: **Agent says:** what the agent says the
command does (one sentence of its own, like "Deletes the build folder"; it is the agent's claim, so
read the command above it too), and **Flagged:** why Athena stopped it, like "recursive delete", with
"(untrusted content read)" added when the thread read a web page, an MCP tool's results or a file
outside the project earlier. A **Details** link under them opens the rest: the whole reason, every pattern a script
tripped and every source the thread read. The note is missing when the agent leaves it out
(a model may not write it); the **Flagged:** line is always there.

In **Manual** and **Plan** only **Allow once** and **Deny** are offered. When several requests wait,
the panel shows "1 of 2" and takes them in turn. You can keep typing in the message box meanwhile;
what you send is queued behind the waiting turn. A request you leave unanswered for five minutes is
denied; the time of the ones behind it starts when their turn comes.

A subagent's requests come here too, with a line that says whose they are: "Subagent 2 · Clean up the
build wants to run this". They are also in the right panel when that subagent is open there; an
answer in one place closes both. Your answer goes to that subagent. Subagents follow the thread's mode, also
when you change it while they run, and what you allow one of them for the session, or always, is
allowed for the whole thread. Right after one request replaces another the buttons wait half a
second, so that a double click answers only one. When a subagent's file change is so long that
Athena keeps only its beginning and its end, the panel says "Showing the first 8 lines";
**Show more** shows all that is kept and says that a part is left out.

**In YOLO** nothing is asked, but once the thread has read a web page, an MCP tool's results or a
file outside the project, each command or write that would have asked leaves a short note in the
conversation: **Ran after untrusted content. Read a web page**. **Details** lists what was read. When
the same note comes again in one turn it is not repeated; the line counts it ("×3").

The command, the diff, the two lines and the details can be selected. Right-click any of them for
**Copy** (what you selected, else the whole part) and **Copy all**.

When the window is not in front, Athena flashes its taskbar button and shows a Windows
notification while a thread waits for you, and shows one when a turn finishes or fails (switch
them off in **Settings ▸ General ▸ Notifications**). A turn whose subagents go on after it is not
finished yet: that notification comes when they are done. The number on the taskbar icon counts the
threads that need you ([Threads](projects-and-threads.md#threads)).

## Questions

Sometimes the agent asks you something. The panel shows the question, its choices (pick one with
its number, or tick several when it allows), and a field for your own answer. **Send** (`Enter`)
answers; **Skip** (`Esc`) answers nothing, and the agent is told so.

## Taking back an "Always allow"

**Settings ▸ Sandbox ▸ Always allowed commands** lists every pattern you allowed for good. **Revoke**
removes one; Athena asks again next time.

## The sandbox

**Settings ▸ Sandbox ▸ Run commands in a sandbox** adds a wall around the agent's commands:

- **Off** (the default): commands run as you.
- **Low**: the shell runs with a low-integrity token, so it can write only in the thread's folder,
  the scratch folders, and the folders you list under **Folders a sandboxed command may write**
  (**Allow another folder**). Under **Low** the shell is PowerShell.

**Variables the shell keeps** names environment variables that look like secrets but which your
commands need anyway. Variables that hold a key, token or password are never passed, whatever you
write there.

## Switching tools off

**Settings ▸ Tools** has a switch per toolset (web search, terminal, files, vision, skills, task
planning, memory, session search, questions, delegation). A toolset switched off is not offered to
the model and does not run, from the next turn on.
