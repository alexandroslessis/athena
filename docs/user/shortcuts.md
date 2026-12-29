# Keyboard shortcuts

Athena's default keys follow the JetBrains keymap (as Zed ships it) where JetBrains has the
action, and t3code's keys where it does not. Where a command has several keys, the first is the
one the app shows in tooltips and in **Settings ▸ Keybindings**; the others work too.

The same list is always in the app: **Settings ▸ Keybindings**, and **Show all actions**
(`Ctrl+Shift+A`) lists every command with its key. The keys cannot be changed yet.

## Everywhere

| Command | Key | Also |
|---|---|---|
| Open command palette | `Ctrl+K` | |
| Show all actions | `Ctrl+Shift+A` | `Ctrl+Shift+P` |
| New thread | `Ctrl+N` | |
| Toggle sidebar | `Ctrl+B` | |
| Toggle right panel | `Ctrl+Alt+B` | |
| Go to file | `Ctrl+Shift+N` | `Ctrl+E`, `Ctrl+P` |
| Cycle theme | `Ctrl+Alt+Shift+A` | |
| Focus next region | `F6` | |
| Focus previous region | `Shift+F6` | |
| Open settings | `Ctrl+Alt+S` | `Ctrl+,` |
| Show project files | `Alt+1` | `Ctrl+Shift+E` |
| Show changes | `Alt+0` | `Ctrl+Shift+G` |
| Toggle thread details | Not bound | |
| Open in editor | `Ctrl+O` | |
| Increase text size | `Ctrl+=` | `Ctrl++` |
| Decrease text size | `Ctrl+-` | |
| Reset text size | `Ctrl+0` | |
| Find in thread | `Ctrl+F` | |
| Next tab | `Ctrl+Tab` | |
| Previous tab | `Ctrl+Shift+Tab` | |
| Close tab | `Ctrl+W` | |
| Reopen closed tab | `Ctrl+Shift+T` | |
| Show subagents | Not bound | |
| Go to next thread that needs you | `F8` | |

The command palette (`Ctrl+K`) finds threads, projects and actions by name: type the start of a word
in it, a part of it, or its letters close together (`tgl` finds **Toggle sidebar**). Actions are also
found by other words (`dark` or `light` finds **Cycle theme**, `preferences` finds **Open settings**).
Before you type, **New thread in** *project* is first and your five newest threads stand under it.
From two letters on it also searches what was said in your threads, a moment after you stop
typing: the heading **In threads** lists each thread with such a message, with the line found, and
picking one opens the thread at that message (archived threads are not searched).
`Up` and `Down` move, `Enter` runs, `Esc` closes, as the line at the bottom says. **Show project files**
and **Show changes** open the right panel on the Files or the Diff tab; pressed again while that
tab shows, they close it. **Show subagents** does the same for the Subagents tab, and is listed in a
thread that has had a subagent. `Ctrl+F` finds in the part of the window you are in: in the sidebar it
filters the threads, in **Settings** it searches the settings,
anywhere else it finds in the open thread.

## Tabs

With **Settings ▸ General ▸ Show threads as tabs** on (it is off at first). With tabs off these
keys do nothing.

| Key | What it does |
|---|---|
| `Ctrl+Tab` | The tab you were on before. Hold `Ctrl` and press `Tab` again to go further back |
| `Ctrl+Shift+Tab` | The same, starting from the tab you looked at least recently |
| `Ctrl+W` | Close the tab (not a pinned one); the thread stays in the sidebar |
| `Ctrl+Shift+T` | Reopen the tab you closed last, where it was |
| `Alt+2` to `Alt+9` | The second to the ninth tab |

`Alt+1` stays **Show project files**, so the first tab has no `Alt` key.

## Finding in a thread

With the find bar open (`Ctrl+F`):

| Key | What it does |
|---|---|
| `Enter`, `F3` | The next match |
| `Shift+Enter`, `Shift+F3` | The previous match |
| `Esc` | Close the find bar (the thread stays where you are) |

## In the message box

| Key | What it does |
|---|---|
| `Enter` | Send the message (while the agent works: queue it) |
| `Shift+Enter` | A new line |
| `Ctrl+Enter` | While the agent works: send the message into the running turn now |
| `@` | Mention a file or folder |
| `/` | Commands and skills at the start of a message; skills anywhere else in it |

In a sent message you are [editing](projects-and-threads.md#edit-a-sent-message), the same keys work; `Enter`
restarts the thread from that message, and `Esc` cancels the edit.

## When the agent asks

With an approval or a question showing above the message box:

| Key | Approval | Question |
|---|---|---|
| `Enter` | Allow once (or the highlighted choice) | Send the typed answer, or pick the highlighted choice |
| `Esc` | Deny | Skip |
| `1`, `2`, ... | The choice with that number, in the order shown | Pick that choice |
| `Up`, `Down` | Move between the buttons | Move between the choices |
| `Tab` | Next button | Go to the answer field |
| `Space` | | Pick or tick the highlighted choice |

## In the sidebar

With the sidebar focused (click it, or `F6` until it is):

| Key | What it does |
|---|---|
| `Up`, `Down`, `Home`, `End` | Move between rows |
| `Enter` | Open the thread, or open or close the project |
| `Right`, `Left` | Open or close a project |
| `F2` | Rename |
| `Delete` | Delete the thread, or remove the project (both ask first) |
| `Ctrl+F` | Filter threads |
| `Esc` | Leave the filter, a rename or a question |

## Elsewhere

- **Files tab:** arrow keys, `Home` and `End` move in the tree; `Right` and `Left` open and close
  a folder; `Enter` or `Space` opens a file; `Ctrl+Shift+Enter` opens the selected
  row in its default app; `F2` renames the selected row, `Delete` asks to move it
  to the Recycle Bin; `Esc` leaves a name you are typing or the question.
- **Go to file** and the **command palette:** `Up` and `Down` (or `Ctrl+N` and `Ctrl+P`) move,
  `Enter` opens, `Esc` closes.
- **Settings:** `Ctrl+F` searches every page, `Esc` closes the settings.
- **The thread's title**, while you rename it: `Esc` keeps the old title.
- **The thread details card**, open over the conversation of a narrow window: `Esc` closes it.
- **The permission menu** in the message box: the arrow keys move between the modes.
