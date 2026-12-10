# Using Athena from an editor

`athena-acp.exe` is Athena's agent without the window: a code editor starts it and talks to it
over the Agent Client Protocol (ACP). Zed and t3code can use it. It is the same agent, with the
same models, tools, memory and skills, and the same data: a thread you start in the editor shows
in Athena's sidebar, and the other way round.

Set up at least one endpoint in the Athena app first ([Providers and models](providers-and-models.md)):
the editor agent uses the app's settings and keys. Without one, the editor shows "Athena has no
model set up. Open the Athena desktop app, go to Settings ▸ Providers, add one, then start a new
thread."

`athena-acp.exe` is next to `athena.exe`: installed, in `%LOCALAPPDATA%\Programs\Athena`
(`C:\Users\<you>\AppData\Local\Programs\Athena\athena-acp.exe`); in a build of your own, in the
same `target\...\release` folder. Use `athena-acp.exe`, not `athena.exe` (the window app cannot talk to an editor).

## Zed

1. In Zed, open the command palette and run `zed: open settings file`.
2. Add Athena to `agent_servers`, with the full path to `athena-acp.exe`:

   ```jsonc
   "agent_servers": {
     "Athena": {
       "type": "custom",
       "command": "C:\\path\\to\\athena-acp.exe",
       "args": []
     }
   }
   ```
3. Open the Agent panel, then the **+** (new thread) menu: **New Athena Thread**.

In Zed's agent panel you can pick the model, the effort and the mode, answer approvals and
questions, see the agent's edits as diffs and its todo list as a plan, and stop a turn.

To start Zed's threads in another mode, add `"default_mode": "accept_edits"` (or `auto`, `manual`,
`plan`, `yolo`) beside `"command"`.

## t3code

1. In t3code: **Settings ▸ Providers**, add an **ACP Registry** provider, source **Local**.
2. Set its command to the full path of `athena-acp.exe`, with no arguments. Leave custom models
   empty: Athena lists its own models.
3. Start a thread with Athena and pick a model.

t3code has its own mode picker and answers Athena's permission requests itself.

## Good to know

- Don't send prompts to the same thread from the editor and the app at the same time: the second
  one is refused while the other runs a turn on that thread.
- To keep the editor's threads apart from the app's, give the agent its own data folder: in Zed,
  add `"env": { "ATHENA_HOME": "C:\\some\\folder" }` beside `"command"`. That folder starts empty,
  so it has no endpoint until you open the app on it too (start `athena.exe` with the same
  `ATHENA_HOME`).
- When something goes wrong: Zed's command palette, `dev: open acp logs`, shows every message
  between Zed and Athena; Athena's own log is `logs\acp.log` in the data folder. After rebuilding
  `athena-acp.exe`, restart Zed (it keeps the old process).

More detail, for developers: [docs/acp/ZED.md](../acp/ZED.md) and [docs/acp/T3CODE.md](../acp/T3CODE.md).
