# Diff, files and terminal

The right panel (`Ctrl+Alt+B`, or its button in the title bar) shows the thread's folder three
ways: **Diff**, **Files** and **Terminal**. The **+** at the end of its tab strip ("Open a
surface") opens any of them. Drag the panel's edge to make it wider; Athena remembers the size.

## Diff: what changed

**Diff** (`Alt+0`) lists the changed files, with how many lines each gained and lost; click one to
see its changes. **Diff scope** at the top chooses what counts:

| Scope | Shows |
|---|---|
| **This turn** | Changes since the latest turn began |
| **Working tree** | All uncommitted changes against HEAD (a git repository) |
| **Branch** | Everything this branch changed since it left the default branch |

You can view a file **Side by side** or as a **Unified view**, wrap long lines, or **Open in
editor**. In the **Working tree** scope, **Revert file** puts a file back to HEAD, staged changes
too (a new file is deleted, which cannot be undone). Athena asks first.

The list of files sits over the diffs. Drag the border between them up or down to give either
more room (the list keeps at least two rows, the diffs at least a few lines); Athena remembers the
height. Double-click the border to make the list as tall as its files again (seven rows at most).

A file-edit card in the conversation has **Open diff**, which opens this tab on that file.

## Files: browse the folder

**Files** (`Alt+1`) is the thread's folder as a tree. Click a file to read it with its syntax
colours; pictures show as pictures. From a file you can **Copy contents**, **Copy path** or
**Open in editor**; a file with uncommitted changes offers its diff. What your `.gitignore` hides
(`target`, `node_modules`...) is still listed, dimmed.

**Hidden files.** Files and folders whose name starts with a dot (`.github`, `.env`,
`.ruff_cache`) are left out of the tree. The eye button in the tab's toolbar, **Show hidden
files**, brings them back (and hides them again); Athena remembers your choice. A file you open by
a link or **Go to file** is always shown in the tree, with the folders above it.

**The right-click menu.** Right-click a file or folder, or the empty part of the list (the
project's own folder):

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
- **Reveal in File Explorer**, **Open in terminal** (a new terminal in the Terminal tab, in that
  folder), **Open in editor** (files), **Copy path** (the full path) and **Copy relative path**.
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
thread's folder only: a link or junction in it is never followed (it is shown, and refused for
these changes), and credentials (`.env`, keys) and the `.git` folder are not touched. There is no
undo besides the Recycle Bin.

**Go to file** (`Ctrl+Shift+N`, `Ctrl+E` or `Ctrl+P`) finds a file by name: type part of the name,
`Enter` opens it.

A file path in the conversation is a link: clicking it opens the file here, at the line it names.

## Terminal

The terminal is a real shell (PowerShell 7 if you have it, else Windows PowerShell) in the
thread's folder. It is yours, not the agent's: the agent runs its commands with its own tool, and
they show as cards in the conversation.

- **The drawer** at the bottom (`` Ctrl+` ``, `Alt+F12` or `Ctrl+J`) and the **Terminal** tab of the
  right panel each have their own terminals, one set per thread.
- `Ctrl+Shift+T` opens another terminal, `Ctrl+Shift+W` closes one. Closing the tab leaves its
  shells running; the **+** brings them back.
- Copy with `Ctrl+Shift+C` (or `Ctrl+C` with text selected), paste with `Ctrl+V`.
- When Athena closes, it ends the shells and everything they started.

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
