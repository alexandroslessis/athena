# Getting started

Athena is a desktop app for working with an AI agent on your own computer. The agent reads and
edits files in a folder you choose, runs commands, searches the web and remembers what it learns.
The model it thinks with runs wherever you point it: a server on your machine (Ollama, LM Studio,
llama.cpp) or a hosted one (OpenRouter, or any OpenAI-compatible service).

## Install

Athena runs on Windows 10 and 11 (64-bit). Run the installer, `Athena_<version>_x64-setup.exe` (from
version 0.5 on): it installs for your Windows user only, with no administrator prompt, into
`%LOCALAPPDATA%\Programs\Athena`, and adds **Athena** to the Start menu (tick **Desktop shortcut**
on its components page for one on the desktop too). Windows may say the publisher is unknown (the
installer is not signed): **More info** > **Run anyway**. A newer installer updates Athena in
place; **Settings > Apps > Installed apps > Athena > Uninstall** removes it. Neither touches your
threads and settings (`%APPDATA%\athena`). Or build it from source as the
[README](../../README.md#install) explains.

### Updating

Athena never looks for updates by itself: no check at start, no timer. When you want to know,
open **Settings > About > Updates** and press **Check for updates**. It asks GitHub, once, for the
latest release of Athena's own repository (nothing about you is sent). The row then says either
**Athena is up to date** or **<version> is available**, with that release's notes.

- **Download** fetches the installer into `%APPDATA%\athena\updates`, with a progress bar, and
  checks it against the SHA-256 file published with the release. If the two do not match the
  download is deleted, and so is anything left of a download that failed. The check shows the file
  is the one the release published; it does not show who built it (the installers are not signed).
- **Install and restart** asks once more, then starts the installer and closes Athena. The
  installer waits for Athena to exit, installs over the same folder, skips its questions and ends on
  a last page with **Start Athena** ticked. Your threads, settings and keys are not touched. Anything
  a thread is running when you press it stops, so wait for the turns you care about.
- You can close Settings while a download runs; it goes on. A downloaded installer stays in
  `updates` until the next download replaces it; **Check for updates** again offers **Download**
  if you restart Athena first.

You get `athena.exe` (the app) and `athena-acp.exe` (the agent for code editors, see
[Using Athena from an editor](editors.md)).

## The first start

The first time Athena opens it shows **Welcome to Athena**: "Connect the model your agent runs on,
then add a folder to work in." It has two parts.

1. **Model.** Press **Add endpoint** and fill in the server your model runs on: a **Name**, the
   **Base URL**, a **Default model**, and an **API key** if the server needs one. Press **Test
   connection** to check it, then **Add endpoint**. The details are in
   [Providers and models](providers-and-models.md).
2. **Projects.** Press **Add folder** and pick the folder you want the agent to work in (a code
   repository, a documents folder). You can add more later.
3. Press **Start**. **Start without a model** skips the page; you can add an endpoint later in
   **Settings ▸ Providers**.

The page is shown once. If you later have no project at all, the main area says "Add a project, or
start without one." with **Add project** and **Start without a project**.

## Your first thread

A thread is one conversation with the agent, in one folder.

1. Press `Ctrl+N` (or the **New thread** button at the top of the sidebar, or the one beside a
   project when you point at it). Under the message box are the project and the branch the thread
   will work in; click either to change it.
2. Type what you want in the message box ("Ask anything. @ files, / commands") and press `Enter`.
   - `@` mentions a file or folder of the project, so the agent reads it. Type `@` and a part of
     a name to search, or `@src/` to walk into a folder (`Tab` goes into the highlighted one). It
     searches every folder of the thread's project: with more than one, each result says which
     folder it is in, and a file of another folder than the thread's own is mentioned by its full
     path. Files that `.gitignore` leaves out are found too, after the others. The heavy folders
     (`node_modules`, `target`, `.venv`, `dist`, `build` and the like) are not searched, but
     typing their name offers them and a path into them (`@node_modules/react/`) lists what is
     there. `.git` is never listed. Only the project's folders are searched: `..`, a path of
     another folder and a link that leads out are not followed.
   - `/` lists the **Commands** (`/plan`, `/review`, `/init`, `/learn`, `/status`, `/compact`
     ...), then your **Skills**, those used last first; type more to search both. Later in the
     message it lists the skills.
   - The paperclip (**Attach files**), pasting, or dropping a file anywhere on the
     thread attaches it.
3. The answer streams in. What the agent does shows as cards in the conversation: the commands it
   ran with their output, the files it changed with their diff. Click a card to open it (an open
   card names a command's folder only when it is not the thread's). A command
   (or script) that is still running opens by itself on its output as it prints, the last twelve
   lines with a scroll inside; the list follows the end until you scroll up in it, and the card
   closes again when the command ends, unless you opened it. Click it while it runs to close it.
   A command that goes on in the background stays on one line until you click it.
4. When the agent wants to run something risky, or has a question, a panel opens above the message
   box. See [Modes and approvals](modes-and-approvals.md).
5. While it works you can type the next message: `Enter` queues it for after the turn, and
   `Ctrl+Enter` sends it into the running turn at once. The red square button (**Stop generating**)
   stops the turn.
   A queued message waits above the message box, with **Steer**, **Send now**, **Edit** and
   **Remove from queue** under it. It shows two lines, then an ellipsis; click it to read all of it, and
   click again to fold it. **Remove from queue** takes it out at once; **Undo** on the notice at the bottom right puts
   it back.
   **Steer** on sends the message into the running turn at the agent's next step, without
   stopping it (off, the message waits for the turn to end), while **Send now** stops the turn
   and runs the message at once. Order is kept: only the first queued message can go in early.
   **Steer queued messages by default** in **Settings ▸ General** sets how the switch starts.
   **Stop** also holds the queue back: what is queued stays there until you send or queue
   another message, or press **Send now** on one. A line above the queue says that it waits.
   If a queued message is sent while you are editing it, it goes as it was, and your edit stays in
   the message box as a new message.

## Find your way around

- **Left:** the sidebar with your projects and their threads ([Projects and threads](projects-and-threads.md)).
- **Middle:** the conversation and the message box.
- **Right:** the right panel (`Ctrl+Alt+B`) with the **Diff** and **Files** tabs
  ([Diff and files](panes.md)), and **Subagents** once the thread has had one.
- **Settings:** `Ctrl+Alt+S` or `Ctrl+,`, or the gear at the top right of the window, with the **Usage** button beside it ([Settings](settings.md)).
- **Everything else:** `Ctrl+K` opens the command palette; [Keyboard shortcuts](shortcuts.md) has
  the full list.
