# Settings

Open the settings with `Ctrl+Alt+S` (or `Ctrl+,`), the gear at the top right of the window, or
`/settings` in the message box. They open over the window; `Esc` closes them. The search box
(`Ctrl+F`) finds a setting on any page. Changes are saved as you make them; a note under a setting
says when it takes effect ("Applies from the next turn").

## Looks

**Settings ▸ Appearance**:

- **Colour mode:** **System** (the default) follows Windows' light or dark setting: **Delta** when
  Windows is dark, **Default Light** when it is light. **Light** always uses Default Light and
  **Dark** always uses Delta. Delta has no light version, so a light Windows keeps Default Light.
  A theme you picked yourself stays picked.
- **Theme:** any theme Athena knows: its own **Default Light** and **Default Dark**, the bundled
  **Delta** (dark), **One** (One Dark, One Light) and **Ayu** (Ayu Dark, Ayu Light, Ayu Mirage),
  and your own. A theme file of yours named "Delta" replaces the bundled one.
  `Ctrl+Alt+Shift+A` (**Cycle theme**) steps through them.
- **Your themes folder:** Athena reads Zed theme files (`.json`) from `%APPDATA%\athena\themes`.
  **Open folder** opens it; drop a theme file in and it shows in the list, and Athena re-reads a
  file when it changes. A file that cannot be read is skipped. A theme whose `text.muted` is the
  same colour as its `text` gets its `icon.muted` colour for secondary text instead.
- **Interface text**, **Conversation text** and **Code text:** the size of each kind of text in
  pixels, set with **-** and **+** and applied at once. **Interface text** (14 px by default, 11 to
  20) is the sidebar, the title bar, menus, buttons and the settings; **Conversation text** (14 px,
  11 to 24) is the messages and the message box, whose text is a pixel larger; **Code text** (13 px,
  10 to 20) is code blocks, paths, commands and the diff. **Reset** puts the three
  defaults back.
- **`Ctrl+=`** (or `Ctrl++`) and **`Ctrl+-`** make every text a pixel larger or smaller at once,
  each within its range, as in Zed; **`Ctrl+0`** resets them. They work everywhere and are remembered like the settings.
- **Density:** **Comfortable** (the default) or **Compact**, for how close rows and messages sit.

The fonts are fixed: Inter for the interface, Consolas for code.

## The other pages

The list at the left stands in four groups: **App** (General, Appearance, Keybindings, About),
**Models** (Providers, Models, Budget and limits, Usage), **Agent** (Tools, Sandbox, Memory, Skills,
Agents, Staging, Review results) and **Data** (Archived threads, Data, Maintenance). The page's
title stays in place while the page scrolls under it.

| Page | What you set there |
|---|---|
| **General** | **Notifications** (a Windows notification when a turn finishes or fails, or a thread waits for you, while the Athena window is not in front; clicking it opens the thread; on by default), **Show a count on the taskbar icon** (a red number: how many threads finished, failed or wait for you, see [Threads](projects-and-threads.md#threads); on by default), **Show threads as tabs** (open threads as tabs above the conversation, see [Threads as tabs](projects-and-threads.md#threads); off by default), **Import threads** (copy another app's threads in, see [Importing threads](importing-threads.md)), **Editor** (what **Open in** and **Open in editor** start: the editors found on this PC, see [Your editor](panes.md#your-editor)), **Default mode for new threads** (see [Modes and approvals](modes-and-approvals.md)), **Reasoning effort** for new turns, **Images** (see [Providers and models](providers-and-models.md#images-and-vision)), **File checkpoints** (a copy of a file before the agent first changes it), **Steer queued messages by default** (a message queued while the agent works goes in at its next step instead of after the turn; off by default, see [Getting started](getting-started.md)), **Choose models before subagents start** (a panel to change or accept each subagent's model and effort; on by default, never in YOLO, see [Subagents](projects-and-threads.md#subagents)), **Subagent model** (what subagents run on unless you or the agent pick another: the same as the thread, or a model and its **Subagent effort**), **Wake the agent when background work finishes** (a turn starts by itself to tell an idle agent; off: it is told with your next message; on by default, see [When background work ends](projects-and-threads.md#when-background-work-ends)), **Retry failed requests** (how often a request that failed on a rate limit, a server error or a dropped connection is tried again, 0 to 10; 4 when empty, 0 turns it off; also for titles, reviews and subagents, see [When a request fails](projects-and-threads.md#when-a-request-fails)) |
| **Providers** | Your endpoints and API keys ([Providers and models](providers-and-models.md)) |
| **Models** | **Default model**, **Image input**, **Side jobs**, **Fallbacks**, **Context window** (one model's, see [Providers and models](providers-and-models.md#context-window-per-model)) |
| **Budget and limits** | **Profile** (**Requests**: the fewest model requests per task; **Balanced**; **Tokens**: the smallest context), **Background review**, the limits per turn, **Daily request limits** |
| **Tools** | A switch per toolset, each with what it does (rest the pointer on it for the tools' names) |
| **Sandbox** | **Always allowed commands**, the command sandbox ([Modes and approvals](modes-and-approvals.md)) |
| **Keybindings** | Every command and its key ([Keyboard shortcuts](shortcuts.md)) |
| **Archived threads** | **Archive idle threads**, and the archived threads to **Restore** or **Delete** |
| **Maintenance** | The **Skills curator** and the **Memory** switches and sizes |
| **Data** | The **Data folder** (**Open folder**, **Copy path**) and **Export all…** |
| **About** | Version, build, licence, **Check for updates** ([Updating](getting-started.md#updating)), **Copy the notices** |
| **Memory**, **Skills**, **Agents**, **Staging**, **Review results** | [Memory](memory.md), [Skills](skills.md), [Agents](skills.md#agents-from-other-folders) |
| **Usage** | Tokens, cost and requests: per day (the last 30 days as bars, of **Cost** or **Tokens**, with the table under them; point at a bar for its numbers), per model, by purpose, and each provider's daily quota |

The **Usage** page also opens from the chart button beside the gear, at the top right of the window. A thread's own
count is the **Requests** row of its details card ([Projects and threads](projects-and-threads.md)).

## Where the settings are kept

In the data folder (`%APPDATA%\athena`): `config.json` holds the endpoints and the models,
`desktop-config.json` the rest of the settings, `native-ui.json` the window, panels, theme, text
size, drafts and the open tabs (with **Show threads as tabs** itself). API keys are not in any of them: they are in Windows Credential Manager. See
[Data, backup and troubleshooting](data-and-troubleshooting.md).
