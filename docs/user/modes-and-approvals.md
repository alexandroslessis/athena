# Modes and approvals

The agent can change files and run commands. The **mode** decides what it does on its own and what
it asks you first.

## The modes

The mode button sits at the left of the message box's footer. Click it to open **Permissions**
and pick one (or use the arrow keys while the menu is open). Each thread has its own mode. A
thread starts in **Auto**. The mode you pick holds while Athena runs; after a restart (or after
moving the thread to another project) the thread is back in **Auto**, so pick again if you want
another mode. (To start every thread in **Accept edits** instead, set `"approvals": {"mode":
"manual"}` in `desktop-config.json` in the [data folder](data-and-troubleshooting.md); `"off"`
starts them in **YOLO**.) That setting only picks the mode a thread starts in: a thread you put in
another mode follows that mode, so with `"off"` a thread in **Accept edits** or **Manual** still
asks, and one in **Auto** still has the reviewer judge risky commands.

| Mode | What it means |
|---|---|
| **Manual** | Always ask before making changes. |
| **Plan** | Create a plan before making changes. The agent reads and thinks, and may write its plan (under `.athena\plans\` in the project), but does not change your files. |
| **Accept edits** | Auto-approve edits, ask before risky commands. |
| **Auto** | Edits go through; a reviewer model judges risky commands (the model of the **Approvals** side job in **Settings ▸ Models**). When it is unsure, or cannot be reached, you are asked. The mode a thread starts in. |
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

Under the command the panel keeps to two short lines: **Agent says:** what the agent says the
command does (one sentence of its own, like "Deletes the build folder"; it is the agent's claim, so
read the command above it too), and **Flagged:** why Athena stopped it, like "recursive delete", with
"(untrusted content read)" added when the thread read a web page, an MCP tool's results or a file
outside the project earlier. A **Details** link under them opens the rest: the whole reason, every pattern a script
tripped and every source the thread read. The note is missing when the agent leaves it out
(a model may not write it); the **Flagged:** line is always there.

In **Manual** and **Plan** only **Allow once** and **Deny** are offered. When several requests wait,
the panel shows "1 of 2" and takes them in turn. You can keep typing in the message box meanwhile;
what you send is queued behind the waiting turn.

When the window is not in front, Athena flashes its taskbar button and shows a Windows
notification while a thread waits for you, and shows one when a turn finishes or fails (switch
them off in **Settings ▸ General ▸ Notifications**).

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
