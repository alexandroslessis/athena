# Getting started

Athena is a desktop app for working with an AI agent on your own computer. The agent reads and
edits files in a folder you choose, runs commands, searches the web and remembers what it learns.
The model it thinks with runs wherever you point it: a server on your machine (Ollama, LM Studio,
llama.cpp) or a hosted one (OpenRouter, or any OpenAI-compatible service).

## Install

Athena runs on Windows 10 and 11 (64-bit). The installer arrives with version 0.5; until then,
build it from source as the [README](../../README.md#install) explains. You get `athena.exe` (the
app) and `athena-acp.exe` (the agent for code editors, see [Using Athena from an editor](editors.md)).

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
   project when you point at it).
2. Type what you want in the message box ("Ask anything. @ files, / commands") and press `Enter`.
   - `@` mentions a file or folder of the project, so the agent reads it.
   - `/` lists commands (`/plan`, `/review`, `/init`, `/learn`, `/status` ...) and your skills.
   - The paperclip (**Attach files or images**), pasting, or dropping a file anywhere on the
     thread attaches it.
3. The answer streams in. What the agent does shows as cards in the conversation: the commands it
   ran with their output, the files it changed with their diff. Click a card to open it.
4. When the agent wants to run something risky, or has a question, a panel opens above the message
   box. See [Modes and approvals](modes-and-approvals.md).
5. While it works you can type the next message: `Enter` queues it for after the turn, and
   `Ctrl+Enter` sends it into the running turn at once. The square button (**Stop generating**)
   stops the turn.

## Find your way around

- **Left:** the sidebar with your projects and their threads ([Projects and threads](projects-and-threads.md)).
- **Middle:** the conversation and the message box.
- **Right:** the right panel (`Ctrl+Alt+B`) with the **Diff**, **Files** and **Terminal** tabs, and a
  terminal drawer at the bottom (`` Ctrl+` ``) ([Diff, files and terminal](panes.md)).
- **Settings:** `Ctrl+Alt+S` or `Ctrl+,`, or the gear at the bottom of the sidebar ([Settings](settings.md)).
- **Everything else:** `Ctrl+K` opens the command palette; [Keyboard shortcuts](shortcuts.md) has
  the full list.
