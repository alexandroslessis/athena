# Importing threads

Athena can copy your threads from another app: **Hermes Agent**, **hermes-rs** (its Rust port), or
**OpenCode**. The other app's files are only read, never changed.

## How to import

1. Open **Settings ▸ General** and press **Import…** in the **Import threads** row.
2. Choose the app. Athena looks in the usual places and offers what it finds with **Use**:

   | App | What Athena looks for |
   |---|---|
   | Hermes Agent | `state.db` in `%LOCALAPPDATA%\hermes` or `%USERPROFILE%\.hermes` (or the folder `HERMES_HOME` names), and in each folder under its `profiles` |
   | hermes-rs | `sessions.db` in `%APPDATA%\hermes-rs` (or `hermes-rs-dev`) |
   | OpenCode | `opencode.db` (and `opencode-<channel>.db`) in `%USERPROFILE%\.local\share\opencode` (or `opencode` in the folder `XDG_DATA_HOME` names); without a database, the `storage` folder there |

   If yours is somewhere else, press **Choose a file…** or **Choose a folder…** and pick it.
3. Athena lists the threads it found, newest first, each with its title, date, number of messages
   and the folder it ran in. All are ticked except those marked **Imported** (already here),
   **Archived** or **Subagent**. Tick or untick rows; **Select all** ticks all that are not here
   yet, or none when those are ticked. Threads with no messages are left out. If the database is of
   a version that lacks something Athena reads (model names, for example), a line under the list
   says what.
4. Press **Import N threads**. A bar shows how far it is. **Cancel import** stops after the thread
   it is on; the threads already imported stay, whole. **Hide** closes the card while it goes on:
   the **Import threads** row says how far it is, and **Show** brings the card back.
5. At the end the card says how many came in, which ones could not be read and why, and how many
   messages or parts of them were left out.

If a database cannot be read while the other app is running, close that app and try again. A very
large database takes a while to open: Athena copies it first, and needs that much free disk space.

## OpenCode

OpenCode changes how it keeps its threads between versions. Athena reads:

- the database of OpenCode 1 and of OpenCode 2;
- the `storage` folder of JSON files that older versions wrote;
- one thread from a file OpenCode exports. This is the way in when a newer OpenCode keeps its
  threads in a way Athena cannot read yet. In a terminal, run `opencode export <id> > thread.json`
  (in OpenCode 2, `opencode session export <id> > thread.json`), then pick that file with
  **Choose a file…**. Run it in Command Prompt or PowerShell 7: Windows PowerShell 5.1 garbles
  accented letters that go through `>`.

Parts of a thread that Athena does not know are left out, and the card says how many. What OpenCode
had compacted stays in the thread for you, and the model gets OpenCode's summary in its place. What
you had undone in OpenCode is left out. A picture that OpenCode 2 keeps outside its database is
named in the text. A thread of more than 500 MB is not imported.

## What you get

- Each thread is under **No project**, with its title, its dates and the name of the model it
  used. **Move to project** puts it into a project. The folder it ran in is said in a line at the
  top of the thread (the model does not see that line); the agent does not work there until you
  move the thread to a project with that folder.
- Messages keep their text, thinking, tool calls and results. A tool Athena does not have is shown
  as a plain card. A picture stored inside a message stays; an attached file that is still there is
  referred to by its full path, and one that is gone is named in the text.
- Messages that Hermes Agent had compressed away are not imported; its summary of them goes to
  the model.
- You can carry on with an imported thread. It gets Athena's instructions and tools, not the old
  app's. If your endpoint does not offer its old model, pick a model under the message box.
- An imported thread is treated as one that has read text from outside: risky commands ask you
  first, and what the background review would remember from it waits for your approval.

## Importing again

Nothing is updated on its own. A thread that is already here is listed unticked, and **Select all**
leaves it so. Ticking it yourself makes a second copy; a line under the list says so. A thread you deleted can be imported again.
