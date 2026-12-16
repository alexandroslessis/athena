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
| **This thread** | Changes made by this thread's edits |
| **Working tree** | All uncommitted changes against HEAD (a git repository) |
| **Branch** | Everything this branch changed since it left the default branch |

You can view a file **Side by side** or as a **Unified view**, wrap long lines, or **Open in
editor**. In the **Working tree** and **This thread** scopes, **Revert file** puts a file back (in
**Working tree**: to HEAD, staged changes too, and a new file is deleted, which cannot be undone;
in **This thread**: to how it was before the thread's first edit). Athena asks first.

The list of files sits over the diffs. Drag the border between them up or down to give either
more room (the list keeps at least two rows, the diffs at least a few lines); Athena remembers the
height. Double-click the border to make the list as tall as its files again (seven rows at most).

A file-edit card in the conversation has **Open diff**, which opens this tab on that file.

## Files: browse the folder

**Files** (`Alt+1`) is the thread's folder as a tree (files your `.gitignore` hides are left out).
Click a file to read it with its syntax colours; pictures show as pictures. From a file you can
**Copy contents**, **Copy path** or **Open in editor**; a file with uncommitted changes offers
its diff.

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
**Open in** button and its menu show each editor's own logo, read from its installed program (kept
in `editor-icons` in the data folder; it is read again when the editor is updated); an editor
whose icon cannot be read, or that starts through a script, shows a code symbol. An
editor you chose that is no longer found stays chosen (listed as "not found", with a note under the
row); until it is back, Athena opens what **Automatic** would. Files open at their line, except in
Visual Studio, which opens the file.
