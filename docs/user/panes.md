# Diff and files

The right panel (`Ctrl+Alt+B`, or its button in the title bar) shows the thread's folder two
ways: **Diff** (its changes) and **Files** (its tree), the two tabs at its top. In a project with
more than one folder, each can show another of its folders. A thread that has had a subagent has a third, **Subagents**
([Subagents](projects-and-threads.md#subagents)). Drag the panel's edge to make it wider;
Athena remembers the size. In a window too narrow for it beside the conversation, it opens over the
conversation; the same button or key closes it. A window you make narrow shows the conversation: the
panel is beside it again when there is room.

## Diff: what changed

**Diff** (`Alt+0`) lists the changed files, with how many lines each gained and lost; the button with
the folder tree groups them by folder. Click a file to see its changes in the list's place; the arrow
beside its name goes back to the list. **Diff scope** over the list chooses what counts:

| Scope | Shows |
|---|---|
| **This turn** | Changes since the latest turn began |
| **Working tree** | All uncommitted changes against HEAD (a git repository) |
| **Branch** | Everything this branch changed since it left the default branch |

A file's changes are shown **Inline**; **Side by side** puts the old lines left and the new ones right.
The other buttons wrap long lines and **Open in editor**. In the **Working tree** scope, **Discard
changes** puts a file back to HEAD, staged changes too (a new file is deleted, which cannot be undone).
Athena asks first.

**A project with more than one folder.** The **Diff** tab then has an arrow beside it, with the same list of
folders as the **Files** tab's: pick one to see what changed in it. It starts at the folder the agent works
in. Each thread keeps its own choice, and the two tabs can show different folders. For the agent's folder
the list is of its whole git repository; for another one, of what changed inside that folder.

A file-edit card in the conversation has **Open diff**, which opens this tab on that file.

## Files: browse the folder

**Files** (`Alt+1`) is a folder as a tree. Click a file to read it with its syntax
colours; pictures show as pictures. From a file you can **Copy contents**, **Copy path** or
**Open in editor**; a file with uncommitted changes offers its diff.

In a git repository the tree marks what is not committed as the **Diff** tab does: a new or changed
file has its letter in its colour (**A** added, **M** modified, **R** renamed), and a folder that
holds a change has a dot.

**A project with more than one folder.** The **Files** tab then has an arrow beside it: it lists
the project's folders, the primary one first and the one shown ticked (two folders of the same
name show their paths). Pick one to see its tree. Everything in the tab is about the folder shown:
the tree, **Go to file**, the file view, **New file**, **Rename**, **Delete** and the rest of the
menu, **Reveal in File Explorer** and **Open in editor**. Each thread keeps its own choice, starting
at the primary folder; a folder taken out of the project goes back to the primary one. A thread
that works somewhere else (a worktree, a folder inside the project's, a folder of its own) has that
folder last in the list, "(the agent's folder)", and starts there. A file link
in the conversation opens in the folder that holds the file and switches the tree there. This only
changes what you look at: the agent still works in the thread's own folder, and the **Diff** tab
has a choice of its own. **Mention in the message** writes the full path for a file of
another folder; it is greyed out for a file the agent cannot be given (one above the folder it works
in).

**Hidden and ignored files.** Files and folders whose name starts with a dot (`.github`, `.env`,
`.ruff_cache`) are left out of the tree, and so is what your `.gitignore` hides (`target`,
`node_modules`...). The eye button in the tab's toolbar, **Show hidden and ignored files**, brings
them back (the ignored ones dimmed) and hides them again; Athena remembers your choice. A file that
git tracks is not ignored, even when a `.gitignore` pattern matches it (one added with
`git add -f`): it and the folders that lead to it are listed like any other, and the rest of such a
folder stays hidden. A file you open by a link or **Go to file**, or that the agent opens, is always
shown in the tree, with the folders above it. `@` in the message box finds dot-files and ignored
files too.

**The right-click menu.** Right-click a file or folder, or the empty part of the list (the
folder shown):

- **New file** and **New folder** add a row at the top of the folder where you type the name;
  `Enter` makes it, `Esc` (or a click elsewhere) drops it. A name that is taken, has a character
  Windows does not allow (`\ / : * ? " < > |`), or is a reserved one (`CON`, `NUL`...) is refused
  with a message.
- **Rename** (`F2`) turns the name into a field, the part before the extension selected.
- **Cut**, **Copy** and **Paste**, and **Duplicate**. A cut entry is dimmed until you paste it;
  pasting a copy where the name is taken makes `name copy`, `name copy 2`... and never overwrites;
  a move to a name that is taken is refused. These use the tree's own clipboard, not Windows's:
  Explorer cannot paste what you copy here.
- **Delete** (`Delete`) asks first, and moves the file or folder to the **Recycle Bin**, where you
  can put it back.
- **Reveal in File Explorer**, **Open in editor** (files), **Copy path** (the full path) and
  **Copy relative path**.
- **Open in default app** (`Ctrl+Shift+Enter` on the selected row) opens the file with the app
  Windows uses for it, as a double click in Explorer would; a folder opens in Explorer. A program
  or script (`.exe`, `.bat`...) does what Windows associates with it, which for many of them means
  it **runs**, so choose it only for files you trust. (A `.ps1` usually opens in an editor.) A
  shortcut (`.lnk`, `.url`) opens what it points to, which can be outside the project or a web
  page.
- **Mention in the message** puts an `@file:` or `@folder:` reference for it in the message box.
- **Collapse all** closes every folder.

Entries that your `.gitignore` hides get fewer items: nothing is made in them, cut, copied or
mentioned, but they can be revealed, renamed and deleted. Everything here works inside the
folder shown only (to copy between two of the project's folders, use Explorer): a link or junction
in it is never followed (it is shown, and refused for
these changes), and credentials (`.env`, keys) and the `.git` folder are not touched. There is no
undo besides the Recycle Bin.

**Go to file** (`Ctrl+Shift+N`, `Ctrl+E` or `Ctrl+P`) finds a file by name: type part of the name,
`Enter` opens it.

A file path in the conversation is a link: clicking it opens the file here, at the line it names.
A skill's chip opens the skill's text here too ([Skills](skills.md#using-a-skill)).

## Your editor

**Open in editor** (here, and `Ctrl+O` for the thread's folder) starts the editor chosen in
**Settings ▸ General ▸ Editor**. The list there holds **Automatic** (the first editor found, named
in brackets, else the program Windows opens the file with), every editor Athena finds on this PC
(Zed, VS Code, Cursor, Windsurf, VS Code Insiders, VSCodium, Sublime Text, Notepad++, IntelliJ IDEA,
PyCharm, WebStorm, RustRover, CLion, GoLand, Rider, PhpStorm, Visual Studio), **System default**,
and **Custom command** (a program and its arguments; `{file}` and `{line}` are filled in, for
example `code -g {file}:{line}`). Athena finds editors where their installers put them, on the
`PATH` and in the registry, and looks again when you open Settings or the **Open in** menu. The
**Open in** button and its menu show each editor's logo, the same in both (Zed, VS Code, VS Code
Insiders, VSCodium, Cursor, the JetBrains IDEs and File Explorer); Windsurf, Sublime Text,
Notepad++, Visual Studio and a custom command show a symbol instead. An
editor you chose that is no longer found stays chosen (listed as "not found", with a note under the
row); until it is back, Athena opens what **Automatic** would. Files open at their line, except in
Visual Studio, which opens the file.
