# Data, backup and troubleshooting

## Where your data is

Everything Athena keeps is in one folder, its **data folder**: `%APPDATA%\athena` (type that into
Explorer's address bar to go there, or use **Settings ▸ Data ▸ Open folder**). To use another
folder, set the environment variable `ATHENA_HOME` to it before starting Athena. With
`ATHENA_HOME` set, Athena does not look for other tools' skills in your home folder
([Skill folders](skills.md#skill-folders)); set `ATHENA_SKILLS_HOME` to the folder that holds
`.claude`, `.agents` and `.codex` (usually `%USERPROFILE%`) to have them again. The same holds for
[agents from other folders](skills.md#agents-from-other-folders): `ATHENA_AGENTS_HOME` is the folder
that holds `.claude`, `.config` and `.agents`.

| What | Where in the data folder |
|---|---|
| Threads and their messages | `sessions.db` |
| Endpoints, default model, side-job models | `config.json` |
| What each endpoint was last called (for one you removed) | `endpoint-names.json` |
| The other settings | `desktop-config.json` |
| Window, panels, theme, text size, drafts, the open tabs | `native-ui.json` |
| The Python environment you picked per project, and the ones you added | `python-envs.json` |
| Your skills | `skills\` |
| Memory | `memory.db`, and `memories\MEMORY.md`, `memories\USER.md` |
| Your theme files | `themes\` |
| Working folders of threads without a project folder | `scratch\` |
| Copies of files from before the agent changed them, and the list of what it changed per thread | `checkpoints\` |
| Messages taken out of a thread by **Retry** or an edited message, for the moment until the new one is stored | `cuts\` |
| Which turns you stopped, so that their **Retry** stays in sight after a restart | `stopped-turns.json` |
| What each subagent did and its whole conversation, per thread, the models and agents it could be given, and whether it is given titles and runs its subagents in the background | `subagents\` |
| The agent each thread was started with | `thread-agents\` |
| The background commands of each thread: the newest output and how each ended | `processes\` |
| What background work came to, until the agent has been told | `background\` |
| Attached pictures and files | `images\`, `uploads\` |
| Writes waiting for your yes | `staging\` |
| The editor agent's log | `logs\acp.log` |

Your API keys are not in the folder: they are in **Windows Credential Manager** (Control Panel ▸
Credential Manager ▸ Windows Credentials), one entry per endpoint under the name `athena`.

Each project's own files (`AGENTS.md`, `.agents\skills\`, plans under `.athena\plans\`) stay in the
project's folder.

## Backup

Close Athena (and any editor using `athena-acp.exe`), then copy the whole data folder. To restore,
put the copy back in the same place while Athena is closed. Keys are not in the copy: after
restoring on another computer, enter them again in **Settings ▸ Providers ▸ Edit**.

## Starting over

To see Athena as on its first start without losing anything: close it, rename the data folder
(for example to `athena-old`), and start Athena again. It makes a new, empty folder and shows the
welcome page. Rename the folders back to return to your old data.

To forget the API keys, remove each endpoint in **Settings ▸ Providers** (**Remove** deletes its
key too), or delete the `athena` entries in Credential Manager.

## When something goes wrong

**"Athena is already open."** Only one Athena window can use a data folder. Switch to the open
window; if none is visible, end `athena.exe` in Task Manager and start again.

**A message fails with "Could not send the message" and "No provider is configured".** Athena has
no endpoint yet (you pressed **Start without a model**, or removed the last one). Add one in
**Settings ▸ Providers**.

**"Test connection" fails.**
- Is the server running? Ollama runs in the background once installed; in LM Studio, start the
  local server; for llama.cpp, start `llama-server`.
- Check the port in the **Base URL** against the one the server prints.
- For a hosted service, check the key (press **Edit**, type it again).
- For a server on another computer that needs no key, type any text as the key: without a key,
  Athena does not ask a remote server for its models.

**The model I just downloaded is not in the picker.** The list is read again every ten minutes.
To read it now, open the endpoint with **Edit** and press **Save changes**.

**Pictures I attach are not seen by the model.** Your server may not say that the model sees
pictures: choose the model under **Settings ▸ Models ▸ Image input ▸ Another model takes
images**. See [Providers and models](providers-and-models.md#images-and-vision).

**Threads get cut short or compressed early (or too late).** Set the model's window under
**Settings ▸ Models ▸ Context window** to the size the model really has, or the endpoint's
**Context window** (**Settings ▸ Providers ▸ Edit**) for all its models. See
[Providers and models](providers-and-models.md#context-window-per-model).

**The context says "over the window", or two token numbers do not match.** The card's
**Context** is the last request's prompt against the window; the tooltip of the time under a reply
adds up all the turn's requests (`6.3M sent in total over 37 requests`), so it is always larger. "Over the
window" means the last prompt was bigger than the window Athena has for the model: the window is
too small (set it as above), or the thread was not summarized yet. A daily request limit never
changes a model's window.

**The agent stops because of a daily limit.** The **Usage** page shows each provider's requests
today. Raise or clear the endpoint's **Daily request limit**, or add a **Fallback** in **Settings ▸
Models**.

**A memory entry is marked "Blocked in prompts".** It matched a pattern of text that tries to
steer the agent. Read it in **Settings ▸ Memory**, then edit or delete it.

**A theme file does not show in the list.** It is not a Zed theme file Athena can read. Check
that it is valid JSON with a `themes` list.

## Logs

The app writes its warnings and errors to its error output. To keep them, start it from
PowerShell and send that output to a file:

```powershell
& "C:\path\to\athena.exe" 2> "$env:TEMP\athena-log.txt"
```

The editor agent writes `logs\acp.log` in the data folder.

When you report a problem, say what you did, what you expected and what happened, and attach the
log. Read it first for anything private before you share it.
