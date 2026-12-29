# Memory

Athena's agent keeps short notes that carry from one thread to the next: facts about your
machine and projects, lessons learned, and what it knows about you (your preferences, how you like
answers). It writes them with its memory tool when something is worth keeping, and you can read,
change and delete every entry.

## What it keeps

| Part | What it holds | Who sees it |
|---|---|---|
| **Memory** (`MEMORY.md`) | The agent's notes about its work and your environment | Every new thread |
| **Your profile** (`USER.md`) | What it learned about you | Every new thread |
| **Project memory** | Notes about one repository | New threads in that repository |
| **Archive** | Older or less used notes | No thread up front; matching entries are found for each message |

A change counts from the next thread you start: a thread that is already open keeps the memory it
started with.

## To add something

Tell the agent: "Remember that the build needs `--features dev`", "Remember I prefer short answers".
It saves the note and a card in the conversation says so ("Remembered: ..."). If the memory is
full, the agent is told to make room first.

## To read, change or delete

**Settings ▸ Memory** shows each part with how full it is ("1,200 / 2,200 characters (54%)"), and every
entry with **Edit** and **Delete** (and **Note** for an entry with a longer note attached).

- **Edit** opens the text; **Save** keeps it. The text is checked by the same security scan as the
  agent's own writes.
- **Delete** erases the entry for good.
- An entry marked **Blocked in prompts** looks like an attempt to steer the agent (text from a web
  page, for example); prompts carry a "[BLOCKED]" note instead of it. The line under it says what
  was found and what to change. Edit or delete it.

You can also edit the files themselves while Athena is closed: they are
`%APPDATA%\athena\memories\MEMORY.md` and `USER.md` beside it, one entry after another with a line
holding only `§` between two entries. Athena reads your changes the next time it looks at memory.

## Settings

**Settings ▸ Maintenance ▸ Memory**:

- **Agent notes** and **What it learns about you** switch each part on or off.
- **Ask before it saves** holds every memory write in **Settings ▸ Staging** for your yes.
- **Notes size**, **Profile size** and **Project memory size** set how much each may hold, in
  characters (each one is part of every prompt, so bigger costs more).

The agent's writes that follow something it read and you did not write (a web page, a file from a
cloned repository) always wait in **Staging**, whatever these settings say. What happens there when the
text changed in the meantime: [Skills](skills.md#the-curator-staging-and-review-results).
