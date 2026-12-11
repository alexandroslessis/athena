# Projects and threads

The sidebar on the left lists your **projects**, and under each its **threads** (conversations),
newest first. Pinned threads sit at the top under **Pinned**.

## Projects

A project is a named container with folders: usually one folder (a repository), sometimes
several, sometimes none.

**To add a project:** press **New project** (the folder icon at the top of the sidebar). Give it a
**Name**, choose an **Icon** (a glyph, **Choose picture…** for an image of your own, or
**Monogram**), and press **Add folder…** under **Folders** for each folder it covers. The first
folder is the **Primary** one: new threads start there (**Make primary** changes it). Press
**Create**.

**To change a project:** right-click its header (or use the gear on it) for **New thread**, **Copy
path**, **Edit project…**, **Rename project**, **Color** and **Remove project…**. Removing a folder
from a project, or removing the project, never deletes anything on disk.

**A project with no folder** is fine for work that is not about a folder (research, writing,
questions). Each of its threads gets its own working folder inside Athena's data folder
(`scratch\<thread>` in `%APPDATA%\athena`), where the agent's files, the terminal and the Files tab
work. Deleting such a thread deletes its scratch folder with it.

Threads whose folder no project covers are grouped by repository automatically; threads with no
folder at all sit under **No project**.

## Threads

**To start one:** `Ctrl+N`, the **New thread** button at the top of the sidebar, or the one on a
project's header when you point at it. The thread works in the project's primary folder.

**To find one:** **Filter threads** (`Ctrl+F` in the sidebar) narrows the list by title; `Ctrl+K`
searches threads, projects and actions together. A project shows its newest threads first;
**Show more** lists the rest.

**Right-click a thread** (or point at it for the quick buttons) for:

- **Rename** (also `F2`, or double-click the title above the conversation).
- **Pin** / **Unpin**: keep it at the top of the sidebar.
- **Archive**: take it out of the sidebar without deleting it. Archived threads are in **Settings ▸
  Archived threads**, where **Restore** brings one back and **Delete** removes it for good.
  **Archive idle threads** there archives threads you have not used for a number of days (pinned
  and running threads stay).
- **Move to project**: put it in another project (dragging it onto the project works too).
- **Copy thread ID**.
- **Delete…**: removes the conversation for good, after a question. It cannot be undone.

The menu at the thread's title (above the conversation) has **Rename thread**, **Pin thread**,
**Branch from latest reply**, **Export as Markdown…**, **Export as HTML…**, **Copy thread ID** and
**Archive thread**. **Settings ▸ Data ▸ Export all…** saves every thread as Markdown.

## Inside a thread

- **Retry:** point at one of your messages and press its **Retry** button to run it again. If
  later turns would be lost, Athena says so first ("Retry from here also deletes the 2 later turns
  after this message.") and waits for **Retry anyway**. Files the agent changed stay as they are:
  Retry does not undo them.
- **Branch from here:** the button under a reply starts a new thread with the conversation up to
  that reply. The original stays as it was.
- **Copy message:** the button beside a message, or right-click it.
- **The message navigator:** with two or more of your messages and room on the left of the text,
  a thin column of marks shows one mark per message you wrote. Point at a mark to see that turn,
  click to jump to it.
- **Thread details:** the first button of the title bar (**Toggle thread details**) shows a card
  with the thread's folder, branch, model, how full the context is, and **Open in** to open the
  folder in your editor (`Ctrl+O`). The arrow beside it lists every editor found on this PC and
  File Explorer, to open the folder in another one this once (see
  [Your editor](panes.md#your-editor)).

## Project instructions

If the project's folder has a file of instructions for agents, the agent reads it at the start of
each thread: the first one found of **.athena.md** or **ATHENA.md**, else `AGENTS.md`, else
`CLAUDE.md`, else `.cursorrules`. `/init` in the message box asks the agent to write or update an
`AGENTS.md` from a scan of the repository.
